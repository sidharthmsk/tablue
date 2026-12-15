//! Apps and their versions (apps spec §2).

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use ts_rs::TS;

use crate::{
    api::json::ApiJson,
    apps::{
        Access, CheckReport, GrantLevel, Lang,
        access::{self, Resolved},
        check::{self, MAX_SOURCE},
        compile::compile,
        prompt,
        scope::AppScope,
        store::{self, AppSummary, NewVersion},
    },
    auth::{
        app_session::{self, Target},
        session::CurrentUser,
    },
    error::{ApiError, ApiResult},
    events::{self, ChangeEvent},
    icon::{IconPatch, ItemIcon},
    naming,
    query::{self, Schema, records::QueryRequest},
    state::AppState,
};

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CreateAppRequest {
    pub name: String,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    pub access: Access,
    pub source: String,
    pub lang: Lang,
    #[serde(default)]
    #[ts(optional)]
    pub icon: Option<ItemIcon>,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateAppRequest {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub access: Option<Access>,
    /// `null` removes the icon; leave it out to keep it.
    #[serde(default)]
    #[ts(as = "Option<ItemIcon>", optional = nullable)]
    pub icon: IconPatch,
}

/// An app with its grants and its current version's source and report.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppDetail {
    #[serde(flatten)]
    #[ts(flatten)]
    pub app: AppSummary,
    pub access: Access,
    pub source: String,
    pub lang: Lang,
    pub report: CheckReport,
}

/// Runs the check and compiles. Errors refuse the save.
pub fn checked(source: &str, lang: Lang, resolved: &Resolved) -> ApiResult<(CheckReport, String)> {
    if source.len() > MAX_SOURCE {
        return Err(ApiError::too_large("An app can be at most 512 KB"));
    }
    let mut report = check::check(source, lang, &resolved.access, &resolved.primaries);
    if !report.ok {
        return Err(ApiError::check_failed(&report));
    }
    match compile(source, lang) {
        Ok(js) => Ok((report, js)),
        Err(message) => {
            report.ok = false;
            report.errors.push(crate::apps::Issue {
                line: 1,
                col: 1,
                message,
            });
            Err(ApiError::check_failed(&report))
        }
    }
}

/// The app as it stands, with `report` as given (stored or fresh).
pub async fn detail(
    conn: &mut PgConnection,
    id: &str,
    report: Option<CheckReport>,
) -> ApiResult<AppDetail> {
    let app = store::load(conn, id).await?;
    let access = store::grants(&mut *conn, id).await?;
    let (source, lang, stored) = store::source(&mut *conn, id, app.current_version).await?;
    Ok(AppDetail {
        app,
        access,
        source,
        lang,
        report: report.unwrap_or(stored),
    })
}

/// Who is saving: a person in the UI, or one of their MCP tokens.
#[derive(Clone, Copy)]
pub struct By<'a> {
    pub user_id: &'a str,
    pub token_name: Option<&'a str>,
}

impl<'a> By<'a> {
    pub fn ui(user_id: &'a str) -> Self {
        Self {
            user_id,
            token_name: None,
        }
    }
}

pub async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(project_id): Path<String>,
    ApiJson(req): ApiJson<CreateAppRequest>,
) -> ApiResult<Json<AppDetail>> {
    Ok(Json(
        create_app(&state.pool, By::ui(&me.id), Some(&project_id), req).await?,
    ))
}

/// The workspace's single Home app; `409 home_app_exists` if there is one.
pub async fn create_home(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    ApiJson(req): ApiJson<CreateAppRequest>,
) -> ApiResult<Json<AppDetail>> {
    Ok(Json(
        create_app(&state.pool, By::ui(&me.id), None, req).await?,
    ))
}

