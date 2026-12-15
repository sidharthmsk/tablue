mod common;

use std::sync::{Arc, Mutex};

use axum::{
    Form, Json, Router,
    extract::State,
    http::{HeaderMap, Method, StatusCode, header},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use common::{TestApp, TestResponse};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tabula_core::OidcConfig;

/// A provider on a random local port. Its token endpoint returns whatever
/// claims the test set, once the PKCE verifier matches the challenge.
#[derive(Clone)]
struct FakeIdp {
    issuer: String,
    claims: Arc<Mutex<Value>>,
    challenge: Arc<Mutex<String>>,
}

impl FakeIdp {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://{}", listener.local_addr().unwrap());
        let idp = Self {
            issuer,
            claims: Arc::default(),
            challenge: Arc::default(),
        };
        let router = Router::new()
            .route("/.well-known/openid-configuration", get(discovery))
            .route("/token", post(token))
            .with_state(idp.clone());
        tokio::spawn(async move { axum::serve(listener, router).await });
        idp
    }

    fn config(&self, only: bool) -> OidcConfig {
        OidcConfig {
            issuer: self.issuer.clone(),
            client_id: "tablue".into(),
            client_secret: Some("shh".into()),
            redirect_url: "http://tablue.test/api/auth/oidc/callback".into(),
            name: "Pocket ID".into(),
            only,
        }
    }
}

async fn discovery(State(idp): State<FakeIdp>) -> Json<Value> {
    Json(json!({
        "issuer": idp.issuer,
        "authorization_endpoint": format!("{}/authorize", idp.issuer),
        "token_endpoint": format!("{}/token", idp.issuer),
    }))
}

async fn token(
    State(idp): State<FakeIdp>,
    headers: HeaderMap,
    Form(form): Form<Vec<(String, String)>>,
) -> Result<Json<Value>, StatusCode> {
    let field = |k: &str| form.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    let basic = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode("tablue:shh")
    );
    let verifier = field("code_verifier").unwrap_or_default();
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    if headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        != Some(&basic)
        || field("code") != Some("the-code")
        || challenge != *idp.challenge.lock().unwrap()
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let claims = idp.claims.lock().unwrap().clone();
    let jwt = format!(
        "{}.{}.sig",
        URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256"}"#),
        URL_SAFE_NO_PAD.encode(claims.to_string())
    );
    Ok(Json(
        json!({ "id_token": jwt, "access_token": "x", "token_type": "Bearer" }),
    ))
}

fn location(res: &TestResponse) -> String {
    res.headers[header::LOCATION].to_str().unwrap().to_owned()
}

fn query_param(url: &str, name: &str) -> Option<String> {
    reqwest::Url::parse(&format!("http://tablue.test{url}"))
        .ok()?
        .query_pairs()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

/// Runs a whole sign-in: start, the provider issuing `claims` (with the
/// right nonce unless they set one), then the callback.
async fn sign_in(app: &TestApp, idp: &FakeIdp, mut claims: Value) -> TestResponse {
    let start = app.get("/api/auth/oidc/start", None).await;
    assert_eq!(start.status, StatusCode::SEE_OTHER, "{}", start.text);
    let authorize = location(&start);
    assert!(authorize.starts_with(&format!("{}/authorize?", idp.issuer)));
    let flow_cookie = start
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|c| c.starts_with("tabula_oidc="))
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();

    let param = |n| {
        reqwest::Url::parse(&authorize)
            .unwrap()
            .query_pairs()
            .find(|(k, _)| k == n)
            .unwrap()
            .1
            .into_owned()
    };
    assert_eq!(param("code_challenge_method"), "S256");
    *idp.challenge.lock().unwrap() = param("code_challenge");
    let defaults = json!({
        "iss": idp.issuer, "aud": "tablue", "exp": 4_000_000_000_i64,
        "nonce": param("nonce"), "email_verified": true,
    });
    for (k, v) in defaults.as_object().unwrap() {
        if claims.get(k).is_none() {
            claims[k] = v.clone();
        }
    }
    *idp.claims.lock().unwrap() = claims;

    let state = param("state");
    app.call(
        Method::GET,
        &format!("/api/auth/oidc/callback?code=the-code&state={state}"),
        None,
        Some(&flow_cookie),
    )
    .await
}

async fn me(app: &TestApp, res: &TestResponse) -> Value {
    assert_eq!(
        location(res),
        "/",
        "{:?}",
        query_param(&location(res), "oidc_error")
    );
    let me = app.get("/api/me", res.session_cookie().as_deref()).await;
    assert_eq!(me.status, StatusCode::OK);
    me.body
}

fn error_of(res: &TestResponse) -> String {
    let to = location(res);
    assert!(to.starts_with("/login?"), "{to}");
    assert!(res.session_cookie().is_none());
    query_param(&to, "oidc_error").unwrap()
}

#[sqlx::test]
async fn first_sign_in_on_a_fresh_server_becomes_the_admin(pool: PgPool) {
    let idp = FakeIdp::start().await;
    let app = TestApp::with_oidc(pool, idp.config(false));

    let res = sign_in(
        &app,
        &idp,
        json!({ "sub": "u1", "email": "ada@example.com", "name": "Ada Lovelace" }),
    )
    .await;
    let ada = me(&app, &res).await;
    assert_eq!(ada["role"], "admin");
    assert_eq!(ada["name"], "Ada Lovelace");

    // The subject is what counts afterwards, even if the email changed.
    let again = sign_in(
        &app,
        &idp,
        json!({ "sub": "u1", "email": "ada@new.example.com" }),
    )
    .await;
    assert_eq!(me(&app, &again).await["id"], ada["id"]);

    let next = sign_in(
        &app,
        &idp,
        json!({ "sub": "u2", "email": "grace@example.com", "preferred_username": "grace" }),
    )
    .await;
    let grace = me(&app, &next).await;
    assert_eq!(grace["role"], "member");
    assert_eq!(grace["name"], "grace");
}

