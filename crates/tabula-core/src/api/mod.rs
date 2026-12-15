mod api_tokens;
pub(crate) mod app_frame;
pub(crate) mod apps;
mod auth;
mod document_library;
mod events;
mod export;
mod favorites;
pub(crate) mod fields;
pub(crate) mod files;
mod form_links;
mod invites;
pub(crate) mod json;
mod oidc;
mod people;
mod positions;
pub(crate) mod projects;
pub(crate) mod records;
pub(crate) mod search;
mod setup;
pub(crate) mod tables;
mod templates;
mod views;
pub(crate) mod workspace;

use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::StatusCode,
    routing::{get, patch, post, put},
};

use crate::{error::ApiError, state::AppState};

async fn method_not_allowed() -> ApiError {
    ApiError::new(
        StatusCode::METHOD_NOT_ALLOWED,
        "invalid_request",
        "This endpoint doesn't support that method",
    )
}

/// 1,000 records with long text can pass axum's 2 MB default.
pub(crate) const RECORDS_BODY_LIMIT: usize = 16 * 1024 * 1024;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/setup", get(setup::status).post(setup::create))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/methods", get(oidc::methods))
        .route("/auth/oidc/start", get(oidc::start))
        .route("/auth/oidc/callback", get(oidc::callback))
        .route("/me", get(auth::me))
        .route("/tokens", get(api_tokens::list).post(api_tokens::create))
        .route("/tokens/settings", get(api_tokens::settings))
        .route(
            "/tokens/{id}",
            patch(api_tokens::update).delete(api_tokens::delete),
        )
        .route("/tokens/{id}/activity", get(api_tokens::activity))
        .route("/invites", post(invites::create))
        .route("/invites/{token}", get(invites::show).post(invites::accept))
        .route("/users/{id}", patch(people::update))
        .route("/users/{id}/reset-link", post(people::reset_link))
        .route("/projects", post(projects::create))
        .route("/document-library", post(document_library::create))
        .route(
            "/projects/{id}",
            patch(projects::update).delete(projects::delete),
        )
        .route("/projects/{id}/move", post(positions::move_project))
        .route("/projects/{id}/tables", post(tables::create))
        .route("/projects/{id}/apps", post(apps::create))
        .route("/home-app", post(apps::create_home))
        .route("/templates", get(templates::list))
        .route("/projects/{id}/templates/{key}", post(templates::install))
        .route(
            "/apps/{id}",
            get(apps::get).patch(apps::update).delete(apps::delete),
        )
        .route("/apps/{id}/move", post(positions::move_app))
        .route("/apps/{id}/session", post(apps::session))
        .route("/apps/check", post(apps::check_app))
        .route("/apps/prompt", post(apps::prompt))
        .route("/apps/drafts", post(apps::create_draft))
        .route("/apps/drafts/{id}/session", post(apps::draft_session))
        .route(
            "/apps/{id}/versions",
            get(apps::versions).post(apps::save_version),
        )
        .route("/apps/{id}/versions/{n}", get(apps::version))
        .route(
            "/apps/{id}/versions/{n}/restore",
            post(apps::restore_version),
        )
        .route("/tables/{id}/move", post(positions::move_table))
        .route(
            "/tables/{id}/move-to-project",
            post(tables::move_to_project),
        )
        .route(
            "/tables/{id}",
            get(tables::get)
                .patch(tables::update)
                .delete(tables::delete),
        )
        .route("/tables/{id}/fields", post(fields::create))
        .route(
            "/tables/{id}/records",
            post(records::create)
                .patch(records::update)
                .delete(records::delete)
                .layer(DefaultBodyLimit::max(RECORDS_BODY_LIMIT)),
        )
        .route(
            "/tables/{id}/records/import",
            post(records::import).layer(DefaultBodyLimit::max(RECORDS_BODY_LIMIT)),
        )
        .route("/tables/{id}/records/{rid}", get(records::get))
        .route(
            "/tables/{id}/records/{rid}/move",
            post(records::move_record),
        )
        .route("/tables/{id}/records/query", post(records::query))
        .route("/tables/{id}/records/groups", post(records::groups))
        .route("/tables/{id}/records/aggregate", post(records::aggregate))
        .route("/fields/{id}", patch(fields::update).delete(fields::delete))
        .route("/fields/{id}/move", post(positions::move_field))
        .route("/tables/{id}/views", post(views::create))
        .route("/views/{id}", patch(views::update).delete(views::delete))
        .route("/views/{id}/move", post(positions::move_view))
        .route("/views/{id}/export.csv", get(export::csv))
        .route(
            "/views/{id}/form-link",
            get(form_links::get)
                .post(form_links::create)
                .delete(form_links::delete),
        )
        .route("/forms/{token}", get(form_links::show))
        .route(
            "/forms/{token}/submit",
            post(form_links::submit).layer(DefaultBodyLimit::max(form_links::SUBMIT_BODY_LIMIT)),
        )
        .route(
            "/favorites/{target}",
            put(favorites::put).delete(favorites::delete),
        )
        .route("/workspace", get(workspace::get))
        .route("/search", post(search::search))
        .route(
            "/search/settings",
            get(search::get_settings).put(search::update_settings),
        )
        .route("/search/reindex", post(search::reindex))
        .route("/events", get(events::stream))
        .route(
            "/files",
            post(files::upload).layer(DefaultBodyLimit::disable()),
        )
        .route("/files/{id}", get(files::download))
        .route("/files/{id}/thumb", get(files::thumbnail))
        .route("/files/{id}/text", get(files::text_preview))
        .method_not_allowed_fallback(method_not_allowed)
}
