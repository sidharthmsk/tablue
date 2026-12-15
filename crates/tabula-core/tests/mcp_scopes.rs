//! Scoped MCP access (#58): tokens restricted to grants on projects and tables.

mod common;

use std::time::Duration;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use common::{Invoices, TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;
use tabula_core::{AppState, AuthMode};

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

/// A restricted token with these grants; returns (id, secret).
async fn scoped(app: &TestApp, cookie: &str, grants: Value) -> (String, String) {
    let res = app
        .call(
            Method::POST,
            "/api/tokens",
            Some(json!({ "name": "Scoped agent", "restricted": true, "grants": grants })),
            Some(cookie),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    (
        res.body["token"]["id"].as_str().unwrap().to_owned(),
        res.body["secret"].as_str().unwrap().to_owned(),
    )
}

async fn set_grants(app: &TestApp, cookie: &str, id: &str, grants: Value) -> TestResponse {
    app.call(
        Method::PATCH,
        &format!("/api/tokens/{id}"),
        Some(json!({ "grants": grants })),
        Some(cookie),
    )
    .await
}

fn id(v: &Value) -> String {
    v.as_str().unwrap().to_owned()
}

/// The invoices fixture plus a Payroll table beside it and a Hiring project with Roles.
struct World {
    inv: Invoices,
    studio: String,
    payroll: String,
    hiring: String,
    roles: String,
}

async fn world(app: &TestApp) -> World {
    let inv = app.invoices().await;
    let studio = id(&app
        .get(&format!("/api/tables/{}", inv.table), Some(&inv.admin))
        .await
        .body["table"]["projectId"]);
    let payroll = id(&app.create_table(&inv.admin, &studio, "Payroll").await["table"]["id"]);
    let hiring = id(&app.create_project(&inv.admin, "Hiring").await["id"]);
    let roles = id(&app.create_table(&inv.admin, &hiring, "Roles").await["table"]["id"]);
    World {
        inv,
        studio,
        payroll,
        hiring,
        roles,
    }
}

fn not_available(table: &str) -> String {
    format!(
        "No table '{table}' is available to this access token. Call list_tables for the tables it can use."
    )
}

#[sqlx::test]
async fn grants_decide_what_a_token_sees_and_writes(pool: PgPool) {
    let app = TestApp::new(pool);
    let w = world(&app).await;
    let inv = &w.inv;
    // Studio ops is writable, but Clients only readable and Payroll denied.
    // Hiring is denied, so Roles stays hidden even with its own grant: deny wins.
    let (_, token) = scoped(
        &app,
        &inv.member,
        json!([
            { "projectId": w.studio, "level": "write" },
            { "tableId": inv.clients, "level": "read" },
            { "tableId": w.payroll, "level": "none" },
            { "projectId": w.hiring, "level": "none" },
            { "tableId": w.roles, "level": "delete" },
        ]),
    )
    .await;

    let listed = tool(&app, &token, "list_tables", json!({})).await.unwrap();
    assert_eq!(
        listed["projects"],
        json!([{ "id": w.studio, "name": "Studio ops", "tables": [
            { "id": inv.clients, "name": "Clients", "access": "read" },
            { "id": inv.table, "name": "Invoices", "access": "write" },
        ] }])
    );

    // A denied table answers exactly like one that doesn't exist.
    for table in [&w.payroll, &w.roles] {
        for (name, args) in [
            ("get_table_schema", json!({ "table_id": table })),
            ("query_rows", json!({ "table_id": table })),
            ("get_row", json!({ "table_id": table, "row_id": "rec_1" })),
            ("create_rows", json!({ "table_id": table, "rows": [{}] })),
        ] {
            assert_eq!(
                tool(&app, &token, name, args).await.unwrap_err(),
                not_available(table),
                "{name} on {table}"
            );
        }
    }
    assert_eq!(
        tool(
            &app,
            &token,
            "query_rows",
            json!({ "table_id": "tbl_nope" })
        )
        .await
        .unwrap_err(),
        not_available("tbl_nope")
    );

    // Read where granted read, write where granted write.
    let clients = tool(
        &app,
        &token,
        "query_rows",
        json!({ "table_id": inv.clients }),
    )
    .await
    .unwrap();
    assert_eq!(clients["total"], 3);
    assert_eq!(
        tool(
            &app,
            &token,
            "create_rows",
            json!({ "table_id": inv.clients, "rows": [{ "Name": "Nope" }] })
        )
        .await
        .unwrap_err(),
        "This access token can only read this table."
    );
    let made = tool(
        &app,
        &token,
        "create_rows",
        json!({ "table_id": inv.table, "rows": [{ "Name": "INV-9" }] }),
    )
    .await
    .unwrap();
    let new_id = id(&made["rows"][0]["id"]);
    tool(
        &app,
        &token,
        "update_rows",
        json!({ "table_id": inv.table, "rows": [{ "id": new_id, "fields": { "Done": true } }] }),
    )
    .await
    .unwrap();
    let schema = tool(
        &app,
        &token,
        "get_table_schema",
        json!({ "table_id": inv.table }),
    )
    .await
    .unwrap();
    assert_eq!(schema["access"], "write");

    // No delete grant anywhere: no delete tool, even with the server switch off.
    assert!(
        !tool_names(&app, &token)
            .await
            .contains(&"delete_rows".to_owned())
    );
}

#[sqlx::test]
async fn a_table_grant_overrides_its_project_both_ways(pool: PgPool) {
    let app = TestApp::new(pool);
    let w = world(&app).await;
    let inv = &w.inv;
    let (_, token) = scoped(
        &app,
        &inv.member,
        json!([
            { "projectId": w.studio, "level": "read" },
            { "tableId": inv.table, "level": "write" },
            { "projectId": w.hiring, "level": "write" },
            { "tableId": w.roles, "level": "read" },
        ]),
    )
    .await;
    // Raised: Invoices is writable in a read-only project.
    tool(
        &app,
        &token,
        "create_rows",
        json!({ "table_id": inv.table, "rows": [{ "Name": "INV-7" }] }),
    )
    .await
    .unwrap();
    // The project's own level for the rest of it.
    assert_eq!(
        tool(
            &app,
            &token,
            "create_rows",
            json!({ "table_id": w.payroll, "rows": [{}] })
        )
        .await
        .unwrap_err(),
        "This access token can only read this table."
    );
    // Lowered: Roles is read-only in a writable project.
    assert_eq!(
        tool(
            &app,
            &token,
            "create_rows",
            json!({ "table_id": w.roles, "rows": [{}] })
        )
        .await
        .unwrap_err(),
        "This access token can only read this table."
    );
    // A table with no grant in a project with no grant is hidden: nothing is granted by default.
    let (_, only_table) = scoped(
        &app,
        &inv.member,
        json!([{ "tableId": inv.table, "level": "read" }]),
    )
    .await;
    let listed = tool(&app, &only_table, "list_tables", json!({}))
        .await
        .unwrap();
    assert_eq!(
        listed["projects"][0]["tables"],
        json!([{ "id": inv.table, "name": "Invoices", "access": "read" }])
    );
    assert_eq!(listed["projects"].as_array().unwrap().len(), 1);
    let names = tool_names(&app, &only_table).await;
    assert!(names.contains(&"query_rows".to_owned()));
    assert!(!names.contains(&"create_rows".to_owned()), "{names:?}");
}

#[sqlx::test]
async fn deleting_needs_the_grant_and_the_server_switch(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let w = world(&app).await;
    let inv = &w.inv;
    let (token_id, token) = scoped(
        &app,
        &inv.member,
        json!([
            { "projectId": w.studio, "level": "write" },
            { "tableId": inv.table, "level": "delete" },
        ]),
    )
    .await;
    let del = |table: &str| json!({ "table_id": table, "row_ids": ["rec_1"] });

    // Switch off: refused, and the tool isn't offered.
    assert!(
        tool(&app, &token, "delete_rows", del(&inv.table))
            .await
            .unwrap_err()
            .contains("MCP_ALLOW_DELETE")
    );
    assert!(
        !tool_names(&app, &token)
            .await
            .contains(&"delete_rows".to_owned())
    );

    let on = TestApp::with_state(
        pool.clone(),
        AppState::new(
            pool,
            AuthMode::Accounts {
                secure_cookies: false,
            },
            false,
        )
        .with_mcp_delete(true),
    );
    assert!(
        tool_names(&on, &token)
            .await
            .contains(&"delete_rows".to_owned())
    );
    // Write isn't enough to delete, and a hidden table stays hidden.
    assert_eq!(
        tool(&on, &token, "delete_rows", del(&inv.clients))
            .await
            .unwrap_err(),
        "This access token can't delete rows in this table."
    );
    assert_eq!(
        tool(&on, &token, "delete_rows", del(&w.roles))
            .await
            .unwrap_err(),
        not_available(&w.roles)
    );
    assert_eq!(
        tool(&on, &token, "delete_rows", del(&inv.table))
            .await
            .unwrap(),
        json!({ "deleted": 1 })
    );

    // Changing the grants applies on the next call.
    let res = set_grants(
        &on,
        &inv.member,
        &token_id,
        json!([{ "tableId": inv.table, "level": "none" }]),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(
        tool(&on, &token, "query_rows", json!({ "table_id": inv.table }))
            .await
            .unwrap_err(),
        not_available(&inv.table)
    );
}

#[sqlx::test]
async fn links_into_hidden_tables_show_no_titles_and_cant_be_set(pool: PgPool) {
    let app = TestApp::new(pool);
    let w = world(&app).await;
    let inv = &w.inv;
    let (_, token) = scoped(
        &app,
        &inv.member,
        json!([{ "tableId": inv.table, "level": "write" }]),
    )
    .await;
    let schema = tool(
        &app,
        &token,
        "get_table_schema",
        json!({ "table_id": inv.table }),
    )
    .await
    .unwrap();
    let client = schema["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "Client")
        .unwrap();
    assert_eq!(client["linkTableId"], Value::Null);
    assert!(!schema.to_string().contains(&inv.clients));

    let rows = tool(
        &app,
        &token,
        "query_rows",
        json!({ "table_id": inv.table, "where": { "id": { "in": ["rec_1"] } } }),
    )
    .await
    .unwrap();
    assert_eq!(rows["rows"][0]["fields"]["Client"], json!(["rec_c1"]));
    assert_eq!(rows["titles"], json!({}), "Kestrel Labs stays in Clients");
    let row = tool(
        &app,
        &token,
        "get_row",
        json!({ "table_id": inv.table, "row_id": "rec_1" }),
    )
    .await
    .unwrap();
    assert!(!row.to_string().contains("Kestrel"));

    let err = tool(
        &app,
        &token,
        "update_rows",
        json!({ "table_id": inv.table, "rows": [{ "id": "rec_2", "fields": { "Client": "rec_c3" } }] }),
    )
    .await
    .unwrap_err();
    assert!(
        err.contains("links to a table this access token can't see"),
        "{err}"
    );

    // With Clients readable too, titles come back.
    let (_, both) = scoped(
        &app,
        &inv.member,
        json!([{ "projectId": w.studio, "level": "read" }]),
    )
    .await;
    let rows = tool(
        &app,
        &both,
        "query_rows",
        json!({ "table_id": inv.table, "where": { "id": { "in": ["rec_1"] } } }),
    )
    .await
    .unwrap();
    assert_eq!(rows["titles"]["rec_c1"], "Kestrel Labs");
}

#[sqlx::test]
async fn search_only_finds_rows_in_visible_tables(pool: PgPool) {
    let app = TestApp::new(pool);
    app.hub.ready().await;
    let w = world(&app).await;
    let inv = &w.inv;
    let res = app
        .call(
            Method::PUT,
            "/api/search/settings",
            Some(json!({ "backend": "postgres" })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let everything = app
        .call(
            Method::POST,
            "/api/tokens",
            Some(json!({ "name": "All", "scope": "read" })),
            Some(&inv.member),
        )
        .await
        .body["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let (_, invoices_only) = scoped(
        &app,
        &inv.member,
        json!([{ "tableId": inv.table, "level": "read" }]),
    )
    .await;
    let tables = |res: &Value| -> Vec<String> {
        res["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| id(&r["tableId"]))
            .collect()
    };
    // Kestrel is a client's name; wait for the index to have it.
    let mut found = Vec::new();
    for _ in 0..50 {
        let res = tool(
            &app,
            &everything,
            "search_rows",
            json!({ "query": "Kestrel" }),
        )
        .await
        .unwrap();
        found = tables(&res);
        if found.contains(&inv.clients) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(found.contains(&inv.clients), "{found:?}");
    let res = tool(
        &app,
        &invoices_only,
        "search_rows",
        json!({ "query": "Kestrel" }),
    )
    .await
    .unwrap();
    assert!(tables(&res).iter().all(|t| t == &inv.table), "{res}");
    assert!(!res.to_string().contains(&inv.clients));
}

#[sqlx::test]
async fn grants_are_checked_and_calls_are_noted(pool: PgPool) {
    let app = TestApp::new(pool);
    let w = world(&app).await;
    let inv = &w.inv;
    let make = |grants: Value| {
        let app = &app;
        let member = inv.member.clone();
        async move {
            app.call(
                Method::POST,
                "/api/tokens",
                Some(json!({ "name": "x", "restricted": true, "grants": grants })),
                Some(&member),
            )
            .await
        }
    };
    for (grants, path) in [
        (
            json!([{ "tableId": "tbl_nope", "level": "read" }]),
            "grants[0]",
        ),
        (
            json!([{ "projectId": w.studio, "tableId": inv.table, "level": "read" }]),
            "grants[0]",
        ),
        (json!([{ "level": "read" }]), "grants[0]"),
        (
            json!([{ "tableId": inv.table, "level": "read" }, { "tableId": inv.table, "level": "none" }]),
            "grants[1]",
        ),
    ] {
        let res = make(grants).await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
        assert_eq!(res.body["error"]["path"], path, "{}", res.text);
    }
    let res = make(json!([{ "tableId": inv.table, "level": "admin" }])).await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);

    // Existing and new whole-workspace tokens list as unrestricted.
    let (token_id, token) = scoped(
        &app,
        &inv.member,
        json!([{ "projectId": w.studio, "level": "read" }, { "tableId": w.payroll, "level": "none" }]),
    )
    .await;
    let list = app.get("/api/tokens", Some(&inv.member)).await.body;
    let mine = list
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == token_id.as_str())
        .unwrap()
        .clone();
    assert_eq!(mine["restricted"], true);
    assert_eq!(
        mine["grants"],
        json!([{ "projectId": w.studio, "level": "read" }, { "tableId": w.payroll, "level": "none" }])
    );

    // Someone else's token can't be changed or read.
    for (method, path) in [
        (Method::PATCH, format!("/api/tokens/{token_id}")),
        (Method::GET, format!("/api/tokens/{token_id}/activity")),
    ] {
        let res = app
            .call(
                method,
                &path,
                Some(json!({ "grants": [] })),
                Some(&inv.admin),
            )
            .await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{path}");
    }

    tool(&app, &token, "query_rows", json!({ "table_id": inv.table }))
        .await
        .unwrap();
    tool(&app, &token, "query_rows", json!({ "table_id": w.payroll }))
        .await
        .unwrap_err();
    tool(
        &app,
        &token,
        "query_rows",
        json!({ "table_id": inv.table, "where": { "Amount": { "contains": "4" } } }),
    )
    .await
    .unwrap_err();
    let calls = app
        .get(
            &format!("/api/tokens/{token_id}/activity"),
            Some(&inv.member),
        )
        .await
        .body;
    let summary: Vec<(String, String, String)> = calls
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                id(&c["tool"]),
                c["tableName"].as_str().unwrap_or("").to_owned(),
                id(&c["outcome"]),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                "query_rows".to_owned(),
                "Invoices".to_owned(),
                "error".to_owned()
            ),
            (
                "query_rows".to_owned(),
                "Payroll".to_owned(),
                "denied".to_owned()
            ),
            (
                "query_rows".to_owned(),
                "Invoices".to_owned(),
                "ok".to_owned()
            ),
        ]
    );
    assert!(
        !calls.to_string().contains("contains"),
        "arguments aren't kept"
    );

    // Deleting a table drops its grants; deleting the token drops its calls.
    let res = app
        .call(
            Method::DELETE,
            &format!("/api/tables/{}", w.payroll),
            None,
            Some(&inv.admin),
        )
        .await;
    assert!(res.status.is_success(), "{}", res.text);
    let list = app.get("/api/tokens", Some(&inv.member)).await.body;
    assert_eq!(
        list.as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == token_id.as_str())
            .unwrap()["grants"],
        json!([{ "projectId": w.studio, "level": "read" }])
    );
    app.call(
        Method::DELETE,
        &format!("/api/tokens/{token_id}"),
        None,
        Some(&inv.member),
    )
    .await;
    assert_eq!(
        app.strings("SELECT count(*)::text FROM tabula.api_token_calls")
            .await[0]
            .as_deref(),
        Some("0")
    );
}

#[sqlx::test]
async fn the_access_page_learns_whether_deleting_is_on(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let res = app.get("/api/tokens/settings", Some(&admin)).await;
    assert_eq!(res.body, json!({ "deleteEnabled": false }));
    let res = app.get("/api/tokens/settings", None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn restricted_tokens_get_no_app_tools(pool: PgPool) {
    let app = TestApp::new(pool);
    let w = world(&app).await;
    let inv = &w.inv;
    // App tools don't know about grants, so even a project-wide write grant
    // doesn't open them: they'd show and grant tables outside the token's reach.
    let (_, token) = scoped(
        &app,
        &inv.member,
        json!([{ "projectId": w.studio, "level": "write" }]),
    )
    .await;
    let names = tool_names(&app, &token).await;
    assert!(names.contains(&"create_rows".to_owned()));
    for name in [
        "list_apps",
        "get_app",
        "new_app_prompt",
        "create_app",
        "update_app",
    ] {
        assert!(!names.contains(&name.to_owned()), "{name}");
    }
    let err = tool(&app, &token, "list_apps", json!({}))
        .await
        .unwrap_err();
    assert!(err.contains("whole workspace"), "{err}");
}