#[sqlx::test]
async fn links_an_existing_user_only_by_a_verified_email(pool: PgPool) {
    let idp = FakeIdp::start().await;
    let app = TestApp::with_oidc(pool, idp.config(false));
    let admin = app.setup_admin().await;
    let admin_id = app.get("/api/me", Some(&admin)).await.body["id"].clone();

    let unverified = json!({ "sub": "u1", "email": "ADA@example.com", "email_verified": false });
    let res = sign_in(&app, &idp, unverified).await;
    assert!(error_of(&res).contains("hasn't verified"));

    let res = sign_in(
        &app,
        &idp,
        json!({ "sub": "u1", "email": "ADA@example.com" }),
    )
    .await;
    assert_eq!(me(&app, &res).await["id"], admin_id);

    // A second provider account can't take over the linked user.
    let res = sign_in(
        &app,
        &idp,
        json!({ "sub": "u9", "email": "ada@example.com" }),
    )
    .await;
    assert!(error_of(&res).contains("already linked"));

    // Password login still works next to OIDC.
    let login = app
        .login(TestApp::ADMIN_EMAIL, TestApp::ADMIN_PASSWORD)
        .await;
    assert_eq!(login.status, StatusCode::OK);
}

#[sqlx::test]
async fn refuses_deactivated_users(pool: PgPool) {
    let idp = FakeIdp::start().await;
    let app = TestApp::with_oidc(pool, idp.config(false));
    let admin = app.setup_admin().await;
    let res = sign_in(
        &app,
        &idp,
        json!({ "sub": "u2", "email": "grace@example.com" }),
    )
    .await;
    let grace = me(&app, &res).await;

    let off = app
        .call(
            Method::PATCH,
            &format!("/api/users/{}", grace["id"].as_str().unwrap()),
            Some(json!({ "active": false })),
            Some(&admin),
        )
        .await;
    assert_eq!(off.status, StatusCode::OK, "{}", off.text);
    let res = sign_in(
        &app,
        &idp,
        json!({ "sub": "u2", "email": "grace@example.com" }),
    )
    .await;
    assert!(error_of(&res).contains("deactivated"));
}

#[sqlx::test]
async fn callback_checks_state_nonce_and_audience(pool: PgPool) {
    let idp = FakeIdp::start().await;
    let app = TestApp::with_oidc(pool, idp.config(false));

    // No flow cookie, as when the callback is replayed in another browser.
    let res = app
        .get("/api/auth/oidc/callback?code=the-code&state=abc", None)
        .await;
    assert!(error_of(&res).contains("expired"));

    let res = sign_in(
        &app,
        &idp,
        json!({ "sub": "u1", "email": "a@example.com", "nonce": "forged" }),
    )
    .await;
    assert!(error_of(&res).starts_with("Couldn't sign in with Pocket ID"));

    let res = sign_in(
        &app,
        &idp,
        json!({ "sub": "u1", "email": "a@example.com", "aud": "someone-else" }),
    )
    .await;
    assert!(error_of(&res).starts_with("Couldn't sign in with Pocket ID"));

    let res = app
        .get(
            "/api/auth/oidc/callback?error=access_denied&state=abc",
            None,
        )
        .await;
    assert!(error_of(&res).contains("access_denied"));

    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM tabula.users")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(users, 0);
}

#[sqlx::test]
async fn oidc_only_turns_passwords_off(pool: PgPool) {
    let idp = FakeIdp::start().await;
    let app = TestApp::with_oidc(pool, idp.config(true));

    let methods = app.get("/api/auth/methods", None).await;
    assert_eq!(
        methods.body,
        json!({ "password": false, "oidc": "Pocket ID" })
    );

    let setup = app
        .call(
            Method::POST,
            "/api/setup",
            Some(json!({ "name": "A", "email": "a@example.com", "password": "correct horse" })),
            None,
        )
        .await;
    assert_eq!(setup.status, StatusCode::FORBIDDEN);

    let res = sign_in(
        &app,
        &idp,
        json!({ "sub": "u1", "email": "ada@example.com" }),
    )
    .await;
    let admin = res.session_cookie().unwrap();
    assert_eq!(me(&app, &res).await["role"], "admin");

    let invite = app
        .call(
            Method::POST,
            "/api/invites",
            Some(json!({ "email": "b@example.com", "role": "member" })),
            Some(&admin),
        )
        .await;
    assert_eq!(invite.status, StatusCode::FORBIDDEN);
    let login = app.login("ada@example.com", "anything at all").await;
    assert_eq!(login.status, StatusCode::FORBIDDEN);
}

#[sqlx::test]
async fn methods_without_oidc(pool: PgPool) {
    let app = TestApp::new(pool);
    let methods = app.get("/api/auth/methods", None).await;
    assert_eq!(methods.body, json!({ "password": true, "oidc": null }));
    let start = app.get("/api/auth/oidc/start", None).await;
    assert_eq!(start.status, StatusCode::NOT_FOUND);
}
