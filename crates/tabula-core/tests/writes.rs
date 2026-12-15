mod common;

use axum::http::{Method, StatusCode};
use common::{TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;

fn record_ids(res: &TestResponse) -> Vec<String> {
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .collect()
}

#[sqlx::test]
async fn new_records_come_back_as_stored(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let f = |k| inv.f(k);
    let res = app
        .create_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [
            { "fields": {
                (f("name")): "INV-9", (f("notes")): "Line one\nLine two", (f("amount")): 42.50,
                (f("status")): "Sent", (f("issued")): "2024-02-29", (f("done")): true,
                (f("owner")): inv.member_id, (f("client")): ["rec_c2"],
                (f("contacts")): ["rec_c3", "rec_c1"], (f("email")): "b@y.co",
            } },
            { "fields": {
                (f("notes")): "", (f("email")): "", (f("done")): null,
                (f("client")): [], (f("contacts")): [],
            } },
            { "fields": {} },
        ] }),
        )
        .await;
    let ids = record_ids(&res);
    assert_eq!(ids.len(), 3);
    assert!(
        ids.iter()
            .all(|id| id.starts_with("rec_") && id.len() == 16)
    );
    assert_eq!(
        res.body["records"][0]["fields"],
        json!({
            (f("name")): "INV-9", (f("notes")): "Line one\nLine two", (f("amount")): 42.5,
            (f("status")): "Sent", (f("issued")): "2024-02-29", (f("done")): true,
            (f("owner")): inv.member_id, (f("client")): ["rec_c2"],
            (f("contacts")): ["rec_c3", "rec_c1"], (f("email")): "b@y.co",
        })
    );
    let empty = json!({
        (f("name")): null, (f("notes")): null, (f("amount")): null, (f("status")): null,
        (f("issued")): null, (f("done")): false, (f("owner")): null, (f("client")): null,
        (f("contacts")): null, (f("email")): null,
    });
    assert_eq!(res.body["records"][1]["fields"], empty);
    assert_eq!(res.body["records"][2]["fields"], empty);
    assert_eq!(
        res.body["titles"],
        json!({ "rec_c1": "Kestrel Labs", "rec_c2": "Monsoon Coffee", "rec_c3": null })
    );

    // At the end, in request order, created by the caller, links in order.
    assert_eq!(
        &app.ids(&inv.admin, &inv.table, json!({})).await[5..],
        &ids[..]
    );
    let q = app.qualified(&inv.table).await;
    assert_eq!(
        app.strings(&format!(
            "SELECT _created_by FROM {q} WHERE _id = '{}'",
            ids[0]
        ))
        .await,
        [Some(inv.admin_id.clone())]
    );
    let contacts = app.field_db_name(f("contacts")).await;
    assert_eq!(
        app.strings(&format!(
            "SELECT _to || ':' || _order FROM studio_ops.{contacts} WHERE _from = '{}' ORDER BY _order",
            ids[0]
        ))
        .await,
        [Some("rec_c3:1".to_owned()), Some("rec_c1:2".to_owned())]
    );
}