pub async fn create_app(
    pool: &sqlx::PgPool,
    by: By<'_>,
    project_id: Option<&str>,
    req: CreateAppRequest,
) -> ApiResult<AppDetail> {
    let name = naming::display_name(&req.name)?;
    let icon = req
        .icon
        .map(|i| i.validated("icon")?.not_glyph("icon"))
        .transpose()?;
    let mut tx = pool.begin().await?;
    if let Some(project_id) = project_id {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tabula.projects WHERE id = $1)")
                .bind(project_id)
                .fetch_one(&mut *tx)
                .await?;
        if !exists {
            return Err(ApiError::not_found("No such project"));
        }
    }
    let resolved = access::resolve(&mut tx, project_id, req.access).await?;
    let (report, js) = checked(&req.source, req.lang, &resolved)?;
    let description = req.description.unwrap_or_default();
    let id = store::create(&mut tx, project_id, &name, description.trim(), by.user_id).await?;
    store::set_grants(&mut tx, &id, &resolved.access).await?;
    if icon.is_some() {
        store::set_icon(&mut *tx, &id, icon.as_ref()).await?;
    }
    store::insert_version(
        &mut tx,
        &NewVersion {
            app_id: &id,
            version: 1,
            source: &req.source,
            lang: req.lang,
            js: &js,
            report: &report,
            created_by: by.user_id,
            restored_from: None,
            token_name: by.token_name,
        },
    )
    .await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    let res = detail(&mut tx, &id, None).await?;
    tx.commit().await?;
    Ok(res)
}

pub async fn get(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<Json<AppDetail>> {
    let mut conn = state.pool.acquire().await?;
    Ok(Json(detail(&mut conn, &id, None).await?))
}

/// Renames, redescribes or regrants. A new grant re-runs the check on the
/// current source and returns that report, but never blocks.
pub async fn update(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<UpdateAppRequest>,
) -> ApiResult<Json<AppDetail>> {
    let icon = req.icon.validated_app()?;
    let mut tx = state.pool.begin().await?;
    let app = store::lock(&mut tx, &id).await?;
    if let Some(icon) = &icon {
        store::set_icon(&mut *tx, &id, icon.as_ref()).await?;
    }
    if let Some(name) = &req.name {
        sqlx::query("UPDATE tabula.apps SET name = $2, updated_at = now() WHERE id = $1")
            .bind(&id)
            .bind(naming::display_name(name)?)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(description) = &req.description {
        sqlx::query("UPDATE tabula.apps SET description = $2, updated_at = now() WHERE id = $1")
            .bind(&id)
            .bind(description.trim())
            .execute(&mut *tx)
            .await?;
    }
    let mut report = None;
    if let Some(access) = req.access {
        let resolved = access::resolve(&mut tx, app.project_id.as_deref(), access).await?;
        store::set_grants(&mut tx, &id, &resolved.access).await?;
        let (source, lang, _) = store::source(&mut *tx, &id, app.current_version).await?;
        report = Some(check::check(
            &source,
            lang,
            &resolved.access,
            &resolved.primaries,
        ));
    }
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    let res = detail(&mut tx, &id, report).await?;
    tx.commit().await?;
    Ok(Json(res))
}

pub async fn delete(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let mut tx = state.pool.begin().await?;
    let gone = sqlx::query("DELETE FROM tabula.apps WHERE id = $1")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    if gone.rows_affected() == 0 {
        return Err(ApiError::not_found("No such app"));
    }
    sqlx::query("DELETE FROM tabula.favorites WHERE target_id = $1")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SaveVersionRequest {
    pub source: String,
    pub lang: Lang,
    /// The version this edit started from; a newer one means someone else saved.
    pub base_version: i32,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RestoreVersionRequest {
    pub base_version: i32,
}

/// Exactly one of `appId` (check against its grants), `projectId` with
/// `access`, or `home: true` with `access`.
#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CheckAppRequest {
    pub source: String,
    pub lang: Lang,
    #[serde(default)]
    #[ts(optional)]
    pub app_id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_id: Option<String>,
    /// The workspace's Home app; alternative to `projectId`.
    #[serde(default)]
    #[ts(optional)]
    pub home: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub access: Option<Access>,
}

#[derive(Serialize, TS, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VersionSummary {
    pub version: i32,
    #[sqlx(try_from = "String")]
    pub lang: Lang,
    /// "ui" or "mcp".
    pub via: String,
    /// The MCP token's name, for versions saved through MCP.
    pub token_name: Option<String>,
    pub created_by: Option<String>,
    /// RFC 3339, UTC.
    pub created_at: String,
    pub restored_from: Option<i32>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VersionDetail {
    #[serde(flatten)]
    #[ts(flatten)]
    pub version: VersionSummary,
    pub source: String,
    pub report: CheckReport,
}

const VERSION_COLUMNS: &str = "version, lang, via, token_name, created_by,
    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at, restored_from";

/// Checks and saves `source` as the next version, if `base` is current.
async fn save(
    conn: &mut PgConnection,
    id: &str,
    source: &str,
    lang: Lang,
    base: i32,
    by: By<'_>,
    restored_from: Option<i32>,
) -> ApiResult<()> {
    let app = store::lock(conn, id).await?;
    if app.current_version != base {
        return Err(ApiError::version_conflict());
    }
    let grants = store::grants(&mut *conn, id).await?;
    let resolved = access::resolve(conn, app.project_id.as_deref(), grants).await?;
    let (report, js) = checked(source, lang, &resolved)?;
    store::insert_version(
        conn,
        &NewVersion {
            app_id: id,
            version: app.current_version + 1,
            source,
            lang,
            js: &js,
            report: &report,
            created_by: by.user_id,
            restored_from,
            token_name: by.token_name,
        },
    )
    .await?;
    events::notify(&mut *conn, &ChangeEvent::Workspace).await?;
    Ok(())
}

pub async fn save_version(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<SaveVersionRequest>,
) -> ApiResult<Json<AppDetail>> {
    Ok(Json(
        save_version_by(&state.pool, By::ui(&me.id), &id, req).await?,
    ))
}

pub async fn save_version_by(
    pool: &sqlx::PgPool,
    by: By<'_>,
    id: &str,
    req: SaveVersionRequest,
) -> ApiResult<AppDetail> {
    let mut tx = pool.begin().await?;
    save(
        &mut tx,
        id,
        &req.source,
        req.lang,
        req.base_version,
        by,
        None,
    )
    .await?;
    let res = detail(&mut tx, id, None).await?;
    tx.commit().await?;
    Ok(res)
}

pub async fn restore_version(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, n)): Path<(String, i32)>,
    ApiJson(req): ApiJson<RestoreVersionRequest>,
) -> ApiResult<Json<AppDetail>> {
    Ok(Json(
        restore_by(&state.pool, By::ui(&me.id), &id, n, req.base_version).await?,
    ))
}

pub async fn restore_by(
    pool: &sqlx::PgPool,
    by: By<'_>,
    id: &str,
    n: i32,
    base: i32,
) -> ApiResult<AppDetail> {
    let mut tx = pool.begin().await?;
    let (source, lang, _) = store::source(&mut *tx, id, n).await?;
    save(&mut tx, id, &source, lang, base, by, Some(n)).await?;
    let res = detail(&mut tx, id, None).await?;
    tx.commit().await?;
    Ok(res)
}

pub async fn versions(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<VersionSummary>>> {
    let mut conn = state.pool.acquire().await?;
    store::load(&mut conn, &id).await?;
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {VERSION_COLUMNS} FROM tabula.app_versions WHERE app_id = $1 ORDER BY version DESC"
    )))
    .bind(&id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(rows))
}

