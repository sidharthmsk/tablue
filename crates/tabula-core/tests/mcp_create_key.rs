//! `create_rows` with `key` (#140): rows already in the table, matched on a
//! key field, are skipped or updated instead of added again.

mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use common::{Invoices, TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn secret(app: &TestApp, cookie: &str, body: Value) -> String {
    let res = app
        .call(Method::POST, "/api/tokens", Some(body), Some(cookie))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body["secret"].as_str().unwrap().to_owned()
}

async fn rpc(app: &TestApp, token: &str, method: &str, params: Value) -> TestResponse {
    let req = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    app.send(req.body(Body::from(body.to_string())).unwrap())
        .await
}

/// Calls a tool; returns its parsed result, or Err with the error text.
async fn tool(app: &TestApp, token: &str, name: &str, args: Value) -> Result<Value, String> {
    let res = rpc(
        app,
        token,
        "tools/call",
        json!({ "name": name, "arguments": args }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let result = &res.body["result"];
    let text = result["content"][0]["text"].as_str().unwrap().to_owned();
    if result["isError"] == true {
        Err(text)
    } else {
        Ok(serde_json::from_str(&text).unwrap())
    }
}

/// The invoices fixture with a text `Source` field, and a write token.
async fn setup(app: &TestApp) -> (Invoices, String) {
    let inv = app.invoices().await;
    app.add_field(
        &inv.admin,
        &inv.table,
        json!({ "name": "Source", "type": "text" }),
    )
    .await;
    let token = secret(
        app,
        &inv.member,
        json!({ "name": "Sync", "scope": "write" }),
    )
    .await;
    (inv, token)
}

/// How many rows hold each Source value, by value.
async fn sources(app: &TestApp, table: &str) -> Vec<(String, i64)> {
    let q = app.qualified(table).await;
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT source, count(*) FROM {q} WHERE source IS NOT NULL GROUP BY source ORDER BY source COLLATE \"C\""
    )))
    .fetch_all(&app.pool)
    .await
    .unwrap()
}

