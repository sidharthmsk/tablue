mod common;

use axum::http::{Method, StatusCode};
use common::{TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;

/// An admin and an "Invoices" table in project "Studio ops" (`studio_ops.invoices`).
async fn invoices(app: &TestApp) -> (String, Value) {
    let admin = app.setup_admin().await;
    let project = app.create_project(&admin, "Studio ops").await;
    let schema = app
        .create_table(&admin, project["id"].as_str().unwrap(), "Invoices")
        .await;
    (admin, schema)
}

async fn add(app: &TestApp, cookie: &str, table: &str, body: Value) -> TestResponse {
    app.call(
        Method::POST,
        &format!("/api/tables/{table}/fields"),
        Some(body),
        Some(cookie),
    )
    .await
}

fn id(v: &Value) -> &str {
    v["id"].as_str().unwrap()
}

/// (data_type, is_nullable, column_default) for a column of studio_ops.invoices.
async fn column(app: &TestApp, name: &str) -> Vec<Option<String>> {
    app.strings(&format!(
        "SELECT unnest(ARRAY[data_type::text, is_nullable::text, column_default::text])
         FROM information_schema.columns
         WHERE table_schema = 'studio_ops' AND table_name = 'invoices' AND column_name = '{name}'"
    ))
    .await
}

#[sqlx::test]
async fn every_field_type_gets_its_column_type(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (admin, schema) = invoices(&app).await;
    let table = schema["table"]["id"].as_str().unwrap();
    let expected = [
        ("text", "text"),
        ("longText", "text"),
        ("number", "numeric"),
        ("currency", "numeric"),
        ("singleSelect", "text"),
        ("date", "date"),
        ("checkbox", "boolean"),
        ("user", "text"),
        ("email", "text"),
        ("phone", "text"),
        ("url", "text"),
    ];
    for (t, pg) in expected {
        let field = app
            .add_field(
                &admin,
                table,
                json!({ "name": format!("F {t}"), "type": t }),
            )
            .await;
        assert_eq!(field["type"], t);
        let db = app.field_db_name(id(&field)).await;
        let col = column(&app, &db).await;
        assert_eq!(col[0].as_deref(), Some(pg), "{t}");
        if t == "checkbox" {
            assert_eq!(col[1].as_deref(), Some("NO"));
            assert_eq!(col[2].as_deref(), Some("false"));
        }
    }
    // User fields are foreign keys to tabula.users.
    let bad = sqlx::query(
        "INSERT INTO studio_ops.invoices (_id, _order, f_user) VALUES ('rec_1', 1, 'usr_nobody')",
    )
    .execute(&pool)
    .await;
    assert!(bad.is_err());
}

#[sqlx::test]
async fn field_names_are_unique_and_columns_get_suffixes(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, schema) = invoices(&app).await;
    let table = schema["table"]["id"].as_str().unwrap();
    let status = app
        .add_field(&admin, table, json!({ "name": "Status", "type": "text" }))
        .await;
    assert_eq!(app.field_db_name(id(&status)).await, "status");

    let res = app
        .call(
            Method::POST,
            &format!("/api/tables/{table}/fields"),
            Some(json!({ "name": "status", "type": "text" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::CONFLICT);
    assert_eq!(res.code(), "name_taken");

    let other = app
        .add_field(&admin, table, json!({ "name": "Status!", "type": "text" }))
        .await;
    assert_eq!(app.field_db_name(id(&other)).await, "status_2");
}

#[sqlx::test]
async fn psql_columns_are_never_reused(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, schema) = invoices(&app).await;
    app.sql("ALTER TABLE studio_ops.invoices ADD COLUMN notes text")
        .await;
    let field = app
        .add_field(
            &admin,
            schema["table"]["id"].as_str().unwrap(),
            json!({ "name": "Notes", "type": "longText" }),
        )
        .await;
    assert_eq!(app.field_db_name(id(&field)).await, "notes_2");
}

#[sqlx::test]
async fn options_are_normalised(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, schema) = invoices(&app).await;
    let table = schema["table"]["id"].as_str().unwrap();
    let amount = app
        .add_field(
            &admin,
            table,
            json!({ "name": "Amount", "type": "currency" }),
        )
        .await;
    assert_eq!(
        amount["options"],
        json!({ "currency": "INR", "decimals": 2 })
    );
    let hours = app
        .add_field(
            &admin,
            table,
            json!({ "name": "Hours", "type": "number", "options": { "currency": "USD" } }),
        )
        .await;
    assert_eq!(hours["options"], json!({ "decimals": 0 }));

    let res = app
        .call(
            Method::POST,
            &format!("/api/tables/{table}/fields"),
            Some(
                json!({ "name": "Fee", "type": "currency", "options": { "currency": "dollars" } }),
            ),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST);
    assert_eq!(res.body["error"]["path"], "options.currency");

    let res = app
        .call(
            Method::POST,
            &format!("/api/tables/{table}/fields"),
            Some(
                json!({ "name": "Stage", "type": "singleSelect", "options": { "choices": [
                { "name": "A", "color": "blue" }, { "name": " A ", "color": "red" } ] } }),
            ),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST);
    assert_eq!(res.body["error"]["path"], "options.choices[1].name");
}

#[sqlx::test]
async fn defaults_are_checked_and_ride_with_the_options(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, schema) = invoices(&app).await;
    let table = schema["table"]["id"].as_str().unwrap();
    let text = add(
        &app,
        &admin,
        table,
        json!({ "name": "Code", "type": "text", "options": { "defaultValue": "NEW" } }),
    )
    .await;
    assert_eq!(text.status, StatusCode::OK, "{}", text.text);
    assert_eq!(text.body["options"]["defaultValue"], "NEW");

    // Blank text is no default at all.
    let blank = add(
        &app,
        &admin,
        table,
        json!({ "name": "Tag", "type": "text", "options": { "defaultValue": "" } }),
    )
    .await;
    assert_eq!(blank.body["options"].get("defaultValue"), None);

    let done = add(
        &app,
        &admin,
        table,
        json!({ "name": "Done", "type": "checkbox", "options": { "defaultValue": true } }),
    )
    .await;
    assert_eq!(done.body["options"]["defaultValue"], true);

    let status = add(&app, &admin, table, json!({ "name": "Stage", "type": "singleSelect",
        "options": { "choices": [{ "name": "Draft", "color": "gray" }, { "name": "Done", "color": "green" }],
                      "defaultValue": "Draft" } })).await;
    assert_eq!(status.status, StatusCode::OK, "{}", status.text);
    assert_eq!(status.body["options"]["defaultValue"], "Draft");

    // A choice that isn't there is no default, not an error: renaming one can't block a save.
    let missing = add(
        &app,
        &admin,
        table,
        json!({ "name": "Phase", "type": "singleSelect",
        "options": { "choices": [{ "name": "Draft", "color": "gray" }],
                      "defaultValue": "Nope" } }),
    )
    .await;
    assert_eq!(missing.status, StatusCode::OK, "{}", missing.text);
    assert_eq!(missing.body["options"].get("defaultValue"), None);

    // Choice names are trimmed on save, so the default's name is too.
    let untrimmed = add(
        &app,
        &admin,
        table,
        json!({ "name": "Grade", "type": "singleSelect",
        "options": { "choices": [{ "name": "A", "color": "gray" }], "defaultValue": " A " } }),
    )
    .await;
    assert_eq!(untrimmed.status, StatusCode::OK, "{}", untrimmed.text);
    assert_eq!(untrimmed.body["options"]["defaultValue"], "A");

    // Renaming a choice takes its default along, the way the choice's rows follow it.
    let choices = status.body["options"]["choices"]
        .as_array()
        .unwrap()
        .clone();
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{}", id(&status.body)),
            Some(json!({ "options": { "choices": [
                { "id": choices[0]["id"], "name": "To do", "color": "gray" },
                { "id": choices[1]["id"], "name": "Done", "color": "green" } ],
                "defaultValue": "Draft" }, "defaultChoiceId": choices[0]["id"] })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["options"]["defaultValue"], "To do");

    // A default sent with a deleted choice's ID goes away with that choice,
    // even when another choice now wears its name.
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{}", id(&status.body)),
            Some(json!({ "options": { "choices": [
                            { "id": choices[1]["id"], "name": "To do", "color": "green" } ],
                          "defaultValue": "To do" },
                          "defaultChoiceId": choices[0]["id"] })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["options"].get("defaultValue"), None);

    // An API client that names choices without IDs keeps a default whose name survives.
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{}", id(&status.body)),
            Some(
                json!({ "options": { "choices": [{ "name": "Draft", "color": "gray" }],
                                      "defaultValue": "Draft" } }),
            ),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["options"]["defaultValue"], "Draft");

    for (body, path) in [
        (
            json!({ "name": "Hours", "type": "number", "options": { "defaultValue": "5" } }),
            "options.defaultValue",
        ),
        (
            json!({ "name": "Fee", "type": "number", "options": { "defaultValue": true } }),
            "options.defaultValue",
        ),
        (
            json!({ "name": "Due", "type": "date", "options": { "defaultValue": "2025-02-29" } }),
            "options.defaultValue",
        ),
        (
            json!({ "name": "Mail", "type": "email", "options": { "defaultValue": "ada@example" } }),
            "options.defaultValue",
        ),
        (
            json!({ "name": "Paid", "type": "checkbox", "options": { "defaultValue": "yes" } }),
            "options.defaultValue",
        ),
        (
            json!({ "name": "Parent", "type": "link",
                 "options": { "linkTableId": table, "single": true, "defaultValue": "rec_1" } }),
            "options.defaultValue",
        ),
    ] {
        let res = add(&app, &admin, table, body).await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
        assert_eq!(res.body["error"]["path"], path);
    }

    // The options sent on an update are the whole set: leaving the default out clears it.
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{}", id(&text.body)),
            Some(json!({ "options": { "defaultValue": "OLD" } })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["options"]["defaultValue"], "OLD");
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{}", id(&text.body)),
            Some(json!({ "options": {} })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["options"].get("defaultValue"), None);
}

