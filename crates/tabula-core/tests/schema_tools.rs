//! Building the schema with an access token: the MCP schema tools
//! (create_project, create_table, create_fields, rename_field) and the REST
//! routes that take a write token as well as a session.

mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use common::{TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn token(app: &TestApp, cookie: &str, body: Value) -> String {
    let res = app
        .call(Method::POST, "/api/tokens", Some(body), Some(cookie))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body["secret"].as_str().unwrap().to_owned()
}

async fn workspace_token(app: &TestApp, cookie: &str, scope: &str) -> String {
    token(app, cookie, json!({ "name": "Expense", "scope": scope })).await
}

async fn scoped_token(app: &TestApp, cookie: &str, grants: Value) -> String {
    token(
        app,
        cookie,
        json!({ "name": "Scoped", "restricted": true, "grants": grants }),
    )
    .await
}

async fn rpc(app: &TestApp, token: &str, method: &str, params: Value) -> TestResponse {
    let req = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    app.send(req.body(Body::from(body.to_string())).unwrap())
        .await
}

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

async fn tool_names(app: &TestApp, token: &str) -> Vec<String> {
    let res = rpc(app, token, "tools/list", json!({})).await;
    res.body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect()
}

/// A REST call with a bearer token and no cookie.
async fn bearer(
    app: &TestApp,
    method: Method,
    path: &str,
    body: Value,
    token: &str,
) -> TestResponse {
    let auth = format!("Bearer {token}");
    app.call_with(method, path, Some(body), None, &[("authorization", &auth)])
        .await
}

fn s(v: &Value) -> String {
    v.as_str().unwrap().to_owned()
}

fn by_name<'a>(fields: &'a Value, name: &str) -> &'a Value {
    fields
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == name)
        .unwrap_or_else(|| panic!("no field {name} in {fields}"))
}

/// Admin session, a project with one table, and a second project.
struct World {
    admin: String,
    finance: String,
    accounts: String,
    other: String,
    other_table: String,
}

async fn world(app: &TestApp) -> World {
    let admin = app.setup_admin().await;
    let finance = s(&app.create_project(&admin, "Finance").await["id"]);
    let accounts = s(&app.create_table(&admin, &finance, "Accounts").await["table"]["id"]);
    let other = s(&app.create_project(&admin, "Private").await["id"]);
    let other_table = s(&app.create_table(&admin, &other, "Diary").await["table"]["id"]);
    World {
        admin,
        finance,
        accounts,
        other,
        other_table,
    }
}

