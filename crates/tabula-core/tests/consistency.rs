mod common;

use axum::http::{Method, StatusCode};
use common::TestApp;
use serde_json::json;
use sqlx::PgPool;

#[sqlx::test]
async fn fields_whose_column_vanished_are_broken_and_can_only_be_deleted(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let admin = app.setup_admin().await;
    let project = app.create_project(&admin, "Studio ops").await;
    let table = app
        .create_table(&admin, project["id"].as_str().unwrap(), "Invoices")
        .await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let clients = app
        .create_table(&admin, project["id"].as_str().unwrap(), "Clients")
        .await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let due = app
        .add_field(&admin, &table, json!({ "name": "Due", "type": "date" }))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let links = app
        .add_field(
            &admin,
            &table,
            json!({ "name": "Clients", "type": "link", "options": { "linkTableId": clients } }),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    app.sql("ALTER TABLE studio_ops.invoices DROP COLUMN due")
        .await;
    app.sql("DROP TABLE studio_ops.invoices__clients").await;
    tabula_core::check_schema(&pool).await.unwrap();

    let fields = app
        .get(&format!("/api/tables/{table}"), Some(&admin))
        .await
        .body["fields"]
        .clone();
    let broken: Vec<bool> = fields
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["broken"].as_bool().unwrap())
        .collect();
    assert_eq!(broken, [false, true, true]);

    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{due}"),
            Some(json!({ "name": "Due date" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST);
    let res = app
        .call(
            Method::DELETE,
            &format!("/api/fields/{links}"),
            None,
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);

    // Putting the column back un-breaks the field on the next check.
    app.sql("ALTER TABLE studio_ops.invoices ADD COLUMN due date")
        .await;
    tabula_core::check_schema(&pool).await.unwrap();
    let fields = app
        .get(&format!("/api/tables/{table}"), Some(&admin))
        .await
        .body["fields"]
        .clone();
    assert_eq!(fields[1]["broken"], false);
}
