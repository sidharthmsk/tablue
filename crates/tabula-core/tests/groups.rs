mod common;

use axum::http::{Method, StatusCode};
use common::{Invoices, TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn groups(app: &TestApp, inv: &Invoices, body: Value) -> TestResponse {
    app.call(
        Method::POST,
        &format!("/api/tables/{}/records/groups", inv.table),
        Some(body),
        Some(&inv.admin),
    )
    .await
}

async fn totals(app: &TestApp, inv: &Invoices, body: Value) -> TestResponse {
    app.call(
        Method::POST,
        &format!("/api/tables/{}/records/aggregate", inv.table),
        Some(body),
        Some(&inv.admin),
    )
    .await
}

fn pairs(res: &TestResponse) -> Vec<(Value, u64)> {
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (g["value"].clone(), g["count"].as_u64().unwrap()))
        .collect()
}

#[sqlx::test]
async fn groups_follow_the_fields_sort_order(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;

    let res = groups(&app, &inv, json!({ "field": inv.f("status") })).await;
    assert_eq!(
        pairs(&res),
        [
            (json!("Draft"), 1),
            (json!("Sent"), 1),
            (json!("Paid"), 1),
            (json!("Overdue"), 1),
            (Value::Null, 1)
        ]
    );

    let res = groups(
        &app,
        &inv,
        json!({ "field": inv.f("status"), "where": { (inv.f("done")): true } }),
    )
    .await;
    assert_eq!(pairs(&res), [(json!("Paid"), 1), (json!("Overdue"), 1)]);

    let res = groups(&app, &inv, json!({ "field": inv.f("done") })).await;
    assert_eq!(pairs(&res), [(json!(false), 3), (json!(true), 2)]);

    let res = groups(&app, &inv, json!({ "field": inv.f("owner") })).await;
    assert_eq!(
        pairs(&res),
        [
            (json!(inv.admin_id), 2),
            (json!(inv.member_id), 1),
            (Value::Null, 2)
        ]
    );

    let res = groups(&app, &inv, json!({ "field": inv.f("client") })).await;
    assert_eq!(
        pairs(&res),
        [
            (json!(["rec_c1"]), 2),
            (json!(["rec_c2"]), 1),
            (json!(["rec_c3"]), 1),
            (Value::Null, 1)
        ]
    );
    assert_eq!(
        res.body["titles"],
        json!({ "rec_c1": "Kestrel Labs", "rec_c2": "Monsoon Coffee", "rec_c3": null })
    );
}

#[sqlx::test]
async fn blank_text_groups_with_empty(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let q = app.qualified(&inv.table).await;
    app.sql(&format!(
        "INSERT INTO {q} (_id, _order, name) VALUES ('rec_6', 6, '')"
    ))
    .await;
    let res = groups(&app, &inv, json!({ "field": inv.f("name") })).await;
    assert_eq!(
        pairs(&res),
        [
            (json!("50% off_"), 1),
            (json!("INV-1"), 1),
            (json!("INV-2"), 1),
            (json!("inv-3"), 1),
            (Value::Null, 2)
        ]
    );
}

#[sqlx::test]
async fn some_fields_cant_be_grouped(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let res = groups(&app, &inv, json!({ "field": inv.f("contacts") })).await;
    assert_eq!(
        (res.status, res.code()),
        (StatusCode::BAD_REQUEST, "invalid_query")
    );
    assert_eq!(res.body["error"]["path"], "field");

    let q = app.qualified(&inv.table).await;
    app.sql(&format!(
        "INSERT INTO {q} (_id, _order, name) SELECT 'rec_x' || g, 10 + g, 'n' || g FROM generate_series(1, 1001) g"
    ))
    .await;
    let res = groups(&app, &inv, json!({ "field": inv.f("name") })).await;
    assert_eq!(res.code(), "invalid_query");
}

#[sqlx::test]
async fn totals_add_up(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let item = |key: &str, func: &str| json!({ "field": inv.f(key), "fn": func });
    let res = totals(&app, &inv, json!({ "items": [
        item("amount", "sum"), item("amount", "avg"), item("amount", "min"), item("amount", "max"),
        item("issued", "min"), item("issued", "max"), item("status", "empty"), item("status", "filled"),
        item("done", "empty"), item("done", "filled"), item("contacts", "empty"), item("name", "count"),
        item("notes", "empty"),
    ] })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(
        res.body["values"],
        json!([
            98500.5,
            24625.125,
            0.0,
            42000.0,
            "2025-09-01",
            "2025-10-01",
            1,
            4,
            3,
            2,
            3,
            5,
            3
        ])
    );

    let res = totals(
        &app,
        &inv,
        json!({ "items": [item("amount", "sum")], "where": { (inv.f("done")): true } }),
    )
    .await;
    assert_eq!(res.body["values"], json!([80000.0]));

    let res = totals(&app, &inv, json!({ "items": [] })).await;
    assert_eq!(res.body["values"], json!([]));

    let res = totals(&app, &inv, json!({ "items": [item("name", "avg")] })).await;
    assert_eq!(
        (res.code(), res.body["error"]["path"].as_str()),
        ("invalid_query", Some("items[0].fn"))
    );

    let res = totals(
        &app,
        &inv,
        json!({ "items": [{ "field": "fld_nope00", "fn": "count" }] }),
    )
    .await;
    assert_eq!(
        (res.code(), res.body["error"]["path"].as_str()),
        ("field_not_found", Some("items[0].field"))
    );
}
