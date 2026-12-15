mod common;

use axum::http::StatusCode;
use common::{Invoices, TestApp};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn ids(app: &TestApp, inv: &Invoices, body: Value) -> Vec<String> {
    app.ids(&inv.admin, &inv.table, body).await
}

fn recs(n: &[u8]) -> Vec<String> {
    n.iter().map(|i| format!("rec_{i}")).collect()
}

#[sqlx::test]
async fn text_operators(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let (name, notes, email) = (inv.f("name"), inv.f("notes"), inv.f("email"));
    let cases = [
        (json!({ (name): "inv-1" }), recs(&[1])),
        (json!({ (name): { "isNot": "INV-1" } }), recs(&[2, 3, 4, 5])),
        (json!({ (name): { "contains": "inv" } }), recs(&[1, 2, 3])),
        (json!({ (name): { "contains": "%" } }), recs(&[4])),
        (json!({ (name): { "contains": "_" } }), recs(&[4])),
        (json!({ (name): { "empty": true } }), recs(&[5])),
        (json!({ (name): "" }), recs(&[5])),
        (json!({ (notes): { "empty": true } }), recs(&[2, 3, 5])),
        (json!({ (notes): { "empty": false } }), recs(&[1, 4])),
        (json!({ (email): { "is": "A@X.COM" } }), recs(&[1])),
    ];
    for (w, expected) in cases {
        assert_eq!(
            ids(&app, &inv, json!({ "where": w })).await,
            expected,
            "{w}"
        );
    }
}

#[sqlx::test]
async fn number_and_date_operators(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let (amount, issued) = (inv.f("amount"), inv.f("issued"));
    let cases = [
        (json!({ (amount): { "gt": 18500 } }), recs(&[1, 2, 4])),
        (json!({ (amount): { "lte": 18500.5 } }), recs(&[2, 5])),
        (json!({ (amount): 0 }), recs(&[5])),
        (json!({ (amount): { "empty": true } }), recs(&[3])),
        (json!({ (issued): "2025-09-01" }), recs(&[1, 5])),
        (
            json!({ (issued): { "before": "2025-09-03" } }),
            recs(&[1, 5]),
        ),
        (
            json!({ (issued): { "after": "2025-09-01" } }),
            recs(&[2, 4]),
        ),
        (json!({ (issued): { "empty": true } }), recs(&[3])),
    ];
    for (w, expected) in cases {
        assert_eq!(
            ids(&app, &inv, json!({ "where": w })).await,
            expected,
            "{w}"
        );
    }
    let res = app
        .query(
            &inv.admin,
            &inv.table,
            json!({ "where": { (issued): "2025-02-30" } }),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST);
    assert_eq!(res.code(), "invalid_query");
}

#[sqlx::test]
async fn select_user_checkbox_link_and_id_operators(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let (status, owner, done) = (inv.f("status"), inv.f("owner"), inv.f("done"));
    let (client, contacts) = (inv.f("client"), inv.f("contacts"));
    let cases = [
        (json!({ (status): "Paid" }), recs(&[1])),
        (
            json!({ (status): { "isNot": "Paid" } }),
            recs(&[2, 3, 4, 5]),
        ),
        (
            json!({ (status): { "in": ["Sent", "Draft"] } }),
            recs(&[2, 5]),
        ),
        (json!({ (status): { "empty": true } }), recs(&[3])),
        (json!({ (owner): "me" }), recs(&[1, 4])),
        (json!({ (owner): { "in": [inv.member_id] } }), recs(&[2])),
        (json!({ (owner): { "empty": true } }), recs(&[3, 5])),
        (json!({ (done): true }), recs(&[1, 4])),
        (json!({ (done): false }), recs(&[2, 3, 5])),
        (json!({ (client): { "has": "rec_c1" } }), recs(&[1, 5])),
        (json!({ (client): { "empty": true } }), recs(&[3])),
        (json!({ (contacts): { "has": "rec_c1" } }), recs(&[1])),
        (json!({ (contacts): { "has": "rec_c3" } }), recs(&[4])),
        (json!({ (contacts): { "empty": true } }), recs(&[2, 3, 5])),
        (json!({ "id": { "in": ["rec_2", "rec_4"] } }), recs(&[2, 4])),
        (json!({ "id": "rec_3" }), recs(&[3])),
    ];
    for (w, expected) in cases {
        assert_eq!(
            ids(&app, &inv, json!({ "where": w })).await,
            expected,
            "{w}"
        );
    }
    // "me" is whoever is asking.
    let mine = app
        .ids(
            &inv.member,
            &inv.table,
            json!({ "where": { (owner): "me" } }),
        )
        .await;
    assert_eq!(mine, recs(&[2]));
}