async fn row_count(app: &TestApp, table: &str) -> i64 {
    let q = app.qualified(table).await;
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {q}")))
        .fetch_one(&app.pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn skip_leaves_existing_rows_and_empty_keys_are_always_added(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, token) = setup(&app).await;
    let before = row_count(&app, &inv.table).await;

    let first = tool(
        &app,
        &token,
        "create_rows",
        json!({
            "table_id": inv.table,
            "key": "source",
            "rows": [
                { "Name": "Coffee", "Amount": 4, "Source": "msg-a" },
                { "Name": "Lunch", "Amount": 12, "Source": "msg-b" },
            ],
        }),
    )
    .await
    .unwrap();
    assert_eq!(
        (&first["created"], &first["skipped"], &first["updated"]),
        (&json!(2), &json!(0), &json!(0))
    );
    let a = first["rows"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(first["rows"][0]["result"], "created");
    assert_eq!(first["rows"][0]["fields"]["Name"], "Coffee");

    // msg-a is there already: skipped, and its row keeps what it had. Rows
    // with no key, an empty one or null are added every time.
    let second = tool(
        &app,
        &token,
        "create_rows",
        json!({
            "table_id": inv.table,
            "key": "Source",
            "rows": [
                { "Name": "No source" },
                { "Name": "Coffee again", "Amount": 99, "Source": "msg-a" },
                { "Name": "Blank", "Source": "" },
                { "Name": "Null", "Source": null },
                { "Name": "Dinner", "Source": "msg-c" },
            ],
        }),
    )
    .await
    .unwrap();
    let results: Vec<&str> = second["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["result"].as_str().unwrap())
        .collect();
    assert_eq!(
        results,
        ["created", "skipped", "created", "created", "created"]
    );
    assert_eq!(
        (&second["created"], &second["skipped"], &second["updated"]),
        (&json!(4), &json!(1), &json!(0))
    );
    let skipped = &second["rows"][1];
    assert_eq!(skipped["id"], a.as_str());
    assert_eq!(
        skipped["fields"]["Name"], "Coffee",
        "the existing row as saved"
    );
    assert_eq!(skipped["fields"]["Amount"], 4.0);

    // Matching is exact: another case is another value.
    let third = tool(
        &app,
        &token,
        "create_rows",
        json!({ "table_id": inv.table, "key": "Source", "rows": [{ "Source": "MSG-A" }, { "Name": "No source" }] }),
    )
    .await
    .unwrap();
    assert_eq!(third["rows"][0]["result"], "created");
    assert_eq!(third["rows"][1]["result"], "created");

    assert_eq!(row_count(&app, &inv.table).await, before + 8);
    assert_eq!(
        sources(&app, &inv.table).await,
        [
            ("MSG-A".to_owned(), 1),
            ("msg-a".to_owned(), 1),
            ("msg-b".to_owned(), 1),
            ("msg-c".to_owned(), 1),
        ]
    );
}

#[sqlx::test]
async fn update_writes_only_the_fields_sent(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, token) = setup(&app).await;
    let made = tool(
        &app,
        &token,
        "create_rows",
        json!({
            "table_id": inv.table,
            "key": "Source",
            "rows": [{ "Name": "Coffee", "Amount": 4, "Status": "Sent", "Source": "msg-a" }],
        }),
    )
    .await
    .unwrap();
    let id = made["rows"][0]["id"].as_str().unwrap().to_owned();
    let before = row_count(&app, &inv.table).await;

    let res = tool(
        &app,
        &token,
        "create_rows",
        json!({
            "table_id": inv.table,
            "key": "Source",
            "on_conflict": "update",
            "rows": [
                { "Amount": 5, "Status": "Paid", "Source": "msg-a" },
                { "Name": "Lunch", "Source": "msg-b" },
            ],
        }),
    )
    .await
    .unwrap();
    assert_eq!(res["rows"][0]["id"], id.as_str());
    assert_eq!(res["rows"][0]["result"], "updated");
    let fields = &res["rows"][0]["fields"];
    assert_eq!(fields["Amount"], 5.0);
    assert_eq!(fields["Status"], "Paid");
    assert_eq!(
        fields["Name"], "Coffee",
        "fields not sent keep their values"
    );
    assert_eq!(res["rows"][1]["result"], "created");
    assert_eq!(
        (&res["created"], &res["skipped"], &res["updated"]),
        (&json!(1), &json!(0), &json!(1))
    );
    assert_eq!(row_count(&app, &inv.table).await, before + 1);

    // A bad value in an updated row fails the call, named by its place in it.
    let err = tool(
        &app,
        &token,
        "create_rows",
        json!({
            "table_id": inv.table,
            "key": "Source",
            "on_conflict": "update",
            "rows": [{ "Source": "msg-new" }, { "Amount": "lots", "Source": "msg-a" }],
        }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("Amount needs a number"), "{err}");
    assert!(err.contains("records[1]"), "{err}");
    assert_eq!(
        row_count(&app, &inv.table).await,
        before + 1,
        "nothing saved"
    );
}

#[sqlx::test]
async fn a_key_sent_twice_in_one_call_saves_nothing(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, token) = setup(&app).await;
    let before = row_count(&app, &inv.table).await;
    let err = tool(
        &app,
        &token,
        "create_rows",
        json!({
            "table_id": inv.table,
            "key": "Source",
            "rows": [
                { "Source": "msg-a" },
                { "Source": "msg-b" },
                { "Source": "" },
                { "Source": "" },
                { "Source": "msg-a" },
            ],
        }),
    )
    .await
    .unwrap_err();
    assert!(
        err.starts_with("Rows 0 and 4 both have Source \"msg-a\""),
        "{err}"
    );
    assert_eq!(row_count(&app, &inv.table).await, before);
}

#[sqlx::test]
async fn keys_must_be_single_line_text_without_a_default(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, token) = setup(&app).await;
    app.add_field(
        &inv.admin,
        &inv.table,
        json!({ "name": "Ref", "type": "text", "options": { "defaultValue": "none" } }),
    )
    .await;
    let call = |extra: Value| {
        let mut args = json!({ "table_id": inv.table, "rows": [{ "Name": "x" }] });
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        tool(&app, &token, "create_rows", args)
    };

    // Email, phone and url keys work as text does.
    let ok = call(json!({ "key": "Email" })).await.unwrap();
    assert_eq!(ok["rows"][0]["result"], "created");

    for (key, wanted) in [
        (
            "Amount",
            "Amount is a currency field. A key must be a text, email, phone or url field.",
        ),
        ("Notes", "Notes is a longText field."),
        ("Issued", "Issued is a date field."),
        ("Status", "Status is a singleSelect field."),
        ("Client", "Client is a link field."),
        ("Ref", "Ref has a default value, so it can't be a key"),
        ("Nope", "This table has no field 'Nope' to use as key"),
    ] {
        let err = call(json!({ "key": key })).await.unwrap_err();
        assert!(err.starts_with(wanted), "{key}: {err}");
    }
    let err = call(json!({ "on_conflict": "update" })).await.unwrap_err();
    assert!(err.starts_with("on_conflict needs key"), "{err}");
    let err = call(json!({ "key": "Source", "on_conflict": "replace" }))
        .await
        .unwrap_err();
    assert!(err.contains("unknown variant `replace`"), "{err}");
}

#[sqlx::test]
async fn without_a_key_the_reply_is_unchanged(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, token) = setup(&app).await;
    for _ in 0..2 {
        let res = tool(
            &app,
            &token,
            "create_rows",
            json!({ "table_id": inv.table, "rows": [{ "Name": "Coffee", "Source": "msg-a" }] }),
        )
        .await
        .unwrap();
        let keys: Vec<&String> = res.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["rows", "titles"]);
        let row: Vec<&String> = res["rows"][0].as_object().unwrap().keys().collect();
        assert_eq!(row, ["fields", "id"]);
    }
    assert_eq!(sources(&app, &inv.table).await, [("msg-a".to_owned(), 2)]);
}