#[sqlx::test]
async fn a_write_token_builds_a_table_and_fills_it_over_mcp(pool: PgPool) {
    let app = TestApp::new(pool);
    let w = world(&app).await;
    let t = workspace_token(&app, &w.admin, "write").await;
    let names = tool_names(&app, &t).await;
    for n in [
        "create_project",
        "create_table",
        "create_fields",
        "rename_field",
    ] {
        assert!(names.contains(&n.to_owned()), "{n} missing from {names:?}");
    }

    let project = tool(
        &app,
        &t,
        "create_project",
        json!({ "name": "Money", "color": "green" }),
    )
    .await
    .unwrap();
    assert_eq!(project["name"], "Money");
    assert_eq!(project["color"], "green");
    let project_id = s(&project["id"]);

    let table = tool(
        &app,
        &t,
        "create_table",
        json!({
            "project_id": project_id,
            "name": "Expenses",
            "fields": [
                { "name": "Amount", "type": "currency", "currency": "usd" },
                { "name": "Spent on", "type": "date" },
                { "name": "Category", "type": "single_select", "choices": ["Food", { "name": "Rent", "color": "red" }] },
            ],
        }),
    )
    .await
    .unwrap();
    let table_id = s(&table["table"]["id"]);
    assert_eq!(table["table"]["projectId"], project_id.as_str());
    let fields = &table["fields"];
    assert_eq!(fields.as_array().unwrap().len(), 4, "{fields}");
    assert_eq!(by_name(fields, "Name")["primary"], true);
    assert_eq!(by_name(fields, "Amount")["type"], "currency");
    assert_eq!(by_name(fields, "Amount")["currency"], "USD");
    assert_eq!(by_name(fields, "Amount")["decimals"], 2);
    assert_eq!(by_name(fields, "Spent on")["type"], "date");
    assert_eq!(
        by_name(fields, "Category")["choices"],
        json!(["Food", "Rent"])
    );
    // Unlike the app, an agent's table starts with no blank rows.
    let rows = tool(&app, &t, "query_rows", json!({ "table_id": table_id }))
        .await
        .unwrap();
    assert_eq!(rows["total"], 0);

    let added = tool(
        &app,
        &t,
        "create_fields",
        json!({
            "table_id": table_id,
            "fields": [
                { "name": "Note", "type": "text" },
                { "name": "Count", "type": "number", "decimals": 1 },
                { "name": "Reimbursed", "type": "checkbox" },
                { "name": "Details", "type": "Long text" },
                { "name": "Receipt", "type": "url" },
                { "name": "Vendor email", "type": "email" },
                { "name": "Vendor phone", "type": "phone" },
                { "name": "Who", "type": "user" },
                { "name": "Account", "type": "link", "link_table_id": table_id, "single": true },
            ],
        }),
    )
    .await
    .unwrap();
    let added = &added["fields"];
    assert_eq!(added.as_array().unwrap().len(), 9);
    assert_eq!(by_name(added, "Count")["decimals"], 1);
    assert_eq!(by_name(added, "Details")["type"], "longText");
    assert_eq!(by_name(added, "Account")["single"], true);

    let renamed = tool(
        &app,
        &t,
        "rename_field",
        json!({ "table_id": table_id, "field": "name", "name": "Description" }),
    )
    .await
    .unwrap();
    assert_eq!(renamed["name"], "Description");
    assert_eq!(renamed["primary"], true);

    let created = tool(
        &app,
        &t,
        "create_rows",
        json!({ "table_id": table_id, "rows": [{
            "Description": "Groceries", "Amount": 42.5, "Spent on": "2026-10-20",
            "Category": "Food", "Reimbursed": true, "Count": 3.5,
        }] }),
    )
    .await
    .unwrap();
    let row = &created["rows"][0]["fields"];
    assert_eq!(row["Description"], "Groceries");
    assert_eq!(row["Category"], "Food");
    assert_eq!(row["Reimbursed"], true);

    // Fields go in all or nothing, with the failing one named.
    let err = tool(
        &app,
        &t,
        "create_fields",
        json!({ "table_id": table_id, "fields": [
            { "name": "Fine", "type": "text" },
            { "name": "Bad money", "type": "currency", "currency": "dollars" },
        ] }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("fields[1].options.currency"), "{err}");
    let err = tool(
        &app,
        &t,
        "create_fields",
        json!({ "table_id": table_id, "fields": [{ "name": "X", "type": "money" }] }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("No field type 'money'"), "{err}");
    let schema = tool(
        &app,
        &t,
        "get_table_schema",
        json!({ "table_id": table_id }),
    )
    .await
    .unwrap();
    assert!(
        schema["fields"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["name"] != "Fine")
    );

    // The app sees what the agent built.
    let ws = app.get("/api/workspace", Some(&w.admin)).await;
    assert!(ws.text.contains("Expenses"));
}

#[sqlx::test]
async fn a_read_token_cant_change_the_schema(pool: PgPool) {
    let app = TestApp::new(pool);
    let w = world(&app).await;
    let t = workspace_token(&app, &w.admin, "read").await;
    let names = tool_names(&app, &t).await;
    for n in [
        "create_project",
        "create_table",
        "create_fields",
        "rename_field",
    ] {
        assert!(
            !names.contains(&n.to_owned()),
            "{n} listed for a read token"
        );
    }
    let read_only = "This access token is read-only.";
    for (name, args) in [
        ("create_project", json!({ "name": "Nope" })),
        (
            "create_table",
            json!({ "project_id": w.finance, "name": "Nope" }),
        ),
        (
            "create_fields",
            json!({ "table_id": w.accounts, "fields": [{ "name": "Nope", "type": "text" }] }),
        ),
        (
            "rename_field",
            json!({ "table_id": w.accounts, "field": "Name", "name": "Nope" }),
        ),
    ] {
        assert_eq!(
            tool(&app, &t, name, args).await.unwrap_err(),
            read_only,
            "{name}"
        );
    }
    let projects = app
        .strings("SELECT name FROM tabula.projects ORDER BY name")
        .await;
    assert_eq!(projects, [Some("Finance".into()), Some("Private".into())]);
}

#[sqlx::test]
async fn a_scoped_token_builds_only_where_it_may_write(pool: PgPool) {
    let app = TestApp::new(pool);
    let w = world(&app).await;
    let reports = s(&app.create_table(&w.admin, &w.finance, "Reports").await["table"]["id"]);
    // Finance is writable except Reports, which is read-only; Private is hidden.
    let t = scoped_token(
        &app,
        &w.admin,
        json!([
            { "projectId": w.finance, "level": "write" },
            { "tableId": reports, "level": "read" },
        ]),
    )
    .await;

    // In scope.
    let table = tool(
        &app,
        &t,
        "create_table",
        json!({ "project_id": w.finance, "name": "Budgets", "fields": [{ "name": "Limit", "type": "number" }] }),
    )
    .await
    .unwrap();
    let budgets = s(&table["table"]["id"]);
    tool(
        &app,
        &t,
        "create_fields",
        json!({ "table_id": w.accounts, "fields": [{ "name": "Bank", "type": "text" }] }),
    )
    .await
    .unwrap();
    tool(
        &app,
        &t,
        "rename_field",
        json!({ "table_id": budgets, "field": "Limit", "name": "Monthly limit" }),
    )
    .await
    .unwrap();

    // Out of scope: hidden looks missing, read-only says so.
    let err = tool(
        &app,
        &t,
        "create_table",
        json!({ "project_id": w.other, "name": "Sneaky" }),
    )
    .await
    .unwrap_err();
    assert!(
        err.starts_with(&format!("No project '{}' is available", w.other)),
        "{err}"
    );
    let err = tool(
        &app,
        &t,
        "create_fields",
        json!({ "table_id": w.other_table, "fields": [{ "name": "X", "type": "text" }] }),
    )
    .await
    .unwrap_err();
    assert!(
        err.starts_with(&format!("No table '{}' is available", w.other_table)),
        "{err}"
    );
    let err = tool(
        &app,
        &t,
        "create_fields",
        json!({ "table_id": reports, "fields": [{ "name": "X", "type": "text" }] }),
    )
    .await
    .unwrap_err();
    assert_eq!(err, "This access token can only read this table.");
    let err = tool(
        &app,
        &t,
        "rename_field",
        json!({ "table_id": reports, "field": "Name", "name": "X" }),
    )
    .await
    .unwrap_err();
    assert_eq!(err, "This access token can only read this table.");
    // A link may not point into a hidden table.
    let err = tool(
        &app,
        &t,
        "create_fields",
        json!({ "table_id": w.accounts, "fields": [{ "name": "Peek", "type": "link", "link_table_id": w.other_table }] }),
    )
    .await
    .unwrap_err();
    assert!(
        err.contains("No table") && err.contains("to link to"),
        "{err}"
    );
    let diary_fields = app
        .strings(&format!(
            "SELECT name FROM tabula.fields WHERE table_id = '{}'",
            w.other_table
        ))
        .await;
    assert_eq!(diary_fields, [Some("Name".into())]);

    // A new project is granted to the token that made it, at write, and to nobody else.
    let project = tool(&app, &t, "create_project", json!({ "name": "Taxes" }))
        .await
        .unwrap();
    let taxes = s(&project["id"]);
    assert!(project["note"].as_str().unwrap().contains("write"));
    let grant = app
        .strings(&format!(
            "SELECT level FROM tabula.api_token_grants WHERE project_id = '{taxes}'"
        ))
        .await;
    assert_eq!(grant, [Some("write".into())]);
    tool(
        &app,
        &t,
        "create_table",
        json!({ "project_id": taxes, "name": "Filings" }),
    )
    .await
    .unwrap();
    let listed = tool(&app, &t, "list_tables", json!({})).await.unwrap();
    assert!(listed.to_string().contains("Filings"));
    assert!(!listed.to_string().contains("Diary"));
}

#[sqlx::test]
async fn a_scoped_token_with_only_read_grants_cant_create_projects(pool: PgPool) {
    let app = TestApp::new(pool);
    let w = world(&app).await;
    let t = scoped_token(
        &app,
        &w.admin,
        json!([{ "projectId": w.finance, "level": "read" }]),
    )
    .await;
    let err = tool(&app, &t, "create_project", json!({ "name": "Nope" }))
        .await
        .unwrap_err();
    assert!(err.contains("can't create projects"), "{err}");
    let err = tool(
        &app,
        &t,
        "create_table",
        json!({ "project_id": w.finance, "name": "Nope" }),
    )
    .await
    .unwrap_err();
    assert_eq!(err, "This access token can only read this project.");
    let res = bearer(
        &app,
        Method::POST,
        "/api/projects",
        json!({ "name": "Nope" }),
        &t,
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.text);
}

#[sqlx::test]
async fn schema_routes_take_a_session_or_a_write_token(pool: PgPool) {
    let app = TestApp::new(pool);
    let w = world(&app).await;
    let write = workspace_token(&app, &w.admin, "write").await;
    let read = workspace_token(&app, &w.admin, "read").await;

    // A session still works, as before.
    let p = app.create_project(&w.admin, "By session").await;
    let t = app.create_table(&w.admin, &s(&p["id"]), "Things").await;
    let f = app
        .add_field(
            &w.admin,
            &s(&t["table"]["id"]),
            json!({ "name": "Size", "type": "number" }),
        )
        .await;
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{}", s(&f["id"])),
            Some(json!({ "name": "Weight", "type": "text" })),
            Some(&w.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["type"], "text");

    // A write token, with no cookie.
    let res = bearer(
        &app,
        Method::POST,
        "/api/projects",
        json!({ "name": "By token" }),
        &write,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let project = s(&res.body["id"]);
    let res = bearer(
        &app,
        Method::POST,
        &format!("/api/projects/{project}/tables"),
        json!({ "name": "Ledger", "starterRows": false }),
        &write,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let table = s(&res.body["table"]["id"]);
    let q = app.qualified(&table).await;
    assert_eq!(
        app.strings(&format!("SELECT count(*)::text FROM {q}"))
            .await,
        [Some("0".into())]
    );
    let res = bearer(
        &app,
        Method::POST,
        &format!("/api/tables/{table}/fields"),
        json!({ "name": "Total", "type": "currency", "options": { "currency": "EUR" } }),
        &write,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["options"]["currency"], "EUR");
    let field = s(&res.body["id"]);
    let res = bearer(
        &app,
        Method::PATCH,
        &format!("/api/fields/{field}"),
        json!({ "name": "Grand total" }),
        &write,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["name"], "Grand total");
    // Tokens only rename: a type change could clear data.
    let res = bearer(
        &app,
        Method::PATCH,
        &format!("/api/fields/{field}"),
        json!({ "type": "text" }),
        &write,
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.text);

    // A read token is refused on every one.
    for (method, path, body) in [
        (
            Method::POST,
            "/api/projects".to_owned(),
            json!({ "name": "R" }),
        ),
        (
            Method::POST,
            format!("/api/projects/{project}/tables"),
            json!({ "name": "R" }),
        ),
        (
            Method::POST,
            format!("/api/tables/{table}/fields"),
            json!({ "name": "R", "type": "text" }),
        ),
        (
            Method::PATCH,
            format!("/api/fields/{field}"),
            json!({ "name": "R" }),
        ),
    ] {
        let res = bearer(&app, method, &path, body, &read).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{path}: {}", res.text);
    }

    // A bad token is 401, even with a valid cookie beside it.
    let res = bearer(
        &app,
        Method::POST,
        "/api/projects",
        json!({ "name": "B" }),
        "tab_nope",
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.text);
    let res = app
        .call_with(
            Method::POST,
            "/api/projects",
            Some(json!({ "name": "B" })),
            Some(&w.admin),
            &[("authorization", "Bearer tab_nope")],
        )
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.text);

    // Only these routes take a token: the rest still need a session.
    for (method, path, body) in [
        (Method::GET, "/api/workspace".to_owned(), None),
        (
            Method::PATCH,
            format!("/api/projects/{project}"),
            Some(json!({ "name": "X" })),
        ),
        (Method::DELETE, format!("/api/tables/{table}"), None),
        (Method::DELETE, format!("/api/fields/{field}"), None),
    ] {
        let auth = format!("Bearer {write}");
        let res = app
            .call_with(method, &path, body, None, &[("authorization", &auth)])
            .await;
        assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{path}: {}", res.text);
    }
}

#[sqlx::test]
async fn schema_routes_apply_a_scoped_tokens_grants(pool: PgPool) {
    let app = TestApp::new(pool);
    let w = world(&app).await;
    let t = scoped_token(
        &app,
        &w.admin,
        json!([{ "projectId": w.finance, "level": "write" }, { "projectId": w.other, "level": "read" }]),
    )
    .await;
    let res = bearer(
        &app,
        Method::POST,
        &format!("/api/projects/{}/tables", w.finance),
        json!({ "name": "Cards" }),
        &t,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let res = bearer(
        &app,
        Method::POST,
        &format!("/api/projects/{}/tables", w.other),
        json!({ "name": "Cards" }),
        &t,
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.text);
    let res = bearer(
        &app,
        Method::POST,
        &format!("/api/tables/{}/fields", w.other_table),
        json!({ "name": "X", "type": "text" }),
        &t,
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.text);

    // A project the token can't see at all answers as missing.
    let hidden = s(&app.create_project(&w.admin, "Hidden").await["id"]);
    let hidden_table = s(&app.create_table(&w.admin, &hidden, "Secrets").await["table"]["id"]);
    let res = bearer(
        &app,
        Method::POST,
        &format!("/api/projects/{hidden}/tables"),
        json!({ "name": "X" }),
        &t,
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.text);
    let res = bearer(
        &app,
        Method::POST,
        &format!("/api/tables/{hidden_table}/fields"),
        json!({ "name": "X", "type": "text" }),
        &t,
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.text);
    let name_field = app
        .strings(&format!(
            "SELECT id FROM tabula.fields WHERE table_id = '{hidden_table}'"
        ))
        .await;
    let res = bearer(
        &app,
        Method::PATCH,
        &format!("/api/fields/{}", name_field[0].as_deref().unwrap()),
        json!({ "name": "X" }),
        &t,
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.text);
    assert_eq!(res.code(), "field_not_found");

    // REST project creation grants the new project too.
    let res = bearer(
        &app,
        Method::POST,
        "/api/projects",
        json!({ "name": "Mine" }),
        &t,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let mine = s(&res.body["id"]);
    let res = bearer(
        &app,
        Method::POST,
        &format!("/api/projects/{mine}/tables"),
        json!({ "name": "Stuff" }),
        &t,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
}