#[sqlx::test]
async fn and_or_nest(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let w = json!({ "or": [
        { (inv.f("status")): "Paid" },
        { "and": [{ (inv.f("done")): true }, { (inv.f("amount")): { "gt": 30000 } }] },
    ] });
    assert_eq!(ids(&app, &inv, json!({ "where": w })).await, recs(&[1, 4]));
    assert_eq!(
        ids(&app, &inv, json!({ "where": { "and": [] } })).await,
        recs(&[1, 2, 3, 4, 5])
    );
    assert_eq!(
        ids(&app, &inv, json!({ "where": { "or": [] } })).await,
        recs(&[])
    );
}

#[sqlx::test]
async fn sorting(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let sort = |field: &str, dir: &str| json!({ "sort": [{ "field": field, "dir": dir }] });
    assert_eq!(ids(&app, &inv, json!({})).await, recs(&[1, 2, 3, 4, 5]));
    assert_eq!(
        ids(&app, &inv, sort(inv.f("amount"), "desc")).await,
        recs(&[1, 4, 2, 5, 3])
    );
    assert_eq!(
        ids(&app, &inv, sort(inv.f("amount"), "asc")).await,
        recs(&[5, 2, 4, 1, 3])
    );
    // Choice order, not alphabetical; empty last.
    assert_eq!(
        ids(&app, &inv, sort(inv.f("status"), "asc")).await,
        recs(&[5, 2, 1, 4, 3])
    );
    // By the linked record's title; an untitled client before no client.
    assert_eq!(
        ids(&app, &inv, sort(inv.f("client"), "asc")).await,
        recs(&[1, 5, 2, 4, 3])
    );
    // By the person's name.
    assert_eq!(
        ids(&app, &inv, sort(inv.f("owner"), "asc")).await,
        recs(&[1, 4, 2, 3, 5])
    );
    assert_eq!(
        ids(&app, &inv, sort(inv.f("name"), "asc")).await,
        recs(&[4, 1, 2, 3, 5])
    );
    let two = json!({ "sort": [
        { "field": inv.f("done"), "dir": "desc" },
        { "field": inv.f("amount"), "dir": "asc" },
    ] });
    assert_eq!(ids(&app, &inv, two).await, recs(&[4, 1, 5, 2, 3]));
}

#[sqlx::test]
async fn search(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let search = |s: &str| json!({ "search": s });
    assert_eq!(ids(&app, &inv, search("rush")).await, recs(&[1, 4]));
    assert_eq!(ids(&app, &inv, search("paid")).await, recs(&[1]));
    assert_eq!(ids(&app, &inv, search("%")).await, recs(&[4]));
    assert_eq!(ids(&app, &inv, search("A@X")).await, recs(&[1]));
    // Numbers as typed, dates as ISO or as shown, people, and link titles.
    assert_eq!(ids(&app, &inv, search("18500.5")).await, recs(&[2]));
    assert_eq!(ids(&app, &inv, search("2025-10")).await, recs(&[4]));
    assert_eq!(ids(&app, &inv, search("01 sep")).await, recs(&[1, 5]));
    assert_eq!(ids(&app, &inv, search("hopper")).await, recs(&[2]));
    assert_eq!(ids(&app, &inv, search("kestrel")).await, recs(&[1, 5]));
    assert_eq!(ids(&app, &inv, search("monsoon")).await, recs(&[1, 2]));
    let both = json!({ "search": "inv", "where": { (inv.f("done")): false } });
    assert_eq!(ids(&app, &inv, both).await, recs(&[2, 3]));
}

