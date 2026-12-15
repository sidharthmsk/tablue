mod common;

use axum::http::StatusCode;
use common::{Invoices, TestApp};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn total(app: &TestApp, inv: &Invoices, body: Value) -> Value {
    let res = app.query(&inv.admin, &inv.table, body).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body["total"].clone()
}

#[sqlx::test]
async fn totals_are_cached_until_the_table_changes(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let q = app.qualified(&inv.table).await;
    let done = json!({ "where": { (inv.f("done")): true } });
    let quietly = |sql: &str| {
        format!(
            "ALTER TABLE {q} DISABLE TRIGGER tabula_notify_insert; {sql};
             ALTER TABLE {q} ENABLE TRIGGER tabula_notify_insert"
        )
    };
    let mut events = app.events(&inv.admin).await;
    assert_eq!(total(&app, &inv, json!({})).await, 5);
    assert_eq!(total(&app, &inv, done.clone()).await, 2);

    // An insert that sends no event leaves the cached counts in place...
    app.sql(&quietly(&format!(
        "INSERT INTO {q} (_id, _order, done) VALUES ('rec_6', 6, true)"
    )))
    .await;
    assert_eq!(total(&app, &inv, json!({})).await, 5);
    assert_eq!(total(&app, &inv, done.clone()).await, 2);
    // ...while a query not counted before counts afresh.
    assert_eq!(total(&app, &inv, json!({ "search": "inv" })).await, 3);

    // An event for the table clears its counts before reaching the streams.
    app.sql(&format!("UPDATE {q} SET amount = 5 WHERE _id = 'rec_6'"))
        .await;
    assert_eq!(
        events.next().await,
        json!({ "kind": "record", "table": inv.table, "op": "update", "ids": ["rec_6"], "client": null })
    );
    assert_eq!(total(&app, &inv, json!({})).await, 6);
    assert_eq!(total(&app, &inv, done.clone()).await, 3);

    // API writes clear their table as they commit, without waiting for the event.
    app.sql(&format!(
        "ALTER TABLE {q} DISABLE TRIGGER tabula_notify_insert"
    ))
    .await;
    let res = app
        .create_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [{ "fields": { (inv.f("done")): true } }] }),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(total(&app, &inv, json!({})).await, 7);
    assert_eq!(total(&app, &inv, done).await, 4);
}