#[sqlx::test]
async fn renaming_a_choice_updates_rows_and_deleting_one_clears_them(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, schema) = invoices(&app).await;
    let table = schema["table"]["id"].as_str().unwrap();
    let status = app
        .add_field(
            &admin,
            table,
            json!({ "name": "Status", "type": "singleSelect", "options": { "choices": [
            { "name": "Todo", "color": "gray" },
            { "name": "Doing", "color": "blue" },
            { "name": "Done", "color": "green" } ] } }),
        )
        .await;
    let choices = status["options"]["choices"].as_array().unwrap();
    assert!(
        choices
            .iter()
            .all(|c| c["id"].as_str().unwrap().starts_with("cho_"))
    );
    app.sql(
        "INSERT INTO studio_ops.invoices (_id, _order, status) VALUES
             ('rec_1', 1, 'Todo'), ('rec_2', 2, 'Doing'), ('rec_3', 3, 'Done')",
    )
    .await;

    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{}", id(&status)),
            Some(json!({ "options": { "choices": [
                choices[0],
                { "id": choices[1]["id"], "name": "In progress", "color": "blue" } ] } })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["options"]["choices"][1]["name"], "In progress");
    assert_eq!(
        app.strings("SELECT status FROM studio_ops.invoices ORDER BY _order")
            .await,
        [
            Some("Todo".to_owned()),
            Some("In progress".to_owned()),
            None
        ]
    );
}

