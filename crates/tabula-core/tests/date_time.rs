mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use common::{Invoices, TestApp};
use serde_json::{Value, json};
use sqlx::PgPool;

/// Invoices plus a "Meeting" date and time in Asia/Kolkata (UTC+05:30):
///
/// | id    | sent as                     | stored (UTC)         | in Kolkata       |
/// |-------|-----------------------------|----------------------|------------------|
/// | rec_1 | 2025-09-01T09:30:00Z        | 2025-09-01T09:30:00Z | 2025-09-01 15:00 |
/// | rec_2 | 2025-09-01T23:00 (no zone)  | 2025-09-01T17:30:00Z | 2025-09-01 23:00 |
/// | rec_3 | 2025-08-31T20:00:00Z        | 2025-08-31T20:00:00Z | 2025-09-01 01:30 |
/// | rec_4 | 2025-09-02T10:00:00+02:00   | 2025-09-02T08:00:00Z | 2025-09-02 13:30 |
/// | rec_5 | null                        |                      |                  |
async fn meetings(app: &TestApp) -> (Invoices, String) {
    let inv = app.invoices().await;
    let field = app
        .add_field(
            &inv.admin,
            &inv.table,
            json!({ "name": "Meeting", "type": "dateTime", "options": { "timeZone": "Asia/Kolkata" } }),
        )
        .await;
    assert_eq!(field["type"], "dateTime");
    assert_eq!(field["options"]["timeZone"], "Asia/Kolkata");
    let id = field["id"].as_str().unwrap().to_owned();
    let res = app
        .update_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [
                { "id": "rec_1", "fields": { (id.as_str()): "2025-09-01T09:30:00Z" } },
                { "id": "rec_2", "fields": { (id.as_str()): "2025-09-01T23:00" } },
                { "id": "rec_3", "fields": { (id.as_str()): "2025-08-31T20:00:00Z" } },
                { "id": "rec_4", "fields": { (id.as_str()): "2025-09-02T10:00:00+02:00" } },
                { "id": "rec_5", "fields": { (id.as_str()): null } },
            ] }),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    (inv, id)
}

async fn values(app: &TestApp, inv: &Invoices, field: &str) -> Vec<Value> {
    let res = app
        .query(&inv.admin, &inv.table, json!({ "fields": [field] }))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["fields"][field].clone())
        .collect()
}

#[sqlx::test]
async fn date_times_store_instants_and_read_back_in_utc(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, m) = meetings(&app).await;
    assert_eq!(
        values(&app, &inv, &m).await,
        [
            json!("2025-09-01T09:30:00Z"),
            json!("2025-09-01T17:30:00Z"),
            json!("2025-08-31T20:00:00Z"),
            json!("2025-09-02T08:00:00Z"),
            Value::Null
        ]
    );

    // A bare date is midnight in the field's zone; a space works for the T.
    let res = app
        .create_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [
                { "fields": { (m.as_str()): "2025-09-03" } },
                { "fields": { (m.as_str()): "2025-09-03 07:05:09" } },
            ] }),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let created = res.body["records"].as_array().unwrap();
    assert_eq!(created[0]["fields"][&m], "2025-09-02T18:30:00Z");
    assert_eq!(created[1]["fields"][&m], "2025-09-03T01:35:09Z");

    for bad in [
        json!("2025-13-01T10:00"),
        json!("2025-09-01T25:00"),
        json!("yesterday"),
        json!(12),
    ] {
        let res = app
            .update_records(
                &inv.admin,
                &inv.table,
                json!({ "records": [{ "id": "rec_1", "fields": { (m.as_str()): bad } }] }),
            )
            .await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{bad}: {}", res.text);
        assert!(res.text.contains("date and time"), "{}", res.text);
    }
}

