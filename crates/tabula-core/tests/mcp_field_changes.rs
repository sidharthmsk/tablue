//! Changing fields and tables after they exist over MCP (#141): update_field,
//! delete_field, rename_table and delete_table, and the grants they need.

mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use common::{Invoices, TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;
use tabula_core::{AppState, AuthMode};

async fn secret(app: &TestApp, cookie: &str, scope: &str) -> String {
    let res = app
        .call(
            Method::POST,
            "/api/tokens",
            Some(json!({ "name": "Claude", "scope": scope })),
            Some(cookie),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body["secret"].as_str().unwrap().to_owned()
}

/// A restricted token with these grants.
async fn scoped(app: &TestApp, cookie: &str, grants: Value) -> String {
    let res = app
        .call(
            Method::POST,
            "/api/tokens",
            Some(json!({ "name": "Scoped agent", "restricted": true, "grants": grants })),
            Some(cookie),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body["secret"].as_str().unwrap().to_owned()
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

async fn tool_names(app: &TestApp, token: &str) -> Vec<String> {
    let res = rpc(app, token, "tools/list", json!({})).await;
    res.body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect()
}

fn with_delete(pool: PgPool) -> TestApp {
    let auth = AuthMode::Accounts {
        secure_cookies: false,
    };
    TestApp::with_state(
        pool.clone(),
        AppState::new(pool, auth, false).with_mcp_delete(true),
    )
}

/// A field as get_table_schema shows it, or None.
async fn schema_field(app: &TestApp, token: &str, table: &str, name: &str) -> Option<Value> {
    let schema = tool(app, token, "get_table_schema", json!({ "table_id": table }))
        .await
        .unwrap();
    schema["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == name)
        .cloned()
}

/// Status by row ID, straight from Postgres.
async fn statuses(app: &TestApp, inv: &Invoices) -> Vec<Option<String>> {
    let q = app.qualified(&inv.table).await;
    let col = app.field_db_name(inv.f("status")).await;
    app.strings(&format!("SELECT {col} FROM {q} ORDER BY _order"))
        .await
}

fn s(v: &str) -> Option<String> {
    Some(v.to_owned())
}

#[sqlx::test]
async fn a_write_token_edits_a_single_selects_options(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let t = secret(&app, &inv.member, "write").await;
    let status = |extra: Value| {
        let mut args = json!({ "table_id": inv.table, "field": "Status" });
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        args
    };

    // Add an option; rows can use it straight away.
    let field = tool(
        &app,
        &t,
        "update_field",
        status(json!({ "add_choices": ["Void", { "name": "Disputed", "color": "red" }] })),
    )
    .await
    .unwrap();
    assert_eq!(
        field["choices"],
        json!(["Draft", "Sent", "Paid", "Overdue", "Void", "Disputed"])
    );
    assert_eq!(field["cleared"], 0);
    let made = tool(
        &app,
        &t,
        "create_rows",
        json!({ "table_id": inv.table, "rows": [{ "Name": "INV-6", "Status": "Void" }] }),
    )
    .await
    .unwrap();
    assert_eq!(made["rows"][0]["fields"]["Status"], "Void");

    // Rename, recolour and reorder: rows follow the renamed option.
    tool(
        &app,
        &t,
        "update_field",
        status(json!({
            "change_choices": [{ "option": "paid", "name": "Settled", "color": "green" }],
            "choice_order": ["Settled", "Void"],
        })),
    )
    .await
    .unwrap();
    let field = schema_field(&app, &t, &inv.table, "Status").await.unwrap();
    assert_eq!(
        field["choices"],
        json!(["Settled", "Void", "Draft", "Sent", "Overdue", "Disputed"])
    );
    let colors = app
        .strings(&format!(
            "SELECT c->>'color' FROM tabula.fields, jsonb_array_elements(options->'choices') c
             WHERE id = '{}' AND c->>'name' = 'Settled'",
            inv.f("status")
        ))
        .await;
    assert_eq!(colors, [s("green")]);
    let rows = statuses(&app, &inv).await;
    assert_eq!(rows[0], s("Settled"), "{rows:?}");

    // Removing an option rows use empties it in those rows, and says how many.
    // A dry run only counts.
    let dry = tool(
        &app,
        &t,
        "update_field",
        status(json!({ "remove_choices": ["Overdue"], "dry_run": true })),
    )
    .await
    .unwrap();
    assert_eq!(dry, json!({ "dryRun": true, "cleared": 1 }));
    assert_eq!(statuses(&app, &inv).await[3], s("Overdue"));
    let field = tool(
        &app,
        &t,
        "update_field",
        status(json!({ "remove_choices": ["Overdue", "Disputed"] })),
    )
    .await
    .unwrap();
    assert_eq!(field["cleared"], 1);
    assert_eq!(
        statuses(&app, &inv).await,
        [s("Settled"), s("Sent"), None, None, s("Draft"), s("Void")]
    );
    let field = schema_field(&app, &t, &inv.table, "Status").await.unwrap();
    assert_eq!(
        field["choices"],
        json!(["Settled", "Void", "Draft", "Sent"])
    );

    // Mistakes are refused with what to do instead, and change nothing.
    let err = tool(
        &app,
        &t,
        "update_field",
        status(json!({ "remove_choices": ["Lost"] })),
    )
    .await
    .unwrap_err();
    assert!(
        err.contains("No option 'Lost'") && err.contains("Settled"),
        "{err}"
    );
    let err = tool(
        &app,
        &t,
        "update_field",
        status(json!({ "add_choices": ["Sent"] })),
    )
    .await
    .unwrap_err();
    assert!(err.contains("already an option 'Sent'"), "{err}");
    let err = tool(
        &app,
        &t,
        "update_field",
        json!({ "table_id": inv.table, "field": "Amount", "add_choices": ["X"] }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("only for singleSelect"), "{err}");
    let err = tool(
        &app,
        &t,
        "update_field",
        status(json!({ "choices": ["Only"] })),
    )
    .await
    .unwrap_err();
    assert!(err.contains("unknown field `choices`"), "{err}");
}

#[sqlx::test]
async fn defaults_decimals_and_currency_change_and_clear(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let t = secret(&app, &inv.member, "write").await;

    let field = tool(
        &app,
        &t,
        "update_field",
        json!({ "table_id": inv.table, "field": "Status", "default": "Draft" }),
    )
    .await
    .unwrap();
    assert_eq!(field["default"], "Draft");
    let made = tool(
        &app,
        &t,
        "create_rows",
        json!({ "table_id": inv.table, "rows": [{ "Name": "INV-6" }] }),
    )
    .await
    .unwrap();
    assert_eq!(made["rows"][0]["fields"]["Status"], "Draft");

    // The default follows its option's rename.
    tool(
        &app,
        &t,
        "update_field",
        json!({ "table_id": inv.table, "field": "Status", "change_choices": [{ "option": "Draft", "name": "New" }] }),
    )
    .await
    .unwrap();
    let field = schema_field(&app, &t, &inv.table, "Status").await.unwrap();
    assert_eq!(field["default"], "New");

    // A select's default must be one of its options.
    let err = tool(
        &app,
        &t,
        "update_field",
        json!({ "table_id": inv.table, "field": "Status", "default": "Nope" }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("one of its options"), "{err}");

    // null clears it.
    tool(
        &app,
        &t,
        "update_field",
        json!({ "table_id": inv.table, "field": "Status", "default": null }),
    )
    .await
    .unwrap();
    let field = schema_field(&app, &t, &inv.table, "Status").await.unwrap();
    assert!(field.get("default").is_none(), "{field}");

    // Currency and decimals, with a default on the same field.
    let field = tool(
        &app,
        &t,
        "update_field",
        json!({ "table_id": inv.table, "field": "Amount", "currency": "usd", "decimals": 0, "default": 100 }),
    )
    .await
    .unwrap();
    assert_eq!(field["currency"], "USD");
    assert_eq!(field["decimals"], 0);
    assert_eq!(field["default"], 100);
    let err = tool(
        &app,
        &t,
        "update_field",
        json!({ "table_id": inv.table, "field": "Notes", "decimals": 2 }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("only for number and currency"), "{err}");
    let err = tool(
        &app,
        &t,
        "update_field",
        json!({ "table_id": inv.table, "field": "Amount" }),
    )
    .await
    .unwrap_err();
    assert!(err.starts_with("Nothing to change"), "{err}");
}

#[sqlx::test]
async fn type_changes_follow_the_apps_rules(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let t = secret(&app, &inv.member, "write").await;

    // Text to number: values that don't convert are counted and emptied.
    let field = tool(
        &app,
        &t,
        "update_field",
        json!({ "table_id": inv.table, "field": "Notes", "type": "number", "name": "Score" }),
    )
    .await
    .unwrap();
    assert_eq!(field["type"], "number");
    assert_eq!(field["name"], "Score");
    assert_eq!(field["cleared"], 2);

    // Becoming a single select turns values into options.
    let field = tool(
        &app,
        &t,
        "update_field",
        json!({ "table_id": inv.table, "field": "Email", "type": "single_select", "add_choices": ["b@x.com"] }),
    )
    .await
    .unwrap();
    assert_eq!(field["choices"], json!(["b@x.com", "a@x.com"]));

    let err = tool(
        &app,
        &t,
        "update_field",
        json!({ "table_id": inv.table, "field": "Name", "type": "checkbox" }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("The primary field must be"), "{err}");
    let err = tool(
        &app,
        &t,
        "update_field",
        json!({ "table_id": inv.table, "field": "Amount", "type": "link" }),
    )
    .await
    .unwrap_err();
    assert!(
        err.contains("Invalid arguments") || err.contains("into links"),
        "{err}"
    );
}

#[sqlx::test]
async fn deletes_need_the_server_switch_and_spare_the_primary_field(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let inv = app.invoices().await;
    let write = secret(&app, &inv.member, "write").await;
    let read = secret(&app, &inv.member, "read").await;

    // Switch off: refused, and not offered.
    let names = tool_names(&app, &write).await;
    for n in ["update_field", "rename_table"] {
        assert!(names.contains(&n.to_owned()), "{n} missing");
    }
    for n in ["delete_field", "delete_table"] {
        assert!(!names.contains(&n.to_owned()), "{n} offered");
    }
    let err = tool(
        &app,
        &write,
        "delete_field",
        json!({ "table_id": inv.table, "field": "Notes" }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("MCP_ALLOW_DELETE"), "{err}");
    let err = tool(
        &app,
        &write,
        "delete_table",
        json!({ "table_id": inv.clients }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("MCP_ALLOW_DELETE"), "{err}");

    let on = with_delete(pool);
    // A read token gets none of them.
    let names = tool_names(&on, &read).await;
    for n in [
        "update_field",
        "rename_table",
        "delete_field",
        "delete_table",
    ] {
        assert!(
            !names.contains(&n.to_owned()),
            "{n} offered to a read token"
        );
    }
    assert_eq!(
        tool(
            &on,
            &read,
            "delete_field",
            json!({ "table_id": inv.table, "field": "Notes" })
        )
        .await
        .unwrap_err(),
        "This access token is read-only."
    );

    let gone = tool(
        &on,
        &write,
        "delete_field",
        json!({ "table_id": inv.table, "field": "notes" }),
    )
    .await
    .unwrap();
    assert_eq!(gone["deleted"]["name"], "Notes");
    assert!(
        schema_field(&on, &write, &inv.table, "Notes")
            .await
            .is_none()
    );
    let err = tool(
        &on,
        &write,
        "delete_field",
        json!({ "table_id": inv.table, "field": "Name" }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("primary field can't be deleted"), "{err}");

    // Renaming and deleting a table; links into it go with it.
    let renamed = tool(
        &on,
        &write,
        "rename_table",
        json!({ "table_id": inv.clients, "name": "Customers" }),
    )
    .await
    .unwrap();
    assert_eq!(renamed["name"], "Customers");
    let schema = tool(
        &on,
        &write,
        "get_table_schema",
        json!({ "table_id": inv.clients }),
    )
    .await
    .unwrap();
    assert_eq!(schema["table"]["name"], "Customers");
    let gone = tool(
        &on,
        &write,
        "delete_table",
        json!({ "table_id": inv.clients }),
    )
    .await
    .unwrap();
    assert_eq!(gone["deleted"]["name"], "Customers");
    let links: Vec<&str> = gone["deletedLinkFields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["field"].as_str().unwrap())
        .collect();
    assert_eq!(links, ["Client", "Contacts"]);
    assert!(
        schema_field(&on, &write, &inv.table, "Client")
            .await
            .is_none()
    );
    let err = tool(
        &on,
        &write,
        "get_table_schema",
        json!({ "table_id": inv.clients }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("No table"), "{err}");
}

#[sqlx::test]
async fn restricted_tokens_change_only_what_they_reach(pool: PgPool) {
    let app = with_delete(pool);
    let inv = app.invoices().await;
    let studio = app
        .get(&format!("/api/tables/{}", inv.table), Some(&inv.admin))
        .await
        .body["table"]["projectId"]
        .as_str()
        .unwrap()
        .to_owned();
    let hiring = app.create_project(&inv.admin, "Hiring").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let roles = app.create_table(&inv.admin, &hiring, "Roles").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Write on Invoices, read on Clients, nothing in Hiring.
    let writer = scoped(
        &app,
        &inv.member,
        json!([
            { "projectId": studio, "level": "read" },
            { "tableId": inv.table, "level": "write" },
        ]),
    )
    .await;
    tool(
        &app,
        &writer,
        "update_field",
        json!({ "table_id": inv.table, "field": "Status", "add_choices": ["Void"] }),
    )
    .await
    .unwrap();
    tool(
        &app,
        &writer,
        "rename_table",
        json!({ "table_id": inv.table, "name": "Bills" }),
    )
    .await
    .unwrap();
    for (name, args) in [
        (
            "update_field",
            json!({ "table_id": inv.clients, "field": "Name", "name": "X" }),
        ),
        (
            "rename_table",
            json!({ "table_id": inv.clients, "name": "X" }),
        ),
    ] {
        assert_eq!(
            tool(&app, &writer, name, args).await.unwrap_err(),
            "This access token can only read this table.",
            "{name}"
        );
    }
    for (name, args) in [
        (
            "update_field",
            json!({ "table_id": roles, "field": "Name", "name": "X" }),
        ),
        ("rename_table", json!({ "table_id": roles, "name": "X" })),
        ("delete_table", json!({ "table_id": roles })),
    ] {
        let err = tool(&app, &writer, name, args).await.unwrap_err();
        assert!(
            err.starts_with(&format!("No table '{roles}' is available")),
            "{name}: {err}"
        );
    }
    // Write isn't the delete grant, even with the server switch on.
    let names = tool_names(&app, &writer).await;
    assert!(!names.contains(&"delete_field".to_owned()), "{names:?}");
    let err = tool(
        &app,
        &writer,
        "delete_field",
        json!({ "table_id": inv.table, "field": "Notes" }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("needs the delete grant"), "{err}");
    // A link into a table it can't see can't change type: that would copy
    // the other table's titles into this one.
    let linker = scoped(
        &app,
        &inv.member,
        json!([{ "tableId": inv.table, "level": "write" }]),
    )
    .await;
    let err = tool(
        &app,
        &linker,
        "update_field",
        json!({ "table_id": inv.table, "field": "Client", "type": "text" }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("can't see"), "{err}");

    // Delete on Clients only: Invoices links to Clients, so Clients stays.
    let deleter = scoped(
        &app,
        &inv.member,
        json!([
            { "tableId": inv.table, "level": "write" },
            { "tableId": inv.clients, "level": "delete" },
        ]),
    )
    .await;
    assert!(
        tool_names(&app, &deleter)
            .await
            .contains(&"delete_table".to_owned())
    );
    let err = tool(
        &app,
        &deleter,
        "delete_table",
        json!({ "table_id": inv.clients }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("Bills's Client field links to it"), "{err}");
    // With delete on both it goes, links and all.
    let both = scoped(
        &app,
        &inv.member,
        json!([
            { "tableId": inv.table, "level": "delete" },
            { "tableId": inv.clients, "level": "delete" },
        ]),
    )
    .await;
    tool(
        &app,
        &both,
        "delete_field",
        json!({ "table_id": inv.table, "field": "Notes" }),
    )
    .await
    .unwrap();
    tool(
        &app,
        &both,
        "delete_table",
        json!({ "table_id": inv.clients }),
    )
    .await
    .unwrap();
}
