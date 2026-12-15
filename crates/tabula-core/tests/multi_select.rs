mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use common::{Invoices, TestApp};
use serde_json::{Value, json};
use sqlx::PgPool;

/// Invoices plus a "Tags" multi select (Urgent, Travel, Software), filled as
/// rec_1 [Urgent, Travel], rec_2 [Software], rec_3 [Travel], rec_4 [Travel, Urgent], rec_5 none.
async fn tagged(app: &TestApp) -> (Invoices, String) {
    let inv = app.invoices().await;
    let tags = app
        .add_field(
            &inv.admin,
            &inv.table,
            json!({ "name": "Tags", "type": "multiSelect", "options": { "choices": [
                { "name": "Urgent", "color": "red" },
                { "name": "Travel", "color": "blue" },
                { "name": "Software", "color": "green" } ] } }),
        )
        .await;
    assert_eq!(tags["type"], "multiSelect");
    let tags = tags["id"].as_str().unwrap().to_owned();
    let res = app
        .update_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [
                { "id": "rec_1", "fields": { (tags.as_str()): ["Urgent", "Travel"] } },
                { "id": "rec_2", "fields": { (tags.as_str()): ["Software"] } },
                { "id": "rec_3", "fields": { (tags.as_str()): ["Travel"] } },
                { "id": "rec_4", "fields": { (tags.as_str()): ["Travel", "Urgent"] } },
                { "id": "rec_5", "fields": { (tags.as_str()): [] } },
            ] }),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    (inv, tags)
}

async fn tags_of(app: &TestApp, inv: &Invoices, tags: &str) -> Vec<Value> {
    let res = app
        .query(&inv.admin, &inv.table, json!({ "fields": [tags] }))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["fields"][tags].clone())
        .collect()
}

#[sqlx::test]
async fn multi_selects_store_lists_of_options(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, tags) = tagged(&app).await;
    assert_eq!(
        tags_of(&app, &inv, &tags).await,
        [
            json!(["Urgent", "Travel"]),
            json!(["Software"]),
            json!(["Travel"]),
            json!(["Travel", "Urgent"]),
            Value::Null
        ]
    );

    for (bad, message) in [
        (json!(["Green"]), "no option 'Green'"),
        (json!(["Urgent", "Urgent"]), "twice"),
        (json!("Urgent"), "list of option names"),
    ] {
        let res = app
            .update_records(
                &inv.admin,
                &inv.table,
                json!({ "records": [{ "id": "rec_1", "fields": { (tags.as_str()): bad } }] }),
            )
            .await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
        assert!(res.text.contains(message), "{}", res.text);
    }

    let res = app
        .create_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [
                { "fields": { (tags.as_str()): ["Software", "Urgent"] } },
                { "fields": { (tags.as_str()): null } },
            ] }),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let created = res.body["records"].as_array().unwrap();
    assert_eq!(created[0]["fields"][&tags], json!(["Software", "Urgent"]));
    assert_eq!(created[1]["fields"][&tags], Value::Null);
}

