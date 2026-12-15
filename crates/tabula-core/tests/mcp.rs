mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use common::{TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;
use tabula_core::{AppState, AuthMode};

async fn make_token(app: &TestApp, cookie: &str, body: Value) -> TestResponse {
    app.call(Method::POST, "/api/tokens", Some(body), Some(cookie))
        .await
}

async fn secret(app: &TestApp, cookie: &str, scope: &str) -> String {
    let res = make_token(app, cookie, json!({ "name": "Claude", "scope": scope })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body["secret"].as_str().unwrap().to_owned()
}

async fn rpc(app: &TestApp, token: Option<&str>, method: &str, params: Value) -> TestResponse {
    let mut req = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream");
    if let Some(token) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    app.send(req.body(Body::from(body.to_string())).unwrap())
        .await
}

/// Calls a tool; returns its parsed result, or Err with the error text.
async fn tool(app: &TestApp, token: &str, name: &str, args: Value) -> Result<Value, String> {
    let res = rpc(
        app,
        Some(token),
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
    let res = rpc(app, Some(token), "tools/list", json!({})).await;
    res.body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect()
}

#[sqlx::test]
async fn tokens_belong_to_their_owner_and_stop_working_when_revoked(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let (member_id, member) = app.invite_member(&admin, "grace@example.com").await;

    let res = make_token(&app, &member, json!({ "name": "Cursor" })).await;
    assert_eq!(res.body["token"]["scope"], "write", "write by default");
    let token = res.body["secret"].as_str().unwrap().to_owned();
    let id = res.body["token"]["id"].as_str().unwrap().to_owned();
    assert!(token.starts_with("tab_"));
    let stored = app
        .strings("SELECT encode(token_hash, 'hex') FROM tabula.api_tokens")
        .await;
    assert_eq!(
        stored[0].as_ref().unwrap().len(),
        64,
        "only the SHA-256 is stored"
    );

    // The listing never shows the secret, and admins can't see or revoke others' tokens.
    let list = app.get("/api/tokens", Some(&member)).await;
    assert_eq!(list.body.as_array().unwrap().len(), 1);
    assert!(!list.text.contains(&token));
    assert_eq!(app.get("/api/tokens", Some(&admin)).await.body, json!([]));
    let res = app
        .call(
            Method::DELETE,
            &format!("/api/tokens/{id}"),
            None,
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);

    let res = rpc(
        &app,
        Some(&token),
        "initialize",
        json!({ "protocolVersion": "2025-06-18" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["result"]["protocolVersion"], "2025-06-18");

    // Without a token, or with a wrong one, the server asks for one.
    for bad in [None, Some("tab_nope")] {
        let res = rpc(&app, bad, "tools/list", json!({})).await;
        assert_eq!(res.status, StatusCode::UNAUTHORIZED);
        assert_eq!(res.headers[header::WWW_AUTHENTICATE], "Bearer");
    }

    // Deactivating the owner stops the token; reactivating restores it.
    let user = format!("/api/users/{member_id}");
    let deactivate = |active: bool| {
        app.call(
            Method::PATCH,
            &user,
            Some(json!({ "active": active })),
            Some(&admin),
        )
    };
    deactivate(false).await;
    assert_eq!(
        rpc(&app, Some(&token), "ping", json!({})).await.status,
        StatusCode::UNAUTHORIZED
    );
    deactivate(true).await;
    let member = app
        .login("grace@example.com", common::MEMBER_PASSWORD)
        .await
        .session_cookie()
        .unwrap();
    assert_eq!(
        rpc(&app, Some(&token), "ping", json!({})).await.status,
        StatusCode::OK
    );

    let res = app
        .call(
            Method::DELETE,
            &format!("/api/tokens/{id}"),
            None,
            Some(&member),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    assert_eq!(
        rpc(&app, Some(&token), "ping", json!({})).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test]
async fn scopes_and_the_delete_switch_limit_the_tools(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let inv = app.invoices().await;
    let read = secret(&app, &inv.member, "read").await;
    let write = secret(&app, &inv.member, "write").await;

    let read_tools = tool_names(&app, &read).await;
    assert!(read_tools.contains(&"query_rows".to_owned()));
    assert!(
        !read_tools
            .iter()
            .any(|t| t.ends_with("_rows") && t != "query_rows" && t != "search_rows")
    );
    let err = tool(
        &app,
        &read,
        "update_rows",
        json!({ "table_id": inv.table, "rows": [] }),
    )
    .await;
    assert_eq!(err.unwrap_err(), "This access token is read-only.");

    let write_tools = tool_names(&app, &write).await;
    assert!(write_tools.contains(&"create_rows".to_owned()));
    assert!(!write_tools.contains(&"delete_rows".to_owned()));
    let err = tool(
        &app,
        &write,
        "delete_rows",
        json!({ "table_id": inv.table, "row_ids": ["rec_1"] }),
    )
    .await;
    assert!(err.unwrap_err().contains("MCP_ALLOW_DELETE"));

    // With MCP_ALLOW_DELETE, write tokens can delete; read tokens still can't.
    let auth = AuthMode::Accounts {
        secure_cookies: false,
    };
    let app = TestApp::with_state(
        pool.clone(),
        AppState::new(pool, auth, false).with_mcp_delete(true),
    );
    assert!(
        tool_names(&app, &write)
            .await
            .contains(&"delete_rows".to_owned())
    );
    assert!(
        !tool_names(&app, &read)
            .await
            .contains(&"delete_rows".to_owned())
    );
    let res = tool(
        &app,
        &write,
        "delete_rows",
        json!({ "table_id": inv.table, "row_ids": ["rec_1"] }),
    )
    .await;
    assert_eq!(res.unwrap(), json!({ "deleted": 1 }));
    assert_eq!(
        app.ids(&inv.admin, &inv.table, json!({})).await,
        ["rec_2", "rec_3", "rec_4", "rec_5"]
    );
}

#[sqlx::test]
async fn tools_take_and_return_fields_by_name(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let token = secret(&app, &inv.member, "write").await;

    let res = tool(
        &app,
        &token,
        "query_rows",
        json!({
            "table_id": inv.table,
            "where": { "and": [{ "status": { "in": ["Paid", "Overdue"] } }, { "id": { "in": ["rec_1", "rec_4"] } }] },
            "sort": [{ "field": "Amount", "dir": "asc" }],
            "fields": ["Name", inv.f("amount")],
        }),
    )
    .await
    .unwrap();
    assert_eq!(res["total"], 2);
    assert_eq!(
        res["rows"],
        json!([
            { "id": "rec_4", "fields": { "Name": "50% off_", "Amount": 38000.0 } },
            { "id": "rec_1", "fields": { "Name": "INV-1", "Amount": 42000.0 } },
        ])
    );

    // Bad input comes back as a tool error the agent can read and fix.
    let err = tool(
        &app,
        &token,
        "query_rows",
        json!({ "table_id": inv.table, "where": { "Amount": { "contains": "4" } } }),
    )
    .await;
    assert!(err.unwrap_err().contains("can't use 'contains'"));

    let created = tool(
        &app,
        &token,
        "create_rows",
        json!({ "table_id": inv.table, "rows": [{ "Name": "INV-6", "Status": "Sent", "amount": 12 }] }),
    )
    .await
    .unwrap();
    let row = &created["rows"][0];
    assert_eq!(row["fields"]["Status"], "Sent");
    let id = row["id"].as_str().unwrap();
    let creator = app
        .strings(&format!(
            "SELECT _created_by FROM {} WHERE _id = '{id}'",
            app.qualified(&inv.table).await
        ))
        .await;
    assert_eq!(creator[0].as_deref(), Some(inv.member_id.as_str()));

    let updated = tool(
        &app,
        &token,
        "update_rows",
        json!({ "table_id": inv.table, "rows": [{ "id": id, "fields": { "Done": true } }] }),
    )
    .await
    .unwrap();
    assert_eq!(updated["rows"][0]["fields"]["Done"], true);
    assert_eq!(updated["rows"][0]["fields"]["Name"], "INV-6");

    let got = tool(
        &app,
        &token,
        "get_row",
        json!({ "table_id": inv.table, "row_id": id }),
    )
    .await
    .unwrap();
    assert_eq!(got["createdBy"], inv.member_id.as_str());
    assert!(got["updatedAt"].is_string());
}

#[sqlx::test]
async fn read_tokens_get_the_app_read_tools_only(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let read = secret(&app, &inv.member, "read").await;

    let names = tool_names(&app, &read).await;
    for t in [
        "list_apps",
        "get_app",
        "new_app_prompt",
        "check_app",
        "list_versions",
    ] {
        assert!(names.contains(&t.to_owned()), "{t}");
    }
    for t in ["create_app", "update_app", "restore_version"] {
        assert!(!names.contains(&t.to_owned()), "{t}");
    }
    let err = tool(&app, &read, "create_app", json!({})).await;
    assert_eq!(err.unwrap_err(), "This access token is read-only.");
}

#[sqlx::test]
async fn agents_write_apps_and_their_versions_say_so(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let token = secret(&app, &inv.member, "write").await;
    let tables = tool(&app, &token, "list_tables", json!({})).await.unwrap();
    let project = tables["projects"][0]["id"].as_str().unwrap().to_owned();
    // Tables and fields by name; the primary field is added.
    let access = json!({ "invoices": { "level": "write", "fields": ["Status", "Amount"] }, "Clients": { "level": "read" } });
    let good = |n: u32| {
        format!(
            "// v{n}\nexport default function mount(root, tabula) {{\n  tabula.table('{}').list({{ fields: ['{}'] }});\n}}\n",
            inv.table,
            inv.f("amount")
        )
    };

    let prompt = tool(
        &app,
        &token,
        "new_app_prompt",
        json!({ "project_id": project, "access": access, "task": "Cash flow" }),
    )
    .await
    .unwrap();
    assert!(
        prompt["dts"]
            .as_str()
            .unwrap()
            .contains("declare module 'tablue'")
    );
    assert!(prompt["prompt"].as_str().unwrap().contains("Cash flow"));

    let bad = format!(
        "export default function mount(root, tabula) {{ fetch('/x'); tabula.table('{}'); }}",
        inv.table
    );
    let report = tool(
        &app,
        &token,
        "check_app",
        json!({ "source": bad, "project_id": project, "access": access }),
    )
    .await
    .unwrap();
    assert_eq!(report["ok"], false);

    let created = tool(
        &app,
        &token,
        "create_app",
        json!({ "project_id": project, "name": "Cash flow", "access": access, "source": good(1) }),
    )
    .await
    .unwrap();
    assert_eq!(created["version"], 1);
    let id = created["app"]["id"].as_str().unwrap().to_owned();
    let grant = |table: &str| {
        created["app"]["access"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["tableId"] == table)
            .unwrap()
            .clone()
    };
    assert_eq!(
        grant(&inv.table),
        json!({ "table": "Invoices", "tableId": inv.table, "level": "write", "fields": ["Name", "Amount", "Status"] })
    );
    assert_eq!(
        grant(&inv.clients)["fields"],
        json!(["Name"]),
        "every field when omitted"
    );

    // A failed check saves nothing and shows the whole report.
    let err = tool(
        &app,
        &token,
        "update_app",
        json!({ "app_id": id, "source": bad, "base_version": 1 }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("\"errors\""), "{err}");
    let err = tool(
        &app,
        &token,
        "update_app",
        json!({ "app_id": id, "source": good(2), "base_version": 0 }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("Someone saved a newer version"), "{err}");
    let saved = tool(
        &app,
        &token,
        "update_app",
        json!({ "app_id": id, "source": good(2), "base_version": 1 }),
    )
    .await
    .unwrap();
    assert_eq!(saved["version"], 2);

    let restored = tool(
        &app,
        &token,
        "restore_version",
        json!({ "app_id": id, "version": 1, "base_version": 2 }),
    )
    .await
    .unwrap();
    assert_eq!(restored["version"], 3);

    let versions = tool(&app, &token, "list_versions", json!({ "app_id": id }))
        .await
        .unwrap();
    let versions = versions["versions"].as_array().unwrap();
    assert_eq!(versions.len(), 3);
    for v in versions {
        assert_eq!(v["via"], "mcp");
        assert_eq!(v["tokenName"], "Claude");
        assert_eq!(v["createdBy"], inv.member_id.as_str());
    }
    assert_eq!(versions[0]["restoredFrom"], 1);

    let got = tool(
        &app,
        &token,
        "get_app",
        json!({ "app_id": id, "task": "Add a chart" }),
    )
    .await
    .unwrap();
    assert_eq!(got["version"], 3);
    assert!(got["source"].as_str().unwrap().starts_with("// v1"));
    let prompt = got["prompt"].as_str().unwrap();
    assert!(
        prompt.contains("Current code (v3)") && prompt.contains("Add a chart"),
        "{prompt}"
    );

    let listed = tool(&app, &token, "list_apps", json!({ "project_id": project }))
        .await
        .unwrap();
    assert_eq!(listed["apps"][0]["id"], id.as_str());
}