#[sqlx::test]
async fn concurrent_calls_never_add_a_key_twice(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, token) = setup(&app).await;
    // Six calls at once, each sending the same 40 keys in a different order,
    // half of them updating.
    let call = |n: usize| {
        let mut rows: Vec<Value> = (0..40)
            .map(|k| json!({ "Name": format!("call {n}"), "Source": format!("msg-{k:02}") }))
            .collect();
        rows.rotate_left(n * 7);
        let on = if n.is_multiple_of(2) {
            "skip"
        } else {
            "update"
        };
        tool(
            &app,
            &token,
            "create_rows",
            json!({ "table_id": inv.table, "key": "Source", "on_conflict": on, "rows": rows }),
        )
    };
    let (a, b, c, d, e, f) = tokio::join!(call(0), call(1), call(2), call(3), call(4), call(5));
    let replies = [a, b, c, d, e, f].map(Result::unwrap);
    let created: u64 = replies.iter().map(|r| r["created"].as_u64().unwrap()).sum();
    assert_eq!(created, 40, "each key created once across all calls");

    let counts = sources(&app, &inv.table).await;
    assert_eq!(counts.len(), 40);
    assert!(counts.iter().all(|(_, n)| *n == 1), "{counts:?}");
}

#[sqlx::test]
async fn keyed_writes_need_what_create_and_update_need(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, write) = setup(&app).await;
    tool(
        &app,
        &write,
        "create_rows",
        json!({ "table_id": inv.table, "key": "Source", "rows": [{ "Source": "msg-a" }] }),
    )
    .await
    .unwrap();

    let project = app
        .get(&format!("/api/tables/{}", inv.table), Some(&inv.admin))
        .await
        .body["table"]["projectId"]
        .as_str()
        .unwrap()
        .to_owned();
    // Invoices writable, Clients hidden: a link into Clients can't be set,
    // on an update by key just as with update_rows.
    let scoped = secret(
        &app,
        &inv.member,
        json!({ "name": "Scoped", "restricted": true, "grants": [
            { "projectId": project, "level": "write" },
            { "tableId": inv.clients, "level": "none" },
        ] }),
    )
    .await;
    let args = |on: &str| {
        json!({
            "table_id": inv.table,
            "key": "Source",
            "on_conflict": on,
            "rows": [{ "Source": "msg-a", "Client": "rec_c1" }],
        })
    };
    for on in ["skip", "update"] {
        let err = tool(&app, &scoped, "create_rows", args(on))
            .await
            .unwrap_err();
        assert!(err.contains("can't see, so it can't set it"), "{err}");
    }
    let err = tool(
        &app,
        &scoped,
        "update_rows",
        json!({ "table_id": inv.table, "rows": [{ "id": "rec_1", "fields": { "Client": "rec_c1" } }] }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("can't see, so it can't set it"), "{err}");

    // A read-only grant refuses the call outright, as it does create_rows.
    let read = secret(
        &app,
        &inv.member,
        json!({ "name": "Reader", "restricted": true, "grants": [
            { "projectId": project, "level": "read" },
        ] }),
    )
    .await;
    let err = tool(&app, &read, "create_rows", args("update"))
        .await
        .unwrap_err();
    assert_eq!(err, "This access token can only read this table.");
    assert_eq!(sources(&app, &inv.table).await, [("msg-a".to_owned(), 1)]);
}