#[sqlx::test]
async fn multi_selects_filter_sort_and_group(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, tags) = tagged(&app).await;
    let t = tags.as_str();
    let ids = |w: Value| {
        let app = &app;
        let inv = &inv;
        async move { app.ids(&inv.admin, &inv.table, json!({ "where": w })).await }
    };
    assert_eq!(
        ids(json!({ t: { "hasAny": ["Urgent", "Software"] } })).await,
        ["rec_1", "rec_2", "rec_4"]
    );
    assert_eq!(
        ids(json!({ t: { "hasAll": ["Urgent", "Travel"] } })).await,
        ["rec_1", "rec_4"]
    );
    assert_eq!(
        ids(json!({ t: { "hasNone": ["Urgent"] } })).await,
        ["rec_2", "rec_3", "rec_5"]
    );
    assert_eq!(ids(json!({ t: { "empty": true } })).await, ["rec_5"]);
    assert_eq!(
        ids(json!({ t: { "empty": false } })).await,
        ["rec_1", "rec_2", "rec_3", "rec_4"]
    );
    let res = app
        .query(
            &inv.admin,
            &inv.table,
            json!({ "where": { t: { "contains": "Urg" } } }),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);

    // Sorted by the first option's place in the list, then by how many there are.
    assert_eq!(
        app.ids(
            &inv.admin,
            &inv.table,
            json!({ "sort": [{ "field": t, "dir": "asc" }] })
        )
        .await,
        ["rec_1", "rec_3", "rec_4", "rec_2", "rec_5"]
    );
    // Search finds option names.
    assert_eq!(
        app.ids(&inv.admin, &inv.table, json!({ "search": "softw" }))
            .await,
        ["rec_2"]
    );

    let res = app
        .call(
            Method::POST,
            &format!("/api/tables/{}/records/groups", inv.table),
            Some(json!({ "field": t })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let groups: Vec<(Value, u64)> = res.body["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (g["value"].clone(), g["count"].as_u64().unwrap()))
        .collect();
    assert_eq!(
        groups,
        [
            (json!(["Urgent"]), 1),
            (json!(["Travel"]), 2),
            (json!(["Software"]), 1),
            (Value::Null, 1),
        ]
    );
}

#[sqlx::test]
async fn renaming_or_deleting_an_option_rewrites_every_list(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, tags) = tagged(&app).await;
    let field = app
        .get(&format!("/api/tables/{}", inv.table), Some(&inv.admin))
        .await
        .body["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == tags.as_str())
        .unwrap()
        .clone();
    let choices = field["options"]["choices"].as_array().unwrap().clone();
    // Rename Travel to Trips; drop Urgent.
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{tags}"),
            Some(json!({ "options": { "choices": [
                { "id": choices[1]["id"], "name": "Trips", "color": "blue" },
                choices[2],
            ] } })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(
        tags_of(&app, &inv, &tags).await,
        [
            json!(["Trips"]),
            json!(["Software"]),
            json!(["Trips"]),
            json!(["Trips"]),
            Value::Null
        ]
    );
}

#[sqlx::test]
async fn selects_and_multi_selects_convert_both_ways(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, tags) = tagged(&app).await;
    let patch = |id: String, body: Value| {
        let app = &app;
        let inv = &inv;
        async move {
            let res = app
                .call(
                    Method::PATCH,
                    &format!("/api/fields/{id}?dryRun=1"),
                    Some(body.clone()),
                    Some(&inv.admin),
                )
                .await;
            assert_eq!(res.status, StatusCode::OK, "{}", res.text);
            let cleared = res.body["cleared"].clone();
            let res = app
                .call(
                    Method::PATCH,
                    &format!("/api/fields/{id}"),
                    Some(body),
                    Some(&inv.admin),
                )
                .await;
            assert_eq!(res.status, StatusCode::OK, "{}", res.text);
            (cleared, res.body)
        }
    };

    // Multi to single keeps each record's first option, and the choices.
    let (cleared, field) = patch(tags.clone(), json!({ "type": "singleSelect" })).await;
    assert_eq!(cleared, 0);
    assert_eq!(field["options"]["choices"].as_array().unwrap().len(), 3);
    assert_eq!(
        tags_of(&app, &inv, &tags).await,
        [
            json!("Urgent"),
            json!("Software"),
            json!("Travel"),
            json!("Travel"),
            Value::Null
        ]
    );
    // And back: each value becomes a one-option list.
    let (cleared, _) = patch(tags.clone(), json!({ "type": "multiSelect" })).await;
    assert_eq!(cleared, 0);
    assert_eq!(
        tags_of(&app, &inv, &tags).await,
        [
            json!(["Urgent"]),
            json!(["Software"]),
            json!(["Travel"]),
            json!(["Travel"]),
            Value::Null
        ]
    );

    // Text splits on commas, trimmed and without repeats, and the options are made.
    let notes = inv.f("notes").to_owned();
    let q = app.qualified(&inv.table).await;
    app.sql(&format!(
        "UPDATE {q} SET notes = 'a, b ,a,, c' WHERE _id = 'rec_2'"
    ))
    .await;
    let (cleared, field) = patch(notes.clone(), json!({ "type": "multiSelect" })).await;
    assert_eq!(cleared, 0);
    let names: Vec<&str> = field["options"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Rush job", "a", "b", "c", "rush"]);
    assert_eq!(
        tags_of(&app, &inv, &notes).await,
        [
            json!(["Rush job"]),
            json!(["a", "b", "c"]),
            Value::Null,
            json!(["rush"]),
            Value::Null
        ]
    );
    // And back to text, joined the way CSV shows them.
    patch(notes.clone(), json!({ "type": "text" })).await;
    assert_eq!(tags_of(&app, &inv, &notes).await[1], json!("a, b, c"));
}

#[sqlx::test]
async fn csv_export_joins_options_with_commas(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, _) = tagged(&app).await;
    let view = app
        .strings(&format!(
            "SELECT id FROM tabula.views WHERE table_id = '{}' ORDER BY \"order\" LIMIT 1",
            inv.table
        ))
        .await[0]
        .clone()
        .unwrap();
    let res = app
        .get(&format!("/api/views/{view}/export.csv"), Some(&inv.admin))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let lines: Vec<&str> = res.text.split("\r\n").collect();
    assert!(lines[0].ends_with(",Tags"), "{}", lines[0]);
    assert!(lines[1].ends_with(",\"Urgent, Travel\""), "{}", lines[1]);
    assert!(lines[2].ends_with(",Software"), "{}", lines[2]);
    assert!(lines[5].ends_with(','), "{}", lines[5]);
}

async fn tool(app: &TestApp, token: &str, name: &str, args: Value) -> Result<Value, String> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": name, "arguments": args } });
    let req = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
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

#[sqlx::test]
async fn agents_read_and_write_multi_selects_over_mcp(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, _) = tagged(&app).await;
    let res = app
        .call(
            Method::POST,
            "/api/tokens",
            Some(json!({ "name": "Claude", "scope": "write" })),
            Some(&inv.member),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let token = res.body["secret"].as_str().unwrap().to_owned();

    let res = tool(
        &app,
        &token,
        "query_rows",
        json!({ "table_id": inv.table, "where": { "Tags": { "hasAll": ["Travel", "Urgent"] } },
                "fields": ["Name", "Tags"], "sort": [{ "field": "Name", "dir": "asc" }] }),
    )
    .await
    .unwrap();
    assert_eq!(
        res["rows"],
        json!([
            { "id": "rec_4", "fields": { "Name": "50% off_", "Tags": ["Travel", "Urgent"] } },
            { "id": "rec_1", "fields": { "Name": "INV-1", "Tags": ["Urgent", "Travel"] } },
        ])
    );

    let updated = tool(
        &app,
        &token,
        "update_rows",
        json!({ "table_id": inv.table, "rows": [{ "id": "rec_2", "fields": { "Tags": ["Travel", "Software"] } }] }),
    )
    .await
    .unwrap();
    assert_eq!(
        updated["rows"][0]["fields"]["Tags"],
        json!(["Travel", "Software"])
    );
    let err = tool(
        &app,
        &token,
        "update_rows",
        json!({ "table_id": inv.table, "rows": [{ "id": "rec_2", "fields": { "Tags": "Travel" } }] }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("list of option names"), "{err}");
}
