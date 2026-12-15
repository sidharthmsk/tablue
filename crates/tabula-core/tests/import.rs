//! `POST /api/tables/:id/records/import`: CSV import batches (#60).

mod common;

use axum::http::{Method, StatusCode};
use common::{Invoices, TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn import(app: &TestApp, cookie: Option<&str>, table: &str, records: Value) -> TestResponse {
    app.call(
        Method::POST,
        &format!("/api/tables/{table}/records/import"),
        Some(json!({ "records": records })),
        cookie,
    )
    .await
}

async fn names(app: &TestApp, inv: &Invoices) -> Vec<Option<String>> {
    let q = app.qualified(&inv.table).await;
    app.strings(&format!("SELECT name FROM {q} ORDER BY _order"))
        .await
}

#[sqlx::test]
async fn creates_what_fits_and_reports_the_rest(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let (name, amount, client, contacts, owner) = (
        inv.f("name"),
        inv.f("amount"),
        inv.f("client"),
        inv.f("contacts"),
        inv.f("owner"),
    );
    let res = import(
        &app,
        Some(&inv.member),
        &inv.table,
        json!([
            { "fields": { (name): "A", (amount): 10, (client): ["rec_c1"], (contacts): ["rec_c1", "rec_c2"] } },
            { "fields": { (name): "B", (amount): "lots" } },
            { "fields": { (name): "C", (client): ["rec_nope"] } },
            { "fields": { (name): "D", "fld_unknown": 1 } },
            { "fields": { (name): "E", (owner): "usr_nobody" } },
            { "fields": { (name): "F", (contacts): ["rec_c3", "rec_gone"] } },
            { "fields": { (name): "G" } },
        ]),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["created"].as_array().unwrap().len(), 2);
    let failed: Vec<(u64, Option<&str>)> = res.body["failed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["index"].as_u64().unwrap(), f["fieldId"].as_str()))
        .collect();
    assert_eq!(
        failed,
        [
            (1, Some(amount)),
            (2, Some(client)),
            (3, Some("fld_unknown")),
            (4, Some(owner)),
            (5, Some(contacts)),
        ]
    );
    assert!(
        res.body["failed"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["message"].as_str().is_some_and(|m| !m.is_empty()))
    );

    // Appended after the existing five, in file order, with their links.
    let all = names(&app, &inv).await;
    assert_eq!(&all[5..], [Some("A".to_owned()), Some("G".to_owned())]);
    let id = res.body["created"][0].as_str().unwrap();
    let got = app
        .get(
            &format!("/api/tables/{}/records/{id}", inv.table),
            Some(&inv.member),
        )
        .await;
    assert_eq!(got.body["records"][0]["fields"][client], json!(["rec_c1"]));
    assert_eq!(
        got.body["records"][0]["fields"][contacts],
        json!(["rec_c1", "rec_c2"])
    );
    // Made by the importer.
    assert_eq!(got.body["meta"]["createdBy"], json!(inv.member_id));
}

#[sqlx::test]
async fn a_batch_where_nothing_fits_creates_nothing(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let res = import(
        &app,
        Some(&inv.admin),
        &inv.table,
        json!([{ "fields": { (inv.f("issued")): "yesterday" } }]),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["created"], json!([]));
    assert_eq!(res.body["failed"][0]["index"], 0);
    let empty = import(&app, Some(&inv.admin), &inv.table, json!([])).await;
    assert_eq!(empty.body, json!({ "created": [], "failed": [] }));
    assert_eq!(names(&app, &inv).await.len(), 5);
}

#[sqlx::test]
async fn batches_are_capped_at_1000(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let row = json!({ "fields": { (inv.f("name")): "x" } });
    let res = import(
        &app,
        Some(&inv.admin),
        &inv.table,
        Value::Array(vec![row.clone(); 1001]),
    )
    .await;
    assert_eq!(res.status, StatusCode::PAYLOAD_TOO_LARGE, "{}", res.text);
    assert_eq!(names(&app, &inv).await.len(), 5);
    let res = import(
        &app,
        Some(&inv.admin),
        &inv.table,
        Value::Array(vec![row; 1000]),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["created"].as_array().unwrap().len(), 1000);
}

#[sqlx::test]
async fn needs_a_signed_in_writer(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let rows = json!([{ "fields": { (inv.f("name")): "x" } }]);
    let res = import(&app, None, &inv.table, rows.clone()).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.text);
    let res = import(&app, Some(&inv.admin), "tbl_missing", rows.clone()).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.text);

    // An app granted only read on Invoices can't import into it.
    let ws = app.get("/api/workspace", Some(&inv.admin)).await;
    let project = ws.body["projects"][0]["id"].as_str().unwrap().to_owned();
    let src = format!(
        "export default function m(r, t) {{ t.table('{}'); }}",
        inv.table
    );
    let res = app
        .call(
            Method::POST,
            &format!("/api/projects/{project}/apps"),
            Some(json!({ "name": "Viewer", "access": { (inv.table.clone()): { "level": "read", "fields": [] } }, "source": src, "lang": "js" })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let id = res.body["id"].as_str().unwrap().to_owned();
    let session = app
        .call(
            Method::POST,
            &format!("/api/apps/{id}/session"),
            None,
            Some(&inv.admin),
        )
        .await;
    let token = session.body["token"].as_str().unwrap().to_owned();
    let res = app
        .call_with(
            Method::POST,
            &format!("/api/tables/{}/records/import", inv.table),
            Some(json!({ "records": rows })),
            Some(&inv.admin),
            &[("X-Tabula-App", &token)],
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.text);
    assert_eq!(names(&app, &inv).await.len(), 5);
}