#[sqlx::test]
async fn new_records_start_with_field_defaults(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let (admin, table) = (inv.admin.as_str(), inv.table.as_str());
    let stage = app
        .add_field(
            admin,
            table,
            json!({ "name": "Stage", "type": "singleSelect",
                    "options": { "choices": [{ "name": "Draft", "color": "gray" }, { "name": "Done", "color": "green" }],
                           "defaultValue": "Draft" } }),
        )
        .await;
    let score = app
        .add_field(
            admin,
            table,
            json!({ "name": "Score", "type": "number", "options": { "defaultValue": 7 } }),
        )
        .await;
    let priority = app
        .add_field(
            admin,
            table,
            json!({ "name": "Priority", "type": "text", "options": { "defaultValue": "Low" } }),
        )
        .await;
    let due = app
        .add_field(
            admin,
            table,
            json!({ "name": "Due", "type": "date", "options": { "defaultValue": "2025-03-04" } }),
        )
        .await;
    let urgent = app
        .add_field(
            admin,
            table,
            json!({ "name": "Urgent", "type": "checkbox", "options": { "defaultValue": true } }),
        )
        .await;
    let id = |f: &Value| f["id"].as_str().unwrap().to_owned();
    let (stage, score, priority, due, urgent) =
        (id(&stage), id(&score), id(&priority), id(&due), id(&urgent));

    // A record that sets nothing gets every default; one that sets a field keeps what it sent.
    let res = app
        .create_records(
            admin,
            table,
            json!({ "records": [
                { "fields": {} },
                { "fields": {
                    (stage.clone()): "Done", (score.clone()): 3, (urgent.clone()): false,
                    (priority.clone()): "",
                } },
            ] }),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    for (field, value) in [
        (&stage, json!("Draft")),
        (&score, json!(7.0)),
        (&priority, json!("Low")),
        (&due, json!("2025-03-04")),
        (&urgent, json!(true)),
    ] {
        assert_eq!(res.body["records"][0]["fields"][field.as_str()], value);
    }
    let sent = &res.body["records"][1]["fields"];
    assert_eq!(sent[stage.as_str()], "Done");
    assert_eq!(sent[score.as_str()], json!(3.0));
    assert_eq!(sent[urgent.as_str()], false);
    assert_eq!(sent[priority.as_str()], Value::Null);

    // Changing a field clears it: defaults are for new records only.
    let rec = res.body["records"][0]["id"].as_str().unwrap().to_owned();
    let res = app
        .update_records(
            admin,
            table,
            json!({ "records": [{ "id": rec, "fields": { (stage.clone()): null } }] }),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(
        res.body["records"][0]["fields"][stage.as_str()],
        Value::Null
    );

    // An import row that sets nothing gets the defaults too.
    let res = app
        .call(
            Method::POST,
            &format!("/api/tables/{table}/records/import"),
            Some(json!({ "records": [{ "fields": {} }] })),
            Some(admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["failed"], json!([]));
    let imported = res.body["created"][0].as_str().unwrap();
    let q = app.qualified(table).await;
    let columns = [
        app.field_db_name(&stage).await,
        app.field_db_name(&score).await,
        app.field_db_name(&priority).await,
        app.field_db_name(&due).await,
        app.field_db_name(&urgent).await,
    ];
    assert_eq!(
        app.strings(&format!(
            "SELECT {} || ':' || {} || ':' || {} || ':' || {} || ':' || {}
             FROM {q} WHERE _id = '{imported}'",
            columns[0], columns[1], columns[2], columns[3], columns[4]
        ))
        .await,
        [Some("Draft:7:Low:2025-03-04:true".to_owned())]
    );

    // A default that names a choice that just went away is dropped with it.
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{stage}"),
            Some(json!({ "options": { "choices": [{ "name": "Done", "color": "green" }], "defaultValue": "Draft" } })),
            Some(admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["options"].get("defaultValue"), None);
}

#[sqlx::test]
async fn a_broken_field_with_a_default_does_not_break_new_records(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let due = app
        .add_field(
            &inv.admin,
            &inv.table,
            json!({ "name": "Due", "type": "date", "options": { "defaultValue": "2025-03-04" } }),
        )
        .await;
    let db = app.field_db_name(due["id"].as_str().unwrap()).await;
    let q = app.qualified(&inv.table).await;
    app.sql(&format!(
        "ALTER TABLE {q} DROP COLUMN {db}; UPDATE tabula.fields SET broken = true WHERE id = '{}'",
        due["id"].as_str().unwrap()
    ))
    .await;

    // Its column is gone, so the default has nowhere to go; the row still saves.
    let res = app
        .create_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [{ "fields": {} }] }),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(
        res.body["records"][0]["fields"][due["id"].as_str().unwrap()],
        Value::Null
    );
}

#[sqlx::test]
async fn rejected_values_name_their_path(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let clients = app
        .get(&format!("/api/tables/{}", inv.clients), Some(&inv.admin))
        .await;
    let client_name = clients.body["fields"][0]["id"].as_str().unwrap().to_owned();
    let cases = [
        (inv.f("name"), json!(5), "invalid_value"),
        (inv.f("amount"), json!("12"), "invalid_value"),
        (inv.f("status"), json!("Nope"), "invalid_value"),
        (inv.f("issued"), json!("2025-02-29"), "invalid_value"),
        (inv.f("done"), json!("yes"), "invalid_value"),
        (inv.f("owner"), json!("usr_nope00"), "invalid_value"),
        (
            inv.f("client"),
            json!(["rec_c1", "rec_c2"]),
            "invalid_value",
        ),
        (inv.f("client"), json!(["rec_nope"]), "invalid_value"),
        (
            inv.f("contacts"),
            json!(["rec_c1", "rec_c1"]),
            "invalid_value",
        ),
        (
            inv.f("contacts"),
            json!(["rec_c1", "rec_nope"]),
            "invalid_value",
        ),
        (inv.f("email"), json!("ada@example"), "invalid_value"),
        ("fld_nope00", json!("x"), "field_not_found"),
        (client_name.as_str(), json!("x"), "field_not_found"),
    ];
    for (field, value, code) in cases {
        let res = app
            .create_records(
                &inv.admin,
                &inv.table,
                json!({ "records": [
                { "fields": {} },
                { "fields": { (field): value } },
            ] }),
            )
            .await;
        assert_eq!(res.code(), code, "{field} = {value}: {}", res.text);
        assert_eq!(
            res.body["error"]["path"],
            format!("records[1].fields.{field}")
        );
    }
    assert_eq!(res_count(&app, &inv).await, 5, "nothing was written");

    let res = app
        .update_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [
            { "id": "rec_1", "fields": {} },
            { "id": "rec_nope", "fields": {} },
        ] }),
        )
        .await;
    assert_eq!(
        (res.status, res.code()),
        (StatusCode::NOT_FOUND, "not_found")
    );
    assert_eq!(res.body["error"]["path"], "records[1].id");

    let q = app.qualified(&inv.table).await;
    app.sql(&format!(
        "ALTER TABLE {q} DROP COLUMN email; UPDATE tabula.fields SET broken = true WHERE id = '{}'",
        inv.f("email")
    ))
    .await;
    let res = app
        .update_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [
            { "id": "rec_1", "fields": { (inv.f("email")): "a@b.co" } },
        ] }),
        )
        .await;
    assert_eq!(res.code(), "field_not_found");
    assert_eq!(
        res.body["error"]["path"],
        format!("records[0].fields.{}", inv.f("email"))
    );
}