#[sqlx::test]
async fn time_zones_must_exist(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    for zone in ["Mars/Olympus", "Asia/Kolkata'; --"] {
        let res = app
            .call(
                Method::POST,
                &format!("/api/tables/{}/fields", inv.table),
                Some(
                    json!({ "name": "When", "type": "dateTime", "options": { "timeZone": zone } }),
                ),
                Some(&inv.admin),
            )
            .await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
        assert!(res.text.contains("time zone"), "{}", res.text);
    }
    // UTC when none is given.
    let field = app
        .add_field(
            &inv.admin,
            &inv.table,
            json!({ "name": "When", "type": "dateTime" }),
        )
        .await;
    assert_eq!(field["options"]["timeZone"], "UTC");
}

#[sqlx::test]
async fn date_times_filter_by_local_day_or_exact_time_and_sort_and_group(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, m) = meetings(&app).await;
    let t = m.as_str();
    let ids = |w: Value| {
        let app = &app;
        let inv = &inv;
        async move { app.ids(&inv.admin, &inv.table, json!({ "where": w })).await }
    };
    // Days are Kolkata days: rec_3 is still 31 August in UTC.
    assert_eq!(
        ids(json!({ t: "2025-09-01" })).await,
        ["rec_1", "rec_2", "rec_3"]
    );
    assert_eq!(
        ids(json!({ t: { "after": "2025-09-01" } })).await,
        ["rec_4"]
    );
    assert!(
        ids(json!({ t: { "before": "2025-09-01" } }))
            .await
            .is_empty()
    );
    // Times without a zone are Kolkata times.
    assert_eq!(ids(json!({ t: "2025-09-01T15:00" })).await, ["rec_1"]);
    assert_eq!(
        ids(json!({ t: { "after": "2025-09-01T09:30:00Z" } })).await,
        ["rec_2", "rec_4"]
    );
    assert_eq!(ids(json!({ t: { "empty": true } })).await, ["rec_5"]);
    let res = app
        .query(&inv.admin, &inv.table, json!({ "where": { t: "soon" } }))
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);

    assert_eq!(
        app.ids(
            &inv.admin,
            &inv.table,
            json!({ "sort": [{ "field": t, "dir": "asc" }] })
        )
        .await,
        ["rec_3", "rec_1", "rec_2", "rec_4", "rec_5"]
    );
    // Search finds the local time and day.
    assert_eq!(
        app.ids(&inv.admin, &inv.table, json!({ "search": "13:30" }))
            .await,
        ["rec_4"]
    );
    assert_eq!(
        app.ids(
            &inv.admin,
            &inv.table,
            json!({ "search": "2025-09-01 01:30" })
        )
        .await,
        ["rec_3"]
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
            (json!("2025-09-01"), 3),
            (json!("2025-09-02"), 1),
            (Value::Null, 1),
        ]
    );
}

