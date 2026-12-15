//! `query_rows` filters over MCP: `in` on text and the inclusive date
//! operators (#142), and the `@createdAt` / `@createdBy` built-ins (#143).

mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use common::{Invoices, TestApp};
use serde_json::{Value, json};
use sqlx::PgPool;

/// A whole-workspace write token for `cookie`; returns (id, secret).
async fn token(app: &TestApp, cookie: &str, name: &str) -> (String, String) {
    let res = app
        .call(
            Method::POST,
            "/api/tokens",
            Some(json!({ "name": name, "scope": "write" })),
            Some(cookie),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    (
        res.body["token"]["id"].as_str().unwrap().to_owned(),
        res.body["secret"].as_str().unwrap().to_owned(),
    )
}

async fn tool(app: &TestApp, secret: &str, name: &str, args: Value) -> Result<Value, String> {
    let body = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": name, "arguments": args },
    });
    let req = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {secret}"))
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.send(req).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let result = &res.body["result"];
    let text = result["content"][0]["text"].as_str().unwrap().to_owned();
    if result["isError"] == true {
        Err(text)
    } else {
        Ok(serde_json::from_str(&text).unwrap())
    }
}

/// Row IDs of a `query_rows` call, in the order returned.
async fn ids(app: &TestApp, secret: &str, args: Value) -> Vec<String> {
    let res = tool(app, secret, "query_rows", args).await.unwrap();
    res["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .collect()
}

async fn setup(app: &TestApp) -> (Invoices, String) {
    let inv = app.invoices().await;
    let (_, secret) = token(app, &inv.admin, "Sync").await;
    (inv, secret)
}

#[sqlx::test]
async fn schema_lists_the_new_operators(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, secret) = setup(&app).await;
    let schema = tool(
        &app,
        &secret,
        "get_table_schema",
        json!({ "table_id": inv.table }),
    )
    .await
    .unwrap();
    let ops = |name: &str| {
        schema["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .unwrap()["operators"]
            .clone()
    };
    assert_eq!(
        ops("Name"),
        json!(["is", "isNot", "contains", "in", "empty"])
    );
    assert_eq!(ops("Email"), ops("Name"));
    assert_eq!(
        ops("Issued"),
        json!(["is", "before", "after", "onOrBefore", "onOrAfter", "empty"])
    );
}

#[sqlx::test]
async fn text_in_matches_any_value_ignoring_case(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, secret) = setup(&app).await;
    let t = &inv.table;
    assert_eq!(
        ids(
            &app,
            &secret,
            json!({ "table_id": t, "where": { "Name": { "in": ["inv-1", "INV-3", "nope"] } } }),
        )
        .await,
        ["rec_1", "rec_3"]
    );
    // "" stands for an empty value, as it does for `is`.
    assert_eq!(
        ids(
            &app,
            &secret,
            json!({ "table_id": t, "where": { "Email": { "in": ["A@X.COM", ""] } } }),
        )
        .await,
        ["rec_1", "rec_2", "rec_3", "rec_4", "rec_5"]
    );
    assert_eq!(
        ids(
            &app,
            &secret,
            json!({ "table_id": t, "where": { "Name": { "in": [] } } }),
        )
        .await,
        Vec::<String>::new()
    );
    let too_many: Vec<String> = (0..=1000).map(|i| format!("v{i}")).collect();
    let err = tool(
        &app,
        &secret,
        "query_rows",
        json!({ "table_id": t, "where": { "Name": { "in": too_many } } }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("at most 1,000"), "{err}");
}

#[sqlx::test]
async fn inclusive_date_operators_keep_the_boundary_day(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, secret) = setup(&app).await;
    let t = &inv.table;
    // Issued: rec_1 and rec_5 on 09-01, rec_2 on 09-03, rec_4 on 10-01.
    let range = |from: &str, to: &str| {
        json!({ "table_id": t, "where": { "and": [
            { "Issued": { "onOrAfter": from } },
            { "Issued": { "onOrBefore": to } },
        ] } })
    };
    assert_eq!(
        ids(&app, &secret, range("2025-09-01", "2025-09-03")).await,
        ["rec_1", "rec_2", "rec_5"]
    );
    assert_eq!(
        ids(&app, &secret, range("2025-09-02", "2025-10-01")).await,
        ["rec_2", "rec_4"]
    );
    let exclusive = json!({ "table_id": t, "where": { "and": [
        { "Issued": { "after": "2025-09-01" } },
        { "Issued": { "before": "2025-10-01" } },
    ] } });
    assert_eq!(ids(&app, &secret, exclusive).await, ["rec_2"]);
}