async fn res_count(app: &TestApp, inv: &common::Invoices) -> usize {
    app.ids(&inv.admin, &inv.table, json!({})).await.len()
}

#[sqlx::test]
async fn updates_change_only_the_fields_sent(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let f = |k| inv.f(k);
    let res = app
        .update_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [
            { "id": "rec_2", "fields": { (f("name")): "Renamed", (f("contacts")): ["rec_c1"] } },
            { "id": "rec_1", "fields": { (f("amount")): 10 } },
        ] }),
        )
        .await;
    assert_eq!(record_ids(&res), ["rec_2", "rec_1"]);
    let (two, one) = (
        &res.body["records"][0]["fields"],
        &res.body["records"][1]["fields"],
    );
    assert_eq!(
        (&two[f("name")], &two[f("amount")]),
        (&json!("Renamed"), &json!(18500.5))
    );
    assert_eq!(two[f("contacts")], json!(["rec_c1"]));
    assert_eq!(
        (&one[f("name")], &one[f("amount")]),
        (&json!("INV-1"), &json!(10.0))
    );
    assert_eq!(
        one[f("contacts")],
        json!(["rec_c2", "rec_c1"]),
        "links not sent stay"
    );
    assert_eq!(res.body["titles"]["rec_c2"], "Monsoon Coffee");

    // Links to many records are replaced as an ordered set.
    let set = |links: Value| json!({ "records": [{ "id": "rec_1", "fields": { (f("contacts")): links } }] });
    let res = app
        .update_records(
            &inv.admin,
            &inv.table,
            set(json!(["rec_c1", "rec_c3", "rec_c2"])),
        )
        .await;
    assert_eq!(
        res.body["records"][0]["fields"][f("contacts")],
        json!(["rec_c1", "rec_c3", "rec_c2"])
    );
    let contacts = app.field_db_name(f("contacts")).await;
    assert_eq!(
        app.strings(&format!(
            "SELECT _to || ':' || _order FROM studio_ops.{contacts} WHERE _from = 'rec_1' ORDER BY _order"
        ))
        .await,
        ["rec_c1:1", "rec_c3:2", "rec_c2:3"].map(|s| Some(s.to_owned()))
    );
    let res = app
        .update_records(&inv.admin, &inv.table, set(Value::Null))
        .await;
    assert_eq!(res.body["records"][0]["fields"][f("contacts")], Value::Null);

    let res = app
        .update_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [
            { "id": "rec_1", "fields": {} },
            { "id": "rec_1", "fields": {} },
        ] }),
        )
        .await;
    assert_eq!(
        (res.code(), &res.body["error"]["path"]),
        ("invalid_request", &json!("records[1].id"))
    );
}

