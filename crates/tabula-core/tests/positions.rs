mod common;

use axum::http::{Method, StatusCode};
use common::{Invoices, TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;

fn new_ids(res: &TestResponse) -> Vec<String> {
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .collect()
}

async fn order(app: &TestApp, inv: &Invoices) -> Vec<String> {
    app.ids(&inv.admin, &inv.table, json!({})).await
}

async fn move_to(app: &TestApp, inv: &Invoices, rid: &str, body: Value) -> TestResponse {
    app.call(
        Method::POST,
        &format!("/api/tables/{}/records/{rid}/move", inv.table),
        Some(body),
        Some(&inv.admin),
    )
    .await
}

#[sqlx::test]
async fn new_records_go_where_they_are_asked(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let two = json!([{ "fields": {} }, { "fields": {} }]);

    let res = app
        .create_records(
            &inv.admin,
            &inv.table,
            json!({ "records": two, "after": "rec_2" }),
        )
        .await;
    let ids = new_ids(&res);
    assert_eq!(
        order(&app, &inv).await,
        [
            "rec_1",
            "rec_2",
            ids[0].as_str(),
            ids[1].as_str(),
            "rec_3",
            "rec_4",
            "rec_5"
        ]
    );

    let res = app
        .create_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [{ "fields": {} }], "before": "rec_1" }),
        )
        .await;
    let first = new_ids(&res).remove(0);
    assert_eq!(order(&app, &inv).await[0], first);

    let res = app
        .create_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [{ "fields": {} }] }),
        )
        .await;
    let last = new_ids(&res).remove(0);
    assert_eq!(order(&app, &inv).await.last(), Some(&last));

    let res = app
        .create_records(
            &inv.admin,
            &inv.table,
            json!({ "records": two, "before": "rec_1", "after": "rec_2" }),
        )
        .await;
    assert_eq!(
        (res.code(), &res.body["error"]["path"]),
        ("invalid_request", &json!("before"))
    );
    let res = app
        .create_records(
            &inv.admin,
            &inv.table,
            json!({ "records": two, "after": "rec_nope" }),
        )
        .await;
    assert_eq!(
        (res.code(), &res.body["error"]["path"]),
        ("not_found", &json!("after"))
    );
}

#[sqlx::test]
async fn moving_a_card_sets_its_place_and_value(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let status = inv.f("status");

    let res = move_to(
        &app,
        &inv,
        "rec_5",
        json!({ "after": "rec_1", "fields": { (status): "Paid" } }),
    )
    .await;
    assert_eq!(new_ids(&res), ["rec_5"]);
    assert_eq!(res.body["records"][0]["fields"][status], "Paid");
    assert_eq!(
        order(&app, &inv).await,
        ["rec_1", "rec_5", "rec_2", "rec_3", "rec_4"]
    );

    let res = move_to(&app, &inv, "rec_1", json!({ "before": "rec_4" })).await;
    assert_eq!(new_ids(&res), ["rec_1"]);
    assert_eq!(
        order(&app, &inv).await,
        ["rec_5", "rec_2", "rec_3", "rec_1", "rec_4"]
    );

    // A bad value moves nothing.
    let res = move_to(
        &app,
        &inv,
        "rec_4",
        json!({ "after": "rec_5", "fields": { (status): "Nope" } }),
    )
    .await;
    assert_eq!(res.code(), "invalid_value");
    assert_eq!(res.body["error"]["path"], format!("fields.{status}"));
    assert_eq!(
        order(&app, &inv).await,
        ["rec_5", "rec_2", "rec_3", "rec_1", "rec_4"]
    );

    // With neither before nor after, the record goes to the end: a card dropped in an empty column.
    let res = move_to(
        &app,
        &inv,
        "rec_2",
        json!({ "fields": { (status): "Draft" } }),
    )
    .await;
    assert_eq!(
        res.body["records"][0]["fields"][status], "Draft",
        "{}",
        res.text
    );
    assert_eq!(
        order(&app, &inv).await,
        ["rec_5", "rec_3", "rec_1", "rec_4", "rec_2"]
    );

    for (rid, body, code) in [
        ("rec_4", json!({ "after": "rec_4" }), "invalid_request"),
        (
            "rec_4",
            json!({ "before": "rec_1", "after": "rec_2" }),
            "invalid_request",
        ),
        ("rec_nope", json!({ "after": "rec_1" }), "not_found"),
        ("rec_4", json!({ "after": "rec_nope" }), "not_found"),
    ] {
        let res = move_to(&app, &inv, rid, body.clone()).await;
        assert_eq!(res.code(), code, "{rid} {body}: {}", res.text);
    }
}

#[sqlx::test]
async fn crowded_positions_renumber_the_table(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let q = app.qualified(&inv.table).await;
    // rec_1 at 1, then 1e-10 apart: no room for a midpoint.
    app.sql(&format!(
        "UPDATE {q} SET _order = 1 + (substr(_id, 5)::int - 1) * 1e-10"
    ))
    .await;
    let stamps = format!("SELECT _updated_at::text FROM {q} WHERE length(_id) = 5 ORDER BY _id");
    let before = app.strings(&stamps).await;

    let res = app
        .create_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [{ "fields": {} }], "after": "rec_1" }),
        )
        .await;
    let new = new_ids(&res).remove(0);
    assert_eq!(
        order(&app, &inv).await,
        ["rec_1", new.as_str(), "rec_2", "rec_3", "rec_4", "rec_5"]
    );
    assert_eq!(
        app.strings(&format!("SELECT _order::text FROM {q} ORDER BY _order"))
            .await,
        ["1", "1.5", "2", "3", "4", "5"].map(|s| Some(s.to_owned()))
    );
    assert_eq!(
        app.strings(&stamps).await,
        before,
        "renumbering isn't editing"
    );

    // Moving into a crowded gap renumbers too.
    app.sql(&format!(
        "UPDATE {q} SET _order = 2 + 1e-10 WHERE _id = 'rec_3'"
    ))
    .await;
    move_to(&app, &inv, "rec_5", json!({ "after": "rec_2" })).await;
    assert_eq!(
        order(&app, &inv).await,
        ["rec_1", new.as_str(), "rec_2", "rec_5", "rec_3", "rec_4"]
    );
}