async fn patch(app: &TestApp, inv: &Invoices, id: &str, body: Value) -> (Value, Value) {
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

#[sqlx::test]
async fn dates_and_date_times_convert_both_ways(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, m) = meetings(&app).await;

    // To a date: the day in the field's zone.
    let (cleared, _) = patch(&app, &inv, &m, json!({ "type": "date" })).await;
    assert_eq!(cleared, 0);
    assert_eq!(
        values(&app, &inv, &m).await,
        [
            json!("2025-09-01"),
            json!("2025-09-01"),
            json!("2025-09-01"),
            json!("2025-09-02"),
            Value::Null
        ]
    );

    // A date becomes midnight in the zone it's given.
    let issued = inv.f("issued").to_owned();
    let (cleared, field) = patch(
        &app,
        &inv,
        &issued,
        json!({ "type": "dateTime", "options": { "timeZone": "Asia/Kolkata" } }),
    )
    .await;
    assert_eq!(cleared, 0);
    assert_eq!(field["options"]["timeZone"], "Asia/Kolkata");
    assert_eq!(
        values(&app, &inv, &issued).await,
        [
            json!("2025-08-31T18:30:00Z"),
            json!("2025-09-02T18:30:00Z"),
            Value::Null,
            json!("2025-09-30T18:30:00Z"),
            json!("2025-08-31T18:30:00Z"),
        ]
    );

    // To text: the local time, as the grid shows it.
    let (_, _) = patch(&app, &inv, &issued, json!({ "type": "text" })).await;
    assert_eq!(
        values(&app, &inv, &issued).await[1],
        json!("2025-09-03 00:00")
    );

    // From text: times are read in the new zone; anything else is cleared.
    let q = app.qualified(&inv.table).await;
    let notes = inv.f("notes").to_owned();
    app.sql(&format!(
        "UPDATE {q} SET notes = '2025-09-01 10:00' WHERE _id = 'rec_2';
         UPDATE {q} SET notes = '2025-09-01T10:00:00Z' WHERE _id = 'rec_3'"
    ))
    .await;
    let (cleared, _) = patch(
        &app,
        &inv,
        &notes,
        json!({ "type": "dateTime", "options": { "timeZone": "Asia/Kolkata" } }),
    )
    .await;
    // rec_1 "Rush job" and rec_4 "rush" don't read as times.
    assert_eq!(cleared, 2);
    assert_eq!(
        values(&app, &inv, &notes).await,
        [
            Value::Null,
            json!("2025-09-01T04:30:00Z"),
            json!("2025-09-01T10:00:00Z"),
            Value::Null,
            Value::Null
        ]
    );
}

#[sqlx::test]
async fn csv_export_writes_local_times(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, _) = meetings(&app).await;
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
    assert!(lines[0].ends_with(",Meeting"), "{}", lines[0]);
    assert!(lines[1].ends_with(",2025-09-01 15:00"), "{}", lines[1]);
    assert!(lines[3].ends_with(",2025-09-01 01:30"), "{}", lines[3]);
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
async fn agents_read_and_write_date_times_over_mcp(pool: PgPool) {
    let app = TestApp::new(pool);
    let (inv, _) = meetings(&app).await;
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

    let schema = tool(
        &app,
        &token,
        "get_table_schema",
        json!({ "table_id": inv.table }),
    )
    .await
    .unwrap();
    let field = schema["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "Meeting")
        .unwrap();
    assert_eq!(field["type"], "dateTime");
    assert_eq!(field["timeZone"], "Asia/Kolkata");

    let res = tool(
        &app,
        &token,
        "query_rows",
        json!({ "table_id": inv.table, "where": { "Meeting": "2025-09-01" },
                "fields": ["Name", "Meeting"], "sort": [{ "field": "Meeting", "dir": "desc" }] }),
    )
    .await
    .unwrap();
    assert_eq!(
        res["rows"],
        json!([
            { "id": "rec_2", "fields": { "Name": "INV-2", "Meeting": "2025-09-01T17:30:00Z" } },
            { "id": "rec_1", "fields": { "Name": "INV-1", "Meeting": "2025-09-01T09:30:00Z" } },
            { "id": "rec_3", "fields": { "Name": "inv-3", "Meeting": "2025-08-31T20:00:00Z" } },
        ])
    );

    let updated = tool(
        &app,
        &token,
        "update_rows",
        json!({ "table_id": inv.table, "rows": [{ "id": "rec_5", "fields": { "Meeting": "2025-12-31T18:00" } }] }),
    )
    .await
    .unwrap();
    assert_eq!(
        updated["rows"][0]["fields"]["Meeting"],
        json!("2025-12-31T12:30:00Z")
    );

    let created = tool(
        &app,
        &token,
        "create_fields",
        json!({ "table_id": inv.table, "fields": [{ "name": "Call", "type": "date_time", "time_zone": "America/New_York" }] }),
    )
    .await
    .unwrap();
    let text = created.to_string();
    assert!(text.contains("America/New_York"), "{text}");
}