#[sqlx::test]
async fn pages_values_and_titles(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;

    let first = app
        .query(&inv.admin, &inv.table, json!({ "limit": 2 }))
        .await;
    assert_eq!(first.body["total"], 5);
    let cursor = first.body["cursor"].as_str().unwrap().to_owned();
    let second = app
        .query(
            &inv.admin,
            &inv.table,
            json!({ "limit": 2, "cursor": cursor }),
        )
        .await;
    let ids_of = |b: &Value| -> Vec<String> {
        b["records"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(ids_of(&second.body), recs(&[3, 4]));
    let cursor = second.body["cursor"].as_str().unwrap().to_owned();
    let third = app
        .query(
            &inv.admin,
            &inv.table,
            json!({ "limit": 2, "cursor": cursor }),
        )
        .await;
    assert_eq!(ids_of(&third.body), recs(&[5]));
    assert_eq!(third.body["cursor"], Value::Null);
    assert_eq!(ids(&app, &inv, json!({ "offset": 4 })).await, recs(&[5]));

    let all = app.query(&inv.admin, &inv.table, json!({})).await;
    assert_eq!(
        all.body["records"][0]["fields"],
        json!({
            (inv.f("name")): "INV-1", (inv.f("notes")): "Rush job", (inv.f("amount")): 42000.0,
            (inv.f("status")): "Paid", (inv.f("issued")): "2025-09-01", (inv.f("done")): true,
            (inv.f("owner")): inv.admin_id, (inv.f("client")): ["rec_c1"],
            (inv.f("contacts")): ["rec_c2", "rec_c1"], (inv.f("email")): "a@x.com",
        })
    );
    let r3 = &all.body["records"][2]["fields"];
    assert_eq!(r3[inv.f("notes")], "");
    assert_eq!(r3[inv.f("amount")], Value::Null);
    assert_eq!(r3[inv.f("done")], false);
    assert_eq!(r3[inv.f("contacts")], Value::Null);

    let links = app
        .query(
            &inv.admin,
            &inv.table,
            json!({ "fields": [inv.f("client"), inv.f("contacts")] }),
        )
        .await;
    let keys: Vec<&String> = links.body["records"][0]["fields"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    assert_eq!(keys.len(), 2);
    assert_eq!(
        links.body["titles"],
        json!({ "rec_c1": "Kestrel Labs", "rec_c2": "Monsoon Coffee", "rec_c3": null })
    );
}

#[sqlx::test]
async fn bad_queries_name_what_is_wrong(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let ask = |body: Value| app.query(&inv.admin, &inv.table, body);

    let res = ask(json!({ "where": { "fld_nope00": 1 } })).await;
    assert_eq!(
        (res.status, res.code()),
        (StatusCode::NOT_FOUND, "field_not_found")
    );
    assert_eq!(res.body["error"]["path"], "where.fld_nope00");

    let res =
        ask(json!({ "where": { "and": [{ (inv.f("amount")): { "contains": "1" } }] } })).await;
    assert_eq!(
        (res.status, res.code()),
        (StatusCode::BAD_REQUEST, "invalid_query")
    );
    assert_eq!(
        res.body["error"]["path"],
        format!("where.and[0].{}", inv.f("amount"))
    );
    assert_eq!(res.body["error"]["message"], "Amount can't use 'contains'");

    let res = ask(json!({ "sort": [{ "field": inv.f("contacts"), "dir": "asc" }] })).await;
    assert_eq!(res.code(), "invalid_query");
    assert_eq!(res.body["error"]["path"], "sort[0].field");

    let res = ask(json!({ "fields": ["fld_nope00"] })).await;
    assert_eq!(res.body["error"]["path"], "fields[0]");

    for body in [
        json!({ "limit": 0 }),
        json!({ "limit": 501 }),
        json!({ "cursor": "x", "offset": 1 }),
        json!({ "cursor": "@@" }),
    ] {
        let res = ask(body).await;
        assert_eq!(
            (res.status, res.code()),
            (StatusCode::BAD_REQUEST, "invalid_request")
        );
    }

    let res = app.query(&inv.admin, "tbl_nope00", json!({})).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = app
        .call(
            axum::http::Method::POST,
            &format!("/api/tables/{}/records/query", inv.table),
            Some(json!({})),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn broken_fields_are_skipped(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let q = app.qualified(&inv.table).await;
    app.sql(&format!(
        "ALTER TABLE {q} DROP COLUMN email;
         UPDATE tabula.fields SET broken = true WHERE id = '{}'",
        inv.f("email")
    ))
    .await;
    let res = app.query(&inv.admin, &inv.table, json!({})).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert!(
        res.body["records"][0]["fields"]
            .get(inv.f("email"))
            .is_none()
    );
    let res = app
        .query(
            &inv.admin,
            &inv.table,
            json!({ "where": { (inv.f("email")): "x" } }),
        )
        .await;
    assert_eq!(res.code(), "invalid_query");
}

#[sqlx::test]
async fn ids_only_and_one_entry_groups(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let res = app
        .query(&inv.admin, &inv.table, json!({ "fields": [], "limit": 2 }))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(
        res.body["records"],
        json!([{ "id": "rec_1", "fields": {} }, { "id": "rec_2", "fields": {} }])
    );
    assert_eq!(
        (&res.body["total"], &res.body["titles"]),
        (&json!(5), &json!({}))
    );

    for group in ["and", "or"] {
        let one = json!({ "where": { (group): [{ "id": { "is": "rec_3" } }] } });
        assert_eq!(ids(&app, &inv, one).await, recs(&[3]));
    }

    // The client's "does the edited record still match?" check.
    let check = |rid: &str| {
        json!({
            "where": { "and": [{ (inv.f("done")): true }, { "id": { "is": rid } }] },
            "fields": [], "limit": 1,
        })
    };
    assert_eq!(ids(&app, &inv, check("rec_1")).await, recs(&[1]));
    assert_eq!(ids(&app, &inv, check("rec_2")).await, Vec::<String>::new());
}