#[sqlx::test]
async fn the_primary_field_can_move_but_not_be_deleted(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, schema) = invoices(&app).await;
    let table = schema["table"]["id"].as_str().unwrap();
    let name = id(&schema["fields"][0]).to_owned();

    let res = app
        .call(
            Method::DELETE,
            &format!("/api/fields/{name}"),
            None,
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST);

    let code = app
        .add_field(&admin, table, json!({ "name": "Code", "type": "text" }))
        .await;
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{}", id(&code)),
            Some(json!({ "primary": true })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["primary"], true);
    let fields = app
        .get(&format!("/api/tables/{table}"), Some(&admin))
        .await
        .body["fields"]
        .clone();
    assert_eq!(fields[0]["primary"], false);
    let indexes = app
        .strings("SELECT indexdef FROM pg_indexes WHERE schemaname = 'studio_ops' AND tablename = 'invoices'")
        .await;
    assert!(
        indexes.iter().flatten().any(|d| d.contains("(code)")),
        "{indexes:?}"
    );

    let paid = app
        .add_field(&admin, table, json!({ "name": "Paid", "type": "checkbox" }))
        .await;
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{}", id(&paid)),
            Some(json!({ "primary": true })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST);
    assert_eq!(res.body["error"]["path"], "primary");
}

#[sqlx::test]
async fn renaming_and_deleting_a_field_changes_its_column(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, schema) = invoices(&app).await;
    let table = schema["table"]["id"].as_str().unwrap();
    let field = app
        .add_field(&admin, table, json!({ "name": "Due", "type": "date" }))
        .await;
    let path = format!("/api/fields/{}", id(&field));

    let res = app
        .call(
            Method::PATCH,
            &path,
            Some(json!({ "name": "Due date" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["name"], "Due date");
    assert_eq!(column(&app, "due_date").await[0].as_deref(), Some("date"));

    let res = app.call(Method::DELETE, &path, None, Some(&admin)).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    assert!(column(&app, "due_date").await.is_empty());
    let res = app.call(Method::DELETE, &path, None, Some(&admin)).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    assert_eq!(res.code(), "field_not_found");
}
