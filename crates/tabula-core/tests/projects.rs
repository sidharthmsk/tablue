mod common;

use axum::http::{Method, StatusCode};
use common::TestApp;
use serde_json::json;
use sqlx::PgPool;

async fn schema_of(app: &TestApp, project_id: &str) -> String {
    app.strings(&format!(
        "SELECT db_schema FROM tabula.projects WHERE id = '{project_id}'"
    ))
    .await[0]
        .clone()
        .unwrap()
}

async fn schema_exists(app: &TestApp, name: &str) -> bool {
    !app.strings(&format!(
        "SELECT nspname::text FROM pg_namespace WHERE nspname = '{name}'"
    ))
    .await
    .is_empty()
}

#[sqlx::test]
async fn a_project_is_a_postgres_schema(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let project = app.create_project(&admin, "Studio ops").await;
    assert_eq!(project["name"], "Studio ops");
    let id = project["id"].as_str().unwrap();
    assert!(id.starts_with("prj_") && id.len() == 10, "{id}");
    assert_eq!(schema_of(&app, id).await, "studio_ops");
    assert!(schema_exists(&app, "studio_ops").await);

    let ws = app.get("/api/workspace", Some(&admin)).await;
    assert_eq!(ws.body["projects"][0]["id"], id);
}

#[sqlx::test]
async fn schema_names_avoid_existing_and_reserved_schemas(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let public = app.create_project(&admin, "Public").await;
    let tabula = app.create_project(&admin, "Tabula").await;
    let pg = app.create_project(&admin, "PG toast").await;
    assert_eq!(
        schema_of(&app, public["id"].as_str().unwrap()).await,
        "public_2"
    );
    assert_eq!(
        schema_of(&app, tabula["id"].as_str().unwrap()).await,
        "tabula_2"
    );
    assert_eq!(
        schema_of(&app, pg["id"].as_str().unwrap()).await,
        "project_pg_toast"
    );
}

#[sqlx::test]
async fn project_names_are_unique_ignoring_case(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    app.create_project(&admin, "Studio ops").await;
    let res = app
        .call(
            Method::POST,
            "/api/projects",
            Some(json!({ "name": "studio OPS" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::CONFLICT);
    assert_eq!(res.code(), "name_taken");
    assert_eq!(res.body["error"]["path"], "name");
}

#[sqlx::test]
async fn renaming_a_project_renames_its_schema(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let id = app.create_project(&admin, "Studio ops").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/projects/{id}"),
            Some(json!({ "name": "Client work", "color": "green" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["name"], "Client work");
    assert_eq!(res.body["color"], "green");
    assert_eq!(schema_of(&app, &id).await, "client_work");
    assert!(!schema_exists(&app, "studio_ops").await);
}

#[sqlx::test]
async fn deleting_a_project_drops_its_schema(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let id = app.create_project(&admin, "Studio ops").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = app
        .call(
            Method::DELETE,
            &format!("/api/projects/{id}"),
            None,
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    assert!(!schema_exists(&app, "studio_ops").await);
    let again = app
        .call(
            Method::DELETE,
            &format!("/api/projects/{id}"),
            None,
            Some(&admin),
        )
        .await;
    assert_eq!(again.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn projects_need_a_session(pool: PgPool) {
    let app = TestApp::new(pool);
    app.setup_admin().await;
    let res = app
        .call(
            Method::POST,
            "/api/projects",
            Some(json!({ "name": "X" })),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn a_project_keeps_sets_and_removes_a_glyph_icon(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let project = app.create_project(&admin, "Finance").await;
    let id = project["id"].as_str().unwrap();
    assert_eq!(project["icon"], serde_json::Value::Null);
    let patch = |body: serde_json::Value| {
        let (app, admin) = (&app, &admin);
        async move {
            app.call(
                Method::PATCH,
                &format!("/api/projects/{id}"),
                Some(body),
                Some(admin),
            )
            .await
        }
    };
    let workspace_icon = || async {
        app.get("/api/workspace", Some(&admin)).await.body["projects"][0]["icon"].clone()
    };

    let res = patch(json!({ "icon": { "kind": "glyph", "bits": "110/110/002" } })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(
        res.body["icon"],
        json!({ "kind": "glyph", "bits": "110110002" })
    );
    assert_eq!(
        workspace_icon().await,
        json!({ "kind": "glyph", "bits": "110110002" })
    );

    // Renaming leaves it alone.
    let res = patch(json!({ "name": "Money" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["icon"]["bits"], "110110002");

    let res = patch(json!({ "icon": { "kind": "emoji", "value": "💰" } })).await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
    assert_eq!(res.body["error"]["path"], "icon");

    let res = patch(json!({ "icon": null })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["icon"], serde_json::Value::Null);
    assert_eq!(workspace_icon().await, serde_json::Value::Null);
}
