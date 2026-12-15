mod common;

use axum::http::{Method, StatusCode};
use common::{Invoices, TestApp};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn as_app(
    app: &TestApp,
    cookie: &str,
    token: &str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> common::TestResponse {
    app.call_with(method, path, body, Some(cookie), &[("X-Tabula-App", token)])
        .await
}

#[sqlx::test]
async fn the_home_app_grants_tables_from_any_project(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let other = app.create_project(&inv.admin, "Elsewhere").await;
    let other = other["id"].as_str().unwrap();
    let notes = app.create_table(&inv.admin, other, "Notes").await;
    let notes_table = notes["table"]["id"].as_str().unwrap().to_owned();
    let notes_primary = notes["fields"][0]["id"].as_str().unwrap().to_owned();
    let ungranted = app.create_table(&inv.admin, other, "Private").await;
    let ungranted = ungranted["table"]["id"].as_str().unwrap().to_owned();

    let source = format!(
        "export default function mount(root, tabula) {{ tabula.table('{0}'); tabula.table('{1}'); }}",
        inv.table, notes_table
    );
    let res = app
        .call(
            Method::POST,
            "/api/home-app",
            Some(json!({
                "name": "Home",
                "access": {
                    (inv.table.clone()): { "level": "read", "fields": [] },
                    (notes_table.clone()): { "level": "read", "fields": [] },
                },
                "source": source,
                "lang": "js",
            })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let id = res.body["id"].as_str().unwrap().to_owned();
    assert_eq!(res.body["projectId"], Value::Null);
    assert_eq!(res.body["currentVersion"], 1);
    assert_eq!(
        res.body["access"][&notes_table]["fields"],
        json!([notes_primary]),
        "the primary field is always granted"
    );

    let ws = app.get("/api/workspace", Some(&inv.member)).await;
    let home = ws.body["apps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == id.as_str())
        .unwrap();
    assert_eq!(home["projectId"], Value::Null);

    let res = app
        .call(
            Method::POST,
            &format!("/api/apps/{id}/session"),
            None,
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let token = res.body["token"].as_str().unwrap().to_owned();

    for table in [&inv.table, &notes_table] {
        let res = as_app(
            &app,
            &inv.admin,
            &token,
            Method::POST,
            &format!("/api/tables/{table}/records/query"),
            Some(json!({})),
        )
        .await;
        assert_eq!(res.status, StatusCode::OK, "{}: {}", table, res.text);
    }

    let res = as_app(
        &app,
        &inv.admin,
        &token,
        Method::POST,
        &format!("/api/tables/{ungranted}/records/query"),
        Some(json!({})),
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.text);
    assert_eq!(res.code(), "app_forbidden");

    let again = app
        .call(
            Method::POST,
            "/api/home-app",
            Some(json!({
                "name": "Another",
                "access": {},
                "source": "export default function mount() {}",
                "lang": "js",
            })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(again.status, StatusCode::CONFLICT, "{}", again.text);
    assert_eq!(again.code(), "home_app_exists");

    let moved = app
        .call(
            Method::POST,
            &format!("/api/apps/{id}/move"),
            Some(json!({})),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(moved.status, StatusCode::BAD_REQUEST, "{}", moved.text);

    let gone = app
        .call(
            Method::DELETE,
            &format!("/api/projects/{other}"),
            None,
            Some(&inv.admin),
        )
        .await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT, "{}", gone.text);
    let detail = app.get(&format!("/api/apps/{id}"), Some(&inv.admin)).await;
    assert_eq!(detail.status, StatusCode::OK, "{}", detail.text);
    assert!(detail.body["access"].get(&inv.table).is_some());
    assert!(detail.body["access"].get(&notes_table).is_none());
}

#[sqlx::test]
async fn home_grants_reject_a_table_that_does_not_exist(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv: Invoices = app.invoices().await;
    let res = app
        .call(
            Method::POST,
            "/api/home-app",
            Some(json!({
                "name": "Home",
                "access": { "tbl_NoSuch": { "level": "read", "fields": [] } },
                "source": "export default function mount() {}",
                "lang": "js",
            })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
    assert_eq!(res.code(), "invalid_value");
    assert_eq!(res.body["error"]["message"], "No such table");
}