#[sqlx::test]
async fn deletes_and_single_reads(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let one = |rid: &str| format!("/api/tables/{}/records/{rid}", inv.table);

    let res = app
        .delete_records(&inv.admin, &inv.table, json!({ "ids": ["rec_2", "rec_3"] }))
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.text);
    assert_eq!(
        app.ids(&inv.admin, &inv.table, json!({})).await,
        ["rec_1", "rec_4", "rec_5"]
    );
    let res = app.get(&one("rec_2"), Some(&inv.admin)).await;
    assert_eq!(
        (res.status, res.code()),
        (StatusCode::NOT_FOUND, "not_found")
    );

    let res = app
        .delete_records(
            &inv.admin,
            &inv.table,
            json!({ "ids": ["rec_1", "rec_nope"] }),
        )
        .await;
    assert_eq!(
        (res.code(), &res.body["error"]["path"]),
        ("not_found", &json!("ids[1]"))
    );
    assert_eq!(
        app.ids(&inv.admin, &inv.table, json!({})).await.len(),
        3,
        "nothing deleted"
    );

    // One record, with titles and who made it when.
    let res = app.get(&one("rec_1"), Some(&inv.admin)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["records"][0]["id"], "rec_1");
    assert_eq!(res.body["records"][0]["fields"][inv.f("name")], "INV-1");
    assert_eq!(
        res.body["titles"],
        json!({ "rec_c1": "Kestrel Labs", "rec_c2": "Monsoon Coffee" })
    );
    assert_eq!(
        res.body["meta"]["createdBy"],
        Value::Null,
        "psql inserted it"
    );
    for key in ["createdAt", "updatedAt"] {
        let at = res.body["meta"][key].as_str().unwrap();
        assert!(
            at.len() == 27 && at.as_bytes()[10] == b'T' && at.ends_with('Z'),
            "{at}"
        );
    }
    let made = app
        .create_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [{ "fields": {} }] }),
        )
        .await;
    let made = record_ids(&made).remove(0);
    let res = app.get(&one(&made), Some(&inv.admin)).await;
    assert_eq!(res.body["meta"]["createdBy"], inv.admin_id.as_str());

    let res = app
        .get("/api/tables/tbl_nope00/records/rec_1", Some(&inv.admin))
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn at_most_1000_records_at_a_time(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let many = |n: usize| json!({ "records": vec![json!({ "fields": {} }); n] });
    let res = app
        .create_records(&inv.admin, &inv.table, many(1_001))
        .await;
    assert_eq!(
        (res.status, res.code()),
        (StatusCode::PAYLOAD_TOO_LARGE, "too_large")
    );

    let mut events = app.events(&inv.admin).await;
    let res = app
        .create_records(&inv.admin, &inv.table, many(1_000))
        .await;
    assert_eq!(record_ids(&res).len(), 1_000);
    // One statement, one (bulk) event.
    assert_eq!(
        events.next().await,
        json!({ "kind": "record", "table": inv.table, "op": "bulk", "ids": [], "client": null })
    );
    events.quiet().await;

    let res = app
        .call(
            Method::POST,
            &format!("/api/tables/{}/records", inv.table),
            Some(many(1)),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn writes_send_one_event_tagged_with_their_tab(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let path = format!("/api/tables/{}/records", inv.table);
    let tab = [("x-tabula-client", "tabA1b2C3d4")];
    let event = |op: &str, ids: &[String], client: Option<&str>| json!({ "kind": "record", "table": inv.table, "op": op, "ids": ids, "client": client });
    let mut events = app.events(&inv.admin).await;

    let res = app
        .call_with(
            Method::POST,
            &path,
            Some(json!({ "records": [{ "fields": {} }, { "fields": {} }] })),
            Some(&inv.admin),
            &tab,
        )
        .await;
    let mut ids = record_ids(&res);
    ids.sort();
    assert_eq!(
        events.next().await,
        event("insert", &ids, Some("tabA1b2C3d4"))
    );
    events.quiet().await;

    // Columns and links in one PATCH: the table's and the junction's
    // payloads are identical, so Postgres sends one.
    let patch = json!({ "records": [{ "id": "rec_1", "fields": { (inv.f("amount")): 1, (inv.f("contacts")): ["rec_c1"] } }] });
    app.call_with(Method::PATCH, &path, Some(patch), Some(&inv.admin), &tab)
        .await;
    assert_eq!(
        events.next().await,
        event("update", &["rec_1".into()], Some("tabA1b2C3d4"))
    );
    events.quiet().await;

    // Tags that aren't 8 to 64 base62 characters are ignored.
    let long = "x".repeat(65);
    for bad in ["short", "has-a-dash-in-it", long.as_str()] {
        let patch = json!({ "records": [{ "id": "rec_2", "fields": { (inv.f("done")): true } }] });
        let res = app
            .call_with(
                Method::PATCH,
                &path,
                Some(patch),
                Some(&inv.admin),
                &[("x-tabula-client", bad)],
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.text);
        assert_eq!(
            events.next().await,
            event("update", &["rec_2".into()], None)
        );
    }

    app.call_with(
        Method::DELETE,
        &path,
        Some(json!({ "ids": ["rec_2"] })),
        Some(&inv.admin),
        &tab,
    )
    .await;
    assert_eq!(
        events.next().await,
        event("delete", &["rec_2".into()], None)
    );
    events.quiet().await;
}

#[sqlx::test]
async fn deletes_arent_tagged_so_the_tab_sees_the_cascade(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let mut events = app.events(&inv.admin).await;
    // rec_4 links to rec_c3 through both Client and Contacts.
    let res = app
        .call_with(
            Method::DELETE,
            &format!("/api/tables/{}/records", inv.clients),
            Some(json!({ "ids": ["rec_c3"] })),
            Some(&inv.admin),
            &[("x-tabula-client", "tabA1b2C3d4")],
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.text);
    assert_eq!(
        events.next().await,
        json!({ "kind": "record", "table": inv.clients, "op": "delete", "ids": ["rec_c3"], "client": null })
    );
    assert_eq!(
        events.next().await,
        json!({ "kind": "record", "table": inv.table, "op": "update", "ids": ["rec_4"], "client": null })
    );
    events.quiet().await;
}

#[sqlx::test]
async fn edits_dont_wait_on_links_to_the_record(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    // Another write linking to rec_2 holds the lock its foreign key check
    // takes. Editing rec_2 doesn't change its key, so it goes ahead.
    let q = app.qualified(&inv.table).await;
    let mut other = app.pool.begin().await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT 1 FROM {q} WHERE _id = 'rec_2' FOR KEY SHARE"
    )))
    .execute(&mut *other)
    .await
    .unwrap();
    let res = app
        .update_records(
            &inv.admin,
            &inv.table,
            json!({ "records": [
            { "id": "rec_2", "fields": { (inv.f("name")): "Edited" } },
        ] }),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);

    // Deleting does change the key, so it waits, and gives up after 3 s.
    let res = app
        .delete_records(&inv.admin, &inv.table, json!({ "ids": ["rec_2"] }))
        .await;
    assert_eq!(res.code(), "table_busy");
    other.rollback().await.unwrap();
}
