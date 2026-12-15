mod common;

use axum::http::{Method, StatusCode};
use common::TestApp;
use serde_json::json;
use sqlx::PgPool;

#[sqlx::test]
async fn the_workspace_lists_every_view(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let project = app.create_project(&admin, "Studio ops").await;
    let schema = app
        .create_table(&admin, project["id"].as_str().unwrap(), "Invoices")
        .await;
    let table = schema["table"]["id"].as_str().unwrap();
    let grid = schema["views"][0]["id"].as_str().unwrap();
    let board = app
        .call(
            Method::POST,
            &format!("/api/tables/{table}/views"),
            Some(json!({ "name": "Board", "type": "kanban" })),
            Some(&admin),
        )
        .await;
    assert_eq!(board.status, StatusCode::OK, "{}", board.text);
    let board = board.body["id"].as_str().unwrap();

    let ws = app.get("/api/workspace", Some(&admin)).await;
    assert_eq!(
        ws.body["views"],
        json!([
            { "id": grid, "tableId": table, "name": "Grid", "type": "grid", "icon": null },
            { "id": board, "tableId": table, "name": "Board", "type": "kanban", "icon": null },
        ])
    );
}
