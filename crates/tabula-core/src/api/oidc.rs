use std::{sync::Arc, time::Duration};

use axum::{
    Json,
    extract::{Query, State},
    response::{IntoResponse, Redirect, Response},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, PgConnection};
use ts_rs::TS;

use crate::{
    auth::{
        oidc::{Flow, Identity, Oidc},
        session,
    },
    error::{ApiError, ApiResult},
    events::{self, ChangeEvent},
    state::AppState,
    users::{self, NewUser, Role, USER_COLUMNS, User, UserRow},
};

const FLOW_COOKIE: &str = "tabula_oidc";
const FLOW_PATH: &str = "/api/auth/oidc";
const FLOW_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AuthMethods {
    pub password: bool,
    /// The provider's name for the "Continue with …" button, when OIDC is on.
    pub oidc: Option<String>,
}

pub async fn methods(State(state): State<AppState>) -> Json<AuthMethods> {
    Json(AuthMethods {
        password: state.require_passwords().is_ok(),
        oidc: state.oidc.as_ref().map(|o| o.config.name.clone()),
    })
}

fn oidc(state: &AppState) -> ApiResult<&Arc<Oidc>> {
    state
        .oidc
        .as_ref()
        .ok_or_else(|| ApiError::not_found("Single sign-on isn't set up"))
}

/// Back to the login page, which shows `message`.
fn fail(jar: CookieJar, message: &str) -> Response {
    let mut url = reqwest::Url::parse("http://tabula/login").unwrap();
    url.query_pairs_mut().append_pair("oidc_error", message);
    let target = format!("/login?{}", url.query().unwrap_or_default());
    (jar.remove(flow_removal()), Redirect::to(&target)).into_response()
}

fn flow_removal() -> Cookie<'static> {
    Cookie::build((FLOW_COOKIE, "")).path(FLOW_PATH).build()
}

/// `GET /api/auth/oidc/start`: a full-page navigation that redirects to the
/// provider.
pub async fn start(State(state): State<AppState>, jar: CookieJar) -> ApiResult<Response> {
    let oidc = oidc(&state)?;
    let flow = Flow::new();
    let url = match oidc.authorize_url(&flow).await {
        Ok(url) => url,
        Err(err) => {
            tracing::warn!("OIDC sign-in failed to start: {err}");
            return Ok(fail(jar, &unavailable(oidc)));
        }
    };
    let cookie = Cookie::build((FLOW_COOKIE, flow.encode()))
        .path(FLOW_PATH)
        .http_only(true)
        // Lax still sends it on the provider's top-level redirect back to us.
        .same_site(SameSite::Lax)
        .secure(state.secure_cookies())
        .max_age(FLOW_TTL.try_into().unwrap())
        .build();
    Ok((jar.add(cookie), Redirect::to(&url)).into_response())
}

fn unavailable(oidc: &Oidc) -> String {
    format!(
        "Couldn't sign in with {}. Try again, or ask an admin to check the server log.",
        oidc.config.name
    )
}

#[derive(Deserialize)]
pub struct Callback {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

/// `GET /api/auth/oidc/callback`: the provider sends the browser back here.
pub async fn callback(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(cb): Query<Callback>,
) -> ApiResult<Response> {
    let oidc = oidc(&state)?;
    let name = &oidc.config.name;
    if let Some(error) = cb.error {
        let detail = cb.error_description.unwrap_or(error);
        return Ok(fail(jar, &format!("{name} didn't sign you in: {detail}")));
    }
    let flow = jar.get(FLOW_COOKIE).and_then(|c| Flow::decode(c.value()));
    let (Some(flow), Some(code)) = (flow, cb.code) else {
        return Ok(fail(jar, "That sign-in expired. Try again."));
    };
    if cb.state.as_deref() != Some(flow.state.as_str()) {
        return Ok(fail(jar, "That sign-in expired. Try again."));
    }
    let identity = match oidc.exchange(&code, &flow).await {
        Ok(identity) => identity,
        Err(err) => {
            tracing::warn!("OIDC sign-in failed: {err}");
            return Ok(fail(jar, &unavailable(oidc)));
        }
    };

    let mut tx = state.pool.begin().await?;
    let user = match find_or_create(&mut tx, &identity, name).await {
        Ok(user) => user,
        Err(err) if err.status.is_client_error() => return Ok(fail(jar, &err.message)),
        Err(err) => return Err(err),
    };
    let token = session::create(&mut *tx, &user.id).await?;
    tx.commit().await?;

    let jar = jar
        .remove(flow_removal())
        .add(session::cookie(token, state.secure_cookies()));
    Ok((jar, Redirect::to("/")).into_response())
}

/// The user this identity signs in as:
/// 1. the user already linked to it;
/// 2. else the user with the same email, if the provider verified it;
/// 3. else a new user: the admin on a fresh server, a member otherwise.
async fn find_or_create(conn: &mut PgConnection, id: &Identity, provider: &str) -> ApiResult<User> {
    // Serializes sign-ins that create or link users, like setup does.
    sqlx::query("LOCK TABLE tabula.users IN EXCLUSIVE MODE")
        .execute(&mut *conn)
        .await?;
    let deactivated = || ApiError::forbidden("Your account has been deactivated");

    let linked: Option<UserRow> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {USER_COLUMNS} FROM tabula.users WHERE oidc_issuer = $1 AND oidc_subject = $2"
    )))
    .bind(&id.issuer)
    .bind(&id.subject)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(row) = linked {
        let user = User::from(row);
        return if user.active {
            Ok(user)
        } else {
            Err(deactivated())
        };
    }

    let email = id.email.as_deref().ok_or_else(|| {
        ApiError::forbidden(format!("{provider} didn't share your email address"))
    })?;
    let email = users::validate_email(email)?;

    #[derive(sqlx::FromRow)]
    struct ByEmail {
        #[sqlx(flatten)]
        user: UserRow,
        oidc_subject: Option<String>,
    }
    let existing: Option<ByEmail> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {USER_COLUMNS}, oidc_subject FROM tabula.users WHERE lower(email) = lower($1)"
    )))
    .bind(&email)
    .fetch_optional(&mut *conn)
    .await?;

    let user = match existing {
        Some(row) => {
            let user = User::from(row.user);
            if !id.email_verified {
                return Err(ApiError::forbidden(format!(
                    "{email} already has an account, but {provider} hasn't verified that address"
                )));
            }
            if row.oidc_subject.is_some() {
                return Err(ApiError::forbidden(format!(
                    "{email} is already linked to another {provider} account"
                )));
            }
            if !user.active {
                return Err(deactivated());
            }
            user
        }
        None => {
            let first: bool = sqlx::query_scalar("SELECT NOT EXISTS (SELECT 1 FROM tabula.users)")
                .fetch_one(&mut *conn)
                .await?;
            let local = email.split('@').next().filter(|s| !s.is_empty());
            let name: String = id
                .name
                .as_deref()
                .or(local)
                .unwrap_or(&email)
                .chars()
                .take(100)
                .collect();
            let user = users::insert(
                conn,
                NewUser {
                    name: &name,
                    email: &email,
                    role: if first { Role::Admin } else { Role::Member },
                    password_hash: None,
                },
            )
            .await?;
            events::notify(&mut *conn, &ChangeEvent::Workspace).await?;
            user
        }
    };
    sqlx::query("UPDATE tabula.users SET oidc_issuer = $1, oidc_subject = $2 WHERE id = $3")
        .bind(&id.issuer)
        .bind(&id.subject)
        .bind(&user.id)
        .execute(&mut *conn)
        .await?;
    Ok(user)
}