pub async fn version(
    State(state): State<AppState>,
    _: CurrentUser,
    Path((id, n)): Path<(String, i32)>,
) -> ApiResult<Json<VersionDetail>> {
    let mut conn = state.pool.acquire().await?;
    let summary: VersionSummary = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {VERSION_COLUMNS} FROM tabula.app_versions WHERE app_id = $1 AND version = $2"
    )))
    .bind(&id)
    .bind(n)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ApiError::not_found("No such version"))?;
    let (source, _, report) = store::source(&mut *conn, &id, n).await?;
    Ok(Json(VersionDetail {
        version: summary,
        source,
        report,
    }))
}

/// The check, without saving: the dialog's live check and MCP's `check_app`.
pub async fn check_app(
    State(state): State<AppState>,
    _: CurrentUser,
    ApiJson(req): ApiJson<CheckAppRequest>,
) -> ApiResult<Json<CheckReport>> {
    if req.source.len() > MAX_SOURCE {
        return Err(ApiError::too_large("An app can be at most 512 KB"));
    }
    let mut conn = state.pool.acquire().await?;
    let resolved = match (
        req.app_id,
        req.project_id,
        req.home.unwrap_or(false),
        req.access,
    ) {
        (Some(app_id), None, false, None) => {
            let app = store::load(&mut conn, &app_id).await?;
            let grants = store::grants(&mut *conn, &app_id).await?;
            access::resolve(&mut conn, app.project_id.as_deref(), grants).await?
        }
        (None, Some(project_id), false, Some(access)) => {
            access::resolve(&mut conn, Some(&project_id), access).await?
        }
        (None, None, true, Some(access)) => access::resolve(&mut conn, None, access).await?,
        _ => {
            return Err(ApiError::invalid_request(
                "Send exactly one of appId, projectId with access, or home: true with access",
            ));
        }
    };
    Ok(Json(check::check(
        &req.source,
        req.lang,
        &resolved.access,
        &resolved.primaries,
    )))
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppSession {
    /// Send as `X-Tabula-App` with each record request for this app.
    pub token: String,
    /// The version to load in the frame.
    pub version: i32,
}

pub async fn session(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<Json<AppSession>> {
    let mut conn = state.pool.acquire().await?;
    let app = store::load(&mut conn, &id).await?;
    let token = app_session::create(&mut *conn, &me.id, Target::App(&id)).await?;
    Ok(Json(AppSession {
        token,
        version: app.current_version,
    }))
}

/// New mode: `projectId` and `access`, or `home: true` and `access`. Change
/// mode: `appId`, whose project, name and current code are used; `access`
/// there previews new grants.
#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PromptRequest {
    #[serde(default)]
    #[ts(optional)]
    pub project_id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub app_id: Option<String>,
    /// The workspace's Home app; alternative to `projectId`.
    #[serde(default)]
    #[ts(optional)]
    pub home: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub access: Option<Access>,
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    pub task: String,
    /// Up to 5 real records per granted table.
    #[serde(default)]
    #[ts(optional)]
    pub samples: Option<bool>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PromptResponse {
    pub prompt: String,
    pub dts: String,
}

pub async fn prompt(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    ApiJson(req): ApiJson<PromptRequest>,
) -> ApiResult<Json<PromptResponse>> {
    Ok(Json(build_prompt(&state, &me.id, req).await?))
}

/// The prompt and `tabula.d.ts`; samples are read as `user_id`.
pub async fn build_prompt(
    state: &AppState,
    user_id: &str,
    req: PromptRequest,
) -> ApiResult<PromptResponse> {
    let mut conn = state.pool.acquire().await?;
    let (project_id, access, name, current) =
        match (req.app_id, req.project_id, req.home.unwrap_or(false)) {
            (Some(app_id), None, false) => {
                let app = store::load(&mut conn, &app_id).await?;
                let access = match req.access {
                    Some(a) => a,
                    None => store::grants(&mut *conn, &app_id).await?,
                };
                let (source, lang, _) =
                    store::source(&mut *conn, &app_id, app.current_version).await?;
                let current = prompt::Current {
                    version: app.current_version,
                    lang,
                    source,
                };
                (
                    app.project_id,
                    access,
                    req.name.unwrap_or(app.name),
                    Some(current),
                )
            }
            (None, Some(project_id), false) => {
                let access = req.access.unwrap_or_default();
                let name = req
                    .name
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| "New app".to_owned());
                (Some(project_id), access, name, None)
            }
            (None, None, true) => {
                let access = req.access.unwrap_or_default();
                let name = req
                    .name
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| "Home app".to_owned());
                (None, access, name, None)
            }
            _ => {
                return Err(ApiError::invalid_request(
                    "Send exactly one of appId, projectId and access, or home: true and access",
                ));
            }
        };
    let project_name = match &project_id {
        Some(project_id) => Some(
            sqlx::query_scalar("SELECT name FROM tabula.projects WHERE id = $1")
                .bind(project_id)
                .fetch_optional(&mut *conn)
                .await?
                .ok_or_else(|| ApiError::not_found("No such project"))?,
        ),
        None => None,
    };
    let resolved = access::resolve(&mut conn, project_id.as_deref(), access).await?;
    let tables: Vec<(String, String, String)> = match &project_id {
        Some(project_id) => {
            sqlx::query_as(
                "SELECT t.id, t.name, p.name FROM tabula.tables t
             JOIN tabula.projects p ON p.id = t.project_id
             WHERE t.project_id = $1 ORDER BY t.\"order\", t.id",
            )
            .bind(project_id)
            .fetch_all(&mut *conn)
            .await?
        }
        None => {
            sqlx::query_as(
                "SELECT t.id, t.name, p.name FROM tabula.tables t
             JOIN tabula.projects p ON p.id = t.project_id
             ORDER BY p.\"order\", p.id, t.\"order\", t.id",
            )
            .fetch_all(&mut *conn)
            .await?
        }
    };
    let table_names: BTreeMap<String, String> = tables
        .iter()
        .map(|(id, name, _)| (id.clone(), name.clone()))
        .collect();
    let workspace_tables = project_id.is_none().then(|| {
        tables
            .iter()
            .map(|(id, name, project)| prompt::WorkspaceTable {
                project: project.clone(),
                id: id.clone(),
                name: name.clone(),
            })
            .collect()
    });
    let mut granted = Vec::new();
    for (id, name, project) in &tables {
        let Some(grant) = resolved.access.get(id) else {
            continue;
        };
        let fields = crate::meta::fields_of(&mut *conn, id).await?;
        granted.push(prompt::PromptTable {
            id: id.clone(),
            name: name.clone(),
            project: project_id.is_none().then(|| project.clone()),
            level: grant.level,
            fields: grant
                .fields
                .iter()
                .filter_map(|f| fields.iter().find(|x| &x.id == f).cloned())
                .collect(),
        });
    }
    drop(conn);
    let samples = if req.samples == Some(true) {
        let scope = AppScope {
            grants: resolved.access.clone(),
        };
        let query: QueryRequest =
            serde_json::from_value(serde_json::json!({ "limit": 5 })).expect("a valid query");
        let mut out = BTreeMap::new();
        for t in &granted {
            let schema = {
                let mut conn = state.pool.acquire().await?;
                scope.narrow(Schema::load(&mut conn, &t.id).await?, GrantLevel::Read)?
            };
            let page =
                query::records::run(&state.pool, &schema, &query, user_id, &state.events.totals)
                    .await?;
            let rows = page
                .records
                .iter()
                .map(|r| serde_json::to_value(r).unwrap_or_default())
                .collect();
            out.insert(t.id.clone(), rows);
        }
        Some(out)
    } else {
        None
    };
    let input = prompt::PromptInput {
        name,
        project_id,
        project_name,
        tables: granted,
        table_names,
        workspace_tables,
        task: req.task,
        current,
        samples,
    };
    Ok(PromptResponse {
        prompt: prompt::prompt(&input),
        dts: prompt::dts(&input),
    })
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CreateDraftRequest {
    #[serde(default)]
    #[ts(optional)]
    pub project_id: Option<String>,
    /// The workspace's Home app; alternative to `projectId`.
    #[serde(default)]
    #[ts(optional)]
    pub home: Option<bool>,
    pub access: Access,
    pub source: String,
    pub lang: Lang,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CreatedDraft {
    pub draft_id: String,
}

/// Checks and compiles unsaved code for Preview. Errors refuse it, as a save would.
pub async fn create_draft(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    ApiJson(req): ApiJson<CreateDraftRequest>,
) -> ApiResult<Json<CreatedDraft>> {
    let mut conn = state.pool.acquire().await?;
    let project_id = match (req.project_id, req.home.unwrap_or(false)) {
        (Some(project_id), false) => Some(project_id),
        (None, true) => None,
        _ => {
            return Err(ApiError::invalid_request(
                "Send exactly one of projectId, or home: true",
            ));
        }
    };
    let resolved = access::resolve(&mut conn, project_id.as_deref(), req.access).await?;
    let (_, js) = checked(&req.source, req.lang, &resolved)?;
    let draft_id = store::create_draft(
        &mut conn,
        project_id.as_deref(),
        &resolved.access,
        &req.source,
        req.lang,
        &js,
        &me.id,
    )
    .await?;
    Ok(Json(CreatedDraft { draft_id }))
}

/// A read-only session for a draft; version is always 0.
pub async fn draft_session(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<Json<AppSession>> {
    let mut conn = state.pool.acquire().await?;
    store::draft_js(&mut *conn, &id, &me.id).await?;
    let token = app_session::create(&mut *conn, &me.id, Target::Draft(&id)).await?;
    Ok(Json(AppSession { token, version: 0 }))
}
