mod common;

use axum::http::{Method, StatusCode};
use common::TestApp;
use sqlx::PgPool;

#[sqlx::test]
async fn provisioning_is_idempotent_and_creates_saved_views(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;

    let anonymous = app
        .call(Method::POST, "/api/document-library", None, None)
        .await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);

    let first = app
        .call(Method::POST, "/api/document-library", None, Some(&admin))
        .await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text);
    let second = app
        .call(Method::POST, "/api/document-library", None, Some(&admin))
        .await;
    assert_eq!(second.status, StatusCode::OK, "{}", second.text);
    assert_eq!(first.body, second.body);
    assert_eq!(first.body["viewIds"].as_array().unwrap().len(), 6);

    let project_id = first.body["projectId"].as_str().unwrap();
    let table_id = first.body["tableId"].as_str().unwrap();
    let workspace = app.get("/api/workspace", Some(&admin)).await;
    assert_eq!(workspace.status, StatusCode::OK, "{}", workspace.text);
    let project = workspace.body["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == project_id)
        .unwrap();
    assert_eq!(project["name"], "Documents");
    let tables: Vec<&str> = workspace.body["tables"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["projectId"] == project_id)
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(tables, ["Documents", "Correspondents", "Tags"]);

    let schema = app
        .get(&format!("/api/tables/{table_id}"), Some(&admin))
        .await;
    assert_eq!(schema.status, StatusCode::OK, "{}", schema.text);
    let fields: Vec<&str> = schema.body["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        fields,
        [
            "Title",
            "File",
            "Status",
            "Document type",
            "Correspondent",
            "Document date",
            "Tags",
            "Notes",
        ]
    );
    let views: Vec<&str> = schema.body["views"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        views,
        [
            "Inbox",
            "All documents",
            "Recent",
            "By type",
            "Gallery",
            "Needs review"
        ]
    );
    let inbox = schema.body["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == "Inbox")
        .unwrap();
    let status = schema.body["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "Status")
        .unwrap();
    assert_eq!(
        inbox["config"]["filter"],
        serde_json::json!({ status["id"].as_str().unwrap(): "New" })
    );
    let tags = schema.body["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "Tags")
        .unwrap();
    let notes = schema.body["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "Notes")
        .unwrap();
    assert_eq!(
        inbox["config"]["hidden"],
        serde_json::json!([tags["id"].as_str().unwrap(), notes["id"].as_str().unwrap()])
    );
    let table_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM tabula.tables WHERE project_id = $1")
            .bind(project_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(table_count, 3);
}