/// Adds rows through `create_rows` as the token; returns their IDs.
async fn add(app: &TestApp, secret: &str, table: &str, names: &[&str]) -> Vec<String> {
    let rows: Vec<Value> = names.iter().map(|n| json!({ "Name": n })).collect();
    let res = tool(
        app,
        secret,
        "create_rows",
        json!({ "table_id": table, "rows": rows }),
    )
    .await
    .unwrap();
    res["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .collect()
}

/// Moves a row's creation time back, as if it were made `ago` earlier.
async fn age(app: &TestApp, table: &str, row: &str, ago: &str) {
    let q = app.qualified(table).await;
    app.sql(&format!(
        "UPDATE {q} SET _created_at = now() - interval '{ago}' WHERE _id = '{row}'"
    ))
    .await;
}

/// A moment `ago` before now, as a caller would send it.
async fn moment(app: &TestApp, ago: &str) -> String {
    app.strings(&format!(
        "SELECT to_char((now() - interval '{ago}') AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')"
    ))
    .await[0]
        .clone()
        .unwrap()
}

#[sqlx::test]
async fn built_ins_come_back_when_asked_for(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, secret) = setup(&app).await;
    let t = &inv.table;
    let made = add(&app, &secret, t, &["Bank 1"]).await;

    let res = tool(
        &app,
        &secret,
        "query_rows",
        json!({ "table_id": t, "fields": ["Name", "@createdAt", "@createdBy"], "where": { "id": { "in": [made[0], "rec_1"] } } }),
    )
    .await
    .unwrap();
    let rows = res["rows"].as_array().unwrap();
    // rec_1 came from psql, so no one made it.
    assert_eq!(rows[0]["id"], "rec_1");
    assert_eq!(rows[0]["fields"]["@createdBy"], Value::Null);
    assert_eq!(rows[1]["fields"]["Name"], "Bank 1");
    assert_eq!(rows[1]["fields"]["@createdBy"], json!(inv.admin_id));
    let at = rows[1]["fields"]["@createdAt"].as_str().unwrap();
    assert!(at.len() == 27 && at.ends_with('Z'), "{at}");

    // get_row says the same.
    let row = tool(
        &app,
        &secret,
        "get_row",
        json!({ "table_id": t, "row_id": made[0] }),
    )
    .await
    .unwrap();
    assert_eq!(row["createdBy"], json!(inv.admin_id));
    assert_eq!(row["createdAt"].as_str().unwrap(), at);

    // Without `fields`, every field comes back and no built-ins.
    let res = tool(
        &app,
        &secret,
        "query_rows",
        json!({ "table_id": t, "limit": 1 }),
    )
    .await
    .unwrap();
    let keys: Vec<&String> = res["rows"][0]["fields"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    assert!(keys.iter().all(|k| !k.starts_with('@')), "{keys:?}");

    let schema = tool(&app, &secret, "get_table_schema", json!({ "table_id": t }))
        .await
        .unwrap();
    assert_eq!(schema["builtIns"][0]["name"], "@createdAt");
    assert_eq!(
        schema["builtIns"][0]["operators"],
        json!(["is", "before", "after", "onOrBefore", "onOrAfter"])
    );
    assert_eq!(schema["builtIns"][1]["name"], "@createdBy");
}

#[sqlx::test]
async fn a_token_lists_the_rows_it_made_since_a_time(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, sync) = setup(&app).await;
    let (_, other) = token(&app, &inv.admin, "Other agent").await;
    let t = &inv.table;
    let old = add(&app, &sync, t, &["Old run"]).await;
    let new = add(&app, &sync, t, &["New 1", "New 2"]).await;
    let theirs = add(&app, &other, t, &["Other"]).await;
    let res = app
        .create_records(
            &inv.admin,
            t,
            json!({ "records": [{ "fields": { inv.f("name"): "By hand" } }] }),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let by_hand = res.body["records"][0]["id"].as_str().unwrap().to_owned();
    age(&app, t, &old[0], "2 days").await;
    let since = moment(&app, "1 day").await;

    // One call: rows this token made after a moment.
    let mine_since = json!({ "table_id": t, "where": { "and": [
        { "@createdBy": "this token" },
        { "@createdAt": { "after": since } },
    ] } });
    assert_eq!(ids(&app, &sync, mine_since.clone()).await, new);
    // The same filter from another token finds only its own.
    assert_eq!(ids(&app, &other, mine_since).await, theirs);

    let all_mine = json!({ "table_id": t, "where": { "@createdBy": { "is": "This Token" } } });
    let mut want = old.clone();
    want.extend(new.clone());
    assert_eq!(ids(&app, &sync, all_mine).await, want);

    // "me" is the token's owner, however the row was made.
    let by_me = json!({ "table_id": t, "where": { "@createdBy": "me" } });
    let mut want = want.clone();
    want.extend(theirs.clone());
    want.push(by_hand.clone());
    assert_eq!(ids(&app, &sync, by_me).await, want);
    let by_id = json!({ "table_id": t, "where": { "@createdBy": { "in": [inv.member_id, inv.admin_id] } } });
    assert_eq!(ids(&app, &sync, by_id).await, want);
    let not_this_token = json!({ "table_id": t, "where": { "and": [
        { "@createdBy": { "isNot": "this token" } },
        { "@createdBy": { "empty": false } },
    ] } });
    // isNot on the token keeps the owner's other rows.
    assert_eq!(
        ids(&app, &sync, not_this_token).await,
        [theirs[0].clone(), by_hand.clone()]
    );
    let from_psql = json!({ "table_id": t, "where": { "@createdBy": { "empty": true } } });
    assert_eq!(
        ids(&app, &sync, from_psql).await,
        ["rec_1", "rec_2", "rec_3", "rec_4", "rec_5"]
    );

    // A whole UTC day counts as one: the old row is from two days ago.
    let today_on = json!({ "table_id": t, "where": { "and": [
        { "@createdBy": "this token" },
        { "@createdAt": { "onOrAfter": since[..10] } },
    ] } });
    let got = ids(&app, &sync, today_on).await;
    assert!(
        !got.contains(&old[0]) && new.iter().all(|r| got.contains(r)),
        "{got:?}"
    );
}

#[sqlx::test]
async fn rows_sort_by_when_they_were_made(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, secret) = setup(&app).await;
    let t = &inv.table;
    let made = add(&app, &secret, t, &["A", "B", "C"]).await;
    age(&app, t, &made[0], "1 hour").await;
    age(&app, t, &made[2], "2 hours").await;
    let sorted = |dir: &str| json!({ "table_id": t, "where": { "@createdBy": "this token" }, "sort": [{ "field": "@createdAt", "dir": dir }] });
    assert_eq!(
        ids(&app, &secret, sorted("asc")).await,
        [made[2].clone(), made[0].clone(), made[1].clone()]
    );
    assert_eq!(
        ids(&app, &secret, sorted("desc")).await,
        [made[1].clone(), made[0].clone(), made[2].clone()]
    );
    let err = tool(
        &app,
        &secret,
        "query_rows",
        json!({ "table_id": t, "sort": [{ "field": "@createdBy", "dir": "asc" }] }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("can't be sorted"), "{err}");
}

#[sqlx::test]
async fn fields_of_the_same_name_stay_apart_from_the_built_ins(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, secret) = setup(&app).await;
    let t = &inv.table;
    app.add_field(
        &inv.admin,
        t,
        json!({ "name": "Created at", "type": "date" }),
    )
    .await;
    app.add_field(
        &inv.admin,
        t,
        json!({ "name": "createdAt", "type": "text" }),
    )
    .await;
    let shadowed = app
        .add_field(
            &inv.admin,
            t,
            json!({ "name": "@createdBy", "type": "text" }),
        )
        .await;
    let shadowed_id = shadowed["id"].as_str().unwrap();
    let made = add(&app, &secret, t, &["New"]).await;
    let res = tool(
        &app,
        &secret,
        "update_rows",
        json!({ "table_id": t, "rows": [{ "id": made[0], "fields": {
            "Created at": "2020-01-02", "createdAt": "typed by hand",
        } }] }),
    )
    .await;
    assert!(res.is_ok(), "{res:?}");
    let q = app.qualified(t).await;
    let col = app.field_db_name(shadowed_id).await;
    app.sql(&format!(
        "UPDATE {q} SET {col} = 'a person' WHERE _id = '{}'",
        made[0]
    ))
    .await;

    let res = tool(
        &app,
        &secret,
        "query_rows",
        json!({
            "table_id": t,
            "fields": ["Created at", "createdAt", "@createdAt", "@createdBy", shadowed_id],
            "where": { "and": [
                { "Created at": { "onOrBefore": "2020-01-02" } },
                { "createdAt": { "in": ["TYPED BY HAND"] } },
                { "@createdAt": { "after": "2020-01-02" } },
                { "@createdBy": "this token" },
                { shadowed_id: "a person" },
            ] },
        }),
    )
    .await
    .unwrap();
    let row = &res["rows"][0];
    assert_eq!(res["rows"].as_array().unwrap().len(), 1, "{res}");
    assert_eq!(row["id"], json!(made[0]));
    assert_eq!(row["fields"]["Created at"], "2020-01-02");
    assert_eq!(row["fields"]["createdAt"], "typed by hand");
    assert!(row["fields"]["@createdAt"].as_str().unwrap().ends_with('Z'));
    // The built-in keeps its name; the field called "@createdBy" comes back
    // under its ID.
    assert_eq!(row["fields"]["@createdBy"], json!(inv.admin_id));
    assert_eq!(row["fields"][shadowed_id], "a person");

    // An unknown @ name is an error, not a field lookup gone quiet.
    let err = tool(
        &app,
        &secret,
        "query_rows",
        json!({ "table_id": t, "where": { "@createdOn": { "after": "2020-01-02" } } }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("No built-in field '@createdOn'"), "{err}");
}

#[sqlx::test]
async fn restricted_tokens_learn_nothing_new_from_the_built_ins(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, sync) = setup(&app).await;
    let t = &inv.table;
    let made = add(&app, &sync, t, &["Sync row"]).await;
    let tokens = app.get("/api/tokens", Some(&inv.admin)).await;
    let sync_id = tokens.body[0]["id"].as_str().unwrap().to_owned();
    // The member's token reads Invoices only.
    let res = app
        .call(
            Method::POST,
            "/api/tokens",
            Some(json!({ "name": "Reader", "restricted": true, "grants": [{ "tableId": t, "level": "read" }] })),
            Some(&inv.member),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let reader = res.body["secret"].as_str().unwrap().to_owned();

    // Another token's rows can't be picked out by its ID...
    for who in [
        json!(sync_id),
        json!({ "in": [sync_id] }),
        json!({ "isNot": sync_id }),
    ] {
        let err = tool(
            &app,
            &reader,
            "query_rows",
            json!({ "table_id": t, "where": { "@createdBy": who } }),
        )
        .await
        .unwrap_err();
        assert!(err.contains("other access tokens can't be named"), "{err}");
    }
    // ...and "this token" means the reader, which made nothing.
    assert_eq!(
        ids(
            &app,
            &reader,
            json!({ "table_id": t, "where": { "@createdBy": "this token" } })
        )
        .await,
        Vec::<String>::new()
    );
    // What comes back is the owner, as get_row already shows; never a token.
    let res = tool(
        &app,
        &reader,
        "query_rows",
        json!({ "table_id": t, "fields": ["@createdBy"], "where": { "id": made[0] } }),
    )
    .await
    .unwrap();
    assert_eq!(res["rows"][0]["fields"]["@createdBy"], json!(inv.admin_id));
    // Tables outside its grants stay out of reach, built-ins or not.
    let err = tool(
        &app,
        &reader,
        "query_rows",
        json!({ "table_id": inv.clients, "fields": ["@createdBy"] }),
    )
    .await
    .unwrap_err();
    assert!(err.starts_with("No table"), "{err}");
}
