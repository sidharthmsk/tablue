mod common;

use axum::http::{Method, StatusCode};
use common::{Invoices, TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;

/// A form view on Invoices asking Name (required), Amount and Status.
async fn form(app: &TestApp, inv: &Invoices) -> String {
    let res = app
        .call(
            Method::POST,
            &format!("/api/tables/{}/views", inv.table),
            Some(json!({ "name": "Intake", "type": "form" })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let view = res.body["id"].as_str().unwrap().to_owned();
    let res = set_form(
        app,
        inv,
        &view,
        json!({
            "title": "New invoice",
            "description": "Tell us what to bill.",
            "fields": [
                { "field": inv.f("name"), "label": "Invoice number", "required": true },
                { "field": inv.f("amount"), "help": "In dollars" },
                { "field": inv.f("status") },
            ],
        }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    view
}

async fn set_form(app: &TestApp, inv: &Invoices, view: &str, form: Value) -> TestResponse {
    app.call(
        Method::PATCH,
        &format!("/api/views/{view}"),
        Some(json!({ "config": { "form": form } })),
        Some(&inv.admin),
    )
    .await
}

async fn link_on(app: &TestApp, inv: &Invoices, view: &str) -> TestResponse {
    app.call(
        Method::POST,
        &format!("/api/views/{view}/form-link"),
        None,
        Some(&inv.member),
    )
    .await
}

async fn token(app: &TestApp, inv: &Invoices, view: &str) -> String {
    let res = link_on(app, inv, view).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body["token"].as_str().unwrap().to_owned()
}

async fn submit(app: &TestApp, token: &str, fields: Value) -> TestResponse {
    app.call(
        Method::POST,
        &format!("/api/forms/{token}/submit"),
        Some(json!({ "fields": fields })),
        None,
    )
    .await
}

#[sqlx::test]
async fn new_form_views_ask_every_working_field(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let res = app
        .call(
            Method::POST,
            &format!("/api/tables/{}/views", inv.table),
            Some(json!({ "name": "Intake", "type": "form" })),
            Some(&inv.admin),
        )
        .await;
    let form = &res.body["config"]["form"];
    assert_eq!(form["fields"].as_array().unwrap().len(), 10);
    assert_eq!(
        form["fields"][0],
        json!({ "field": inv.f("name"), "label": null, "help": null, "required": false })
    );
    assert_eq!(form["title"], Value::Null);
}

#[sqlx::test]
async fn form_settings_are_checked_and_cleaned_up(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let view = form(&app, &inv).await;

    let res = set_form(
        &app,
        &inv,
        &view,
        json!({ "fields": [{ "field": "fld_nope00" }] }),
    )
    .await;
    assert_eq!(res.code(), "field_not_found");
    assert_eq!(res.body["error"]["path"], "config.form.fields[0].field");
    let name = inv.f("name");
    let res = set_form(
        &app,
        &inv,
        &view,
        json!({ "fields": [{ "field": name }, { "field": name }] }),
    )
    .await;
    assert_eq!(res.code(), "invalid_value");
    assert_eq!(res.body["error"]["path"], "config.form.fields[1].field");
    let res = set_form(&app, &inv, &view, json!({ "title": "x".repeat(501) })).await;
    assert_eq!(res.body["error"]["path"], "config.form.title");

    let res = app
        .call(
            Method::DELETE,
            &format!("/api/fields/{}", inv.f("amount")),
            None,
            Some(&inv.admin),
        )
        .await;
    assert!(res.status.is_success(), "{}", res.text);
    let schema = app
        .get(&format!("/api/tables/{}", inv.table), Some(&inv.admin))
        .await;
    let config = schema.body["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == view.as_str())
        .unwrap()["config"]
        .clone();
    let asked: Vec<&str> = config["form"]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| q["field"].as_str().unwrap())
        .collect();
    assert_eq!(asked, [inv.f("name"), inv.f("status")]);
}

#[sqlx::test]
async fn the_public_form_shows_only_its_questions(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let view = form(&app, &inv).await;

    let res = app
        .get(&format!("/api/views/{view}/form-link"), Some(&inv.admin))
        .await;
    assert_eq!(res.body, json!({ "token": null }));
    let token = token(&app, &inv, &view).await;
    assert_eq!(token.len(), 22);
    let res = app
        .get(&format!("/api/views/{view}/form-link"), Some(&inv.admin))
        .await;
    assert_eq!(res.body["token"], token.as_str());

    // No session needed.
    let res = app.get(&format!("/api/forms/{token}"), None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.headers["cache-control"], "no-store");
    assert_eq!(res.body["title"], "New invoice");
    assert_eq!(res.body["description"], "Tell us what to bill.");
    assert_eq!(res.body["submitLabel"], "Submit");
    assert_eq!(res.body["thanks"], "Thanks, your response was recorded.");
    let q = res.body["questions"].as_array().unwrap();
    assert_eq!(q.len(), 3);
    assert_eq!(q[0]["label"], "Invoice number");
    assert_eq!(q[0]["required"], true);
    assert_eq!(q[1]["label"], "Amount");
    assert_eq!(q[1]["help"], "In dollars");
    assert_eq!(q[1]["type"], "currency");
    assert_eq!(q[2]["choices"].as_array().unwrap().len(), 4);
    // Nothing about records, other fields or the table leaks.
    for word in ["rec_", "INV-1", "Notes", "tbl_", "studio_ops"] {
        assert!(
            !res.text.contains(word),
            "public form mentions {word}: {}",
            res.text
        );
    }

    for bad in ["nope", "aaaaaaaaaaaaaaaaaaaaaa", "aaaaaaaaaaa%27aaaaaaaaaa"] {
        let res = app.get(&format!("/api/forms/{bad}"), None).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND);
        assert_eq!(
            res.body["error"]["message"],
            "This form isn't accepting responses."
        );
    }
}

#[sqlx::test]
async fn submissions_are_checked_and_made_by_no_one(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let view = form(&app, &inv).await;
    let token = token(&app, &inv, &view).await;
    let (name, amount, status) = (inv.f("name"), inv.f("amount"), inv.f("status"));

    let res = submit(&app, &token, json!({ amount: 10 })).await;
    assert_eq!(res.code(), "invalid_value");
    assert_eq!(res.body["error"]["message"], "Required");
    assert_eq!(res.body["error"]["path"], format!("fields.{name}"));
    let res = submit(&app, &token, json!({ name: "   " })).await;
    assert_eq!(res.body["error"]["message"], "Required");

    // Fields off the form can't be written, even real ones.
    let res = submit(
        &app,
        &token,
        json!({ name: "INV-9", inv.f("notes"): "sneaky" }),
    )
    .await;
    assert_eq!(res.code(), "invalid_request");
    assert_eq!(
        res.body["error"]["path"],
        format!("fields.{}", inv.f("notes"))
    );

    let res = submit(&app, &token, json!({ name: "INV-9", status: "Nope" })).await;
    assert_eq!(res.code(), "invalid_value");
    assert_eq!(res.body["error"]["path"], format!("fields.{status}"));

    let res = submit(
        &app,
        &token,
        json!({ name: "INV-9", amount: 12.5, status: "Sent" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.text);
    let q = app.qualified(&inv.table).await;
    let rows: Vec<(Option<String>, Option<String>, f64)> = sqlx::query_as(sqlx::AssertSqlSafe(
        format!("SELECT status, _created_by, _order FROM {q} WHERE name = 'INV-9'"),
    ))
    .fetch_all(&app.pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0.as_deref(), Some("Sent"));
    assert_eq!(rows[0].1, None);
    assert!(rows[0].2 > 5.0, "goes at the end");

    let res = app
        .call_with(
            Method::POST,
            &format!("/api/forms/{token}/submit"),
            Some(json!({ "fields": { name: "x".repeat(70_000) } })),
            None,
            &[],
        )
        .await;
    assert_eq!(res.code(), "too_large");
}

#[sqlx::test]
async fn submissions_are_rate_limited_per_ip(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let view = form(&app, &inv).await;
    let token = token(&app, &inv, &view).await;
    for i in 0..10 {
        let res = submit(&app, &token, json!({ inv.f("name"): format!("R{i}") })).await;
        assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.text);
    }
    let res = submit(&app, &token, json!({ inv.f("name"): "R10" })).await;
    assert_eq!(res.code(), "rate_limited");
}

#[sqlx::test]
async fn regenerating_or_turning_off_revokes_the_old_link(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let view = form(&app, &inv).await;
    let first = token(&app, &inv, &view).await;
    let second = token(&app, &inv, &view).await;
    assert_ne!(first, second);
    assert_eq!(
        app.get(&format!("/api/forms/{first}"), None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.get(&format!("/api/forms/{second}"), None).await.status,
        StatusCode::OK
    );
    let res = submit(&app, &first, json!({ inv.f("name"): "Old" })).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);

    let res = app
        .call(
            Method::DELETE,
            &format!("/api/views/{view}/form-link"),
            None,
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    assert_eq!(
        app.get(&format!("/api/forms/{second}"), None).await.status,
        StatusCode::NOT_FOUND
    );

    // Deleting the view takes its link with it.
    let third = token(&app, &inv, &view).await;
    let res = app
        .call(
            Method::DELETE,
            &format!("/api/views/{view}"),
            None,
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    assert_eq!(
        app.get(&format!("/api/forms/{third}"), None).await.status,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test]
async fn public_forms_never_ask_user_or_link_fields(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let view = form(&app, &inv).await;

    // A grid has no link.
    let schema = app
        .get(&format!("/api/tables/{}", inv.table), Some(&inv.admin))
        .await;
    let grid = schema.body["views"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(link_on(&app, &inv, &grid).await.code(), "invalid_request");

    // A form asking a user field can't get a link…
    let res = set_form(
        &app,
        &inv,
        &view,
        json!({ "fields": [{ "field": inv.f("name") }, { "field": inv.f("owner") }] }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK);
    let res = link_on(&app, &inv, &view).await;
    assert_eq!(res.code(), "invalid_request");
    assert!(
        res.body["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Owner can't be on a public form")
    );

    // …and a form with a link can't add one.
    let res = set_form(
        &app,
        &inv,
        &view,
        json!({ "fields": [{ "field": inv.f("name") }, { "field": inv.f("notes") }] }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK);
    let token = token(&app, &inv, &view).await;
    let res = set_form(
        &app,
        &inv,
        &view,
        json!({ "fields": [{ "field": inv.f("client") }] }),
    )
    .await;
    assert_eq!(res.code(), "invalid_value");
    assert_eq!(res.body["error"]["path"], "config.form.fields");

    // A question retyped to a user field leaves the public form.
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{}", inv.f("notes")),
            Some(json!({ "type": "user" })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let res = app.get(&format!("/api/forms/{token}"), None).await;
    let q = res.body["questions"].as_array().unwrap();
    assert_eq!(q.len(), 1);
    assert_eq!(q[0]["field"], inv.f("name"));
    let res = submit(&app, &token, json!({ inv.f("notes"): inv.member_id })).await;
    assert_eq!(res.code(), "invalid_request");
}
