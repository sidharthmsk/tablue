mod common;

use axum::http::{Method, StatusCode};
use common::{Invoices, TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;

/// The Invoices table's project, found through the workspace.
async fn project_of(app: &TestApp, inv: &Invoices) -> String {
    let ws = app.get("/api/workspace", Some(&inv.admin)).await;
    ws.body["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == inv.table.as_str())
        .unwrap()["projectId"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn source(inv: &Invoices) -> String {
    format!(
        "export default function mount(root, tabula) {{\n  const t = tabula.table('{}');\n  t.list({{ fields: ['{}', '{}'] }});\n}}\n",
        inv.table,
        inv.f("status"),
        inv.f("amount")
    )
}

async fn create_app(app: &TestApp, inv: &Invoices, body: Value) -> TestResponse {
    let project = project_of(app, inv).await;
    app.call(
        Method::POST,
        &format!("/api/projects/{project}/apps"),
        Some(body),
        Some(&inv.admin),
    )
    .await
}

fn cash_flow(inv: &Invoices) -> Value {
    json!({
        "name": "Cash flow",
        "description": "Totals by status",
        "access": { (inv.table.clone()): { "level": "write", "fields": [inv.f("status"), inv.f("amount")] } },
        "source": source(inv),
        "lang": "js",
    })
}

#[sqlx::test]
async fn creating_an_app_stores_v1_with_the_primary_field_granted(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let res = create_app(&app, &inv, cash_flow(&inv)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let id = res.body["id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("app_"));
    assert_eq!(res.body["currentVersion"], 1);
    assert_eq!(res.body["lang"], "js");
    assert_eq!(res.body["report"]["ok"], true);
    assert_eq!(
        res.body["access"][&inv.table]["fields"],
        json!([inv.f("name"), inv.f("amount"), inv.f("status")]),
        "primary first, then in field order"
    );

    let ws = app.get("/api/workspace", Some(&inv.member)).await;
    let apps = ws.body["apps"].as_array().unwrap();
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0]["name"], "Cash flow");
    assert!(apps[0].get("source").is_none());

    let got = app.get(&format!("/api/apps/{id}"), Some(&inv.member)).await;
    assert_eq!(got.status, StatusCode::OK, "{}", got.text);
    assert_eq!(got.body["source"], source(&inv));
}

#[sqlx::test]
async fn apps_that_fail_the_check_are_refused_with_the_report(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let mut body = cash_flow(&inv);
    body["source"] = json!(format!(
        "export default function m(root, tabula) {{ fetch('/x'); tabula.table('{}'); }}",
        inv.clients
    ));
    let res = create_app(&app, &inv, body).await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
    assert_eq!(res.code(), "app_check_failed");
    let errors = res.body["error"]["details"]["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 2, "{errors:?}");
    let ws = app.get("/api/workspace", Some(&inv.admin)).await;
    assert_eq!(ws.body["apps"], json!([]));
}

#[sqlx::test]
async fn access_must_name_tables_and_fields_in_the_project(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let other = app.create_project(&inv.admin, "Elsewhere").await;
    let other = app
        .create_table(&inv.admin, other["id"].as_str().unwrap(), "Notes")
        .await;
    let other_table = other["table"]["id"].as_str().unwrap();

    let mut body = cash_flow(&inv);
    body["access"] = json!({ other_table: { "level": "read", "fields": [] } });
    let res = create_app(&app, &inv, body).await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
    assert_eq!(res.code(), "invalid_value");

    let mut body = cash_flow(&inv);
    body["access"] = json!({ (inv.table.clone()): { "level": "read", "fields": ["fld_Nope00"] } });
    let res = create_app(&app, &inv, body).await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
    assert_eq!(res.code(), "invalid_value");
}

#[sqlx::test]
async fn deleting_fields_and_tables_updates_grants(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let project = project_of(&app, &inv).await;
    let extra = app.create_table(&inv.admin, &project, "Extra").await;
    let extra = extra["table"]["id"].as_str().unwrap().to_owned();
    let mut body = cash_flow(&inv);
    body["access"][&extra] = json!({ "level": "read", "fields": [] });
    body["source"] = json!(format!(
        "export default function m(r, t) {{ t.table('{}'); t.table('{}'); '{}'; '{}'; }}",
        inv.table,
        extra,
        inv.f("status"),
        inv.f("amount")
    ));
    let res = create_app(&app, &inv, body).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let id = res.body["id"].as_str().unwrap().to_owned();

    let del = app
        .call(
            Method::DELETE,
            &format!("/api/fields/{}", inv.f("amount")),
            None,
            Some(&inv.admin),
        )
        .await;
    assert!(del.status.is_success(), "{}", del.text);
    let del = app
        .call(
            Method::DELETE,
            &format!("/api/tables/{extra}"),
            None,
            Some(&inv.admin),
        )
        .await;
    assert!(del.status.is_success(), "{}", del.text);

    let got = app.get(&format!("/api/apps/{id}"), Some(&inv.admin)).await;
    assert_eq!(
        got.body["access"],
        json!({ (inv.table.clone()): { "level": "write", "fields": [inv.f("name"), inv.f("status")] } })
    );
}

#[sqlx::test]
async fn narrowing_access_returns_a_fresh_report_without_blocking(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let id = create_app(&app, &inv, cash_flow(&inv)).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/apps/{id}"),
            Some(json!({
                "name": "Cash",
                "access": { (inv.table.clone()): { "level": "read", "fields": [inv.f("status")] } },
            })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["name"], "Cash");
    assert_eq!(res.body["report"]["ok"], false);
    assert!(
        res.body["report"]["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains(inv.f("amount"))
    );
}

#[sqlx::test]
async fn deleting_an_app_removes_it_and_its_favorites(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let id = create_app(&app, &inv, cash_flow(&inv)).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let fav = app
        .call(
            Method::PUT,
            &format!("/api/favorites/{id}"),
            None,
            Some(&inv.admin),
        )
        .await;
    assert_eq!(fav.status, StatusCode::NO_CONTENT, "{}", fav.text);
    let ws = app.get("/api/workspace", Some(&inv.admin)).await;
    assert_eq!(ws.body["favorites"], json!([id]));

    let del = app
        .call(
            Method::DELETE,
            &format!("/api/apps/{id}"),
            None,
            Some(&inv.admin),
        )
        .await;
    assert_eq!(del.status, StatusCode::NO_CONTENT, "{}", del.text);
    let ws = app.get("/api/workspace", Some(&inv.admin)).await;
    assert_eq!(ws.body["apps"], json!([]));
    assert_eq!(ws.body["favorites"], json!([]));
    let got = app.get(&format!("/api/apps/{id}"), Some(&inv.admin)).await;
    assert_eq!(got.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn apps_reorder_within_their_project(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let a = create_app(&app, &inv, cash_flow(&inv)).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut second = cash_flow(&inv);
    second["name"] = json!("Second");
    let b = create_app(&app, &inv, second).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = app
        .call(
            Method::POST,
            &format!("/api/apps/{b}/move"),
            Some(json!({ "before": a })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.text);
    let ws = app.get("/api/workspace", Some(&inv.admin)).await;
    let names: Vec<&str> = ws.body["apps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Second", "Cash flow"]);
}

async fn save(app: &TestApp, inv: &Invoices, id: &str, source: &str, base: i64) -> TestResponse {
    app.call(
        Method::POST,
        &format!("/api/apps/{id}/versions"),
        Some(json!({ "source": source, "lang": "js", "baseVersion": base })),
        Some(&inv.admin),
    )
    .await
}

#[sqlx::test]
async fn saving_makes_a_new_version_and_stale_saves_conflict(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let id = create_app(&app, &inv, cash_flow(&inv)).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let v2 = format!("{}// v2\n", source(&inv));
    let res = save(&app, &inv, &id, &v2, 1).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["currentVersion"], 2);
    assert_eq!(res.body["source"], v2);

    let res = save(&app, &inv, &id, &v2, 1).await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.text);
    assert_eq!(res.code(), "version_conflict");

    let res = save(&app, &inv, &id, "export default 1;", 2).await;
    assert_eq!(res.code(), "app_check_failed");
    let got = app.get(&format!("/api/apps/{id}"), Some(&inv.admin)).await;
    assert_eq!(got.body["currentVersion"], 2);
}

#[sqlx::test]
async fn versions_list_newest_first_and_restore_copies_into_a_new_one(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let id = create_app(&app, &inv, cash_flow(&inv)).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let v2 = format!("{}// v2\n", source(&inv));
    assert_eq!(save(&app, &inv, &id, &v2, 1).await.status, StatusCode::OK);

    let list = app
        .get(&format!("/api/apps/{id}/versions"), Some(&inv.member))
        .await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.text);
    let versions: Vec<i64> = list
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["version"].as_i64().unwrap())
        .collect();
    assert_eq!(versions, [2, 1]);
    assert_eq!(list.body[0]["via"], "ui");
    assert_eq!(list.body[0]["createdBy"], inv.admin_id);
    assert!(list.body[0].get("source").is_none());

    let one = app
        .get(&format!("/api/apps/{id}/versions/1"), Some(&inv.member))
        .await;
    assert_eq!(one.body["source"], source(&inv));

    let res = app
        .call(
            Method::POST,
            &format!("/api/apps/{id}/versions/1/restore"),
            Some(json!({ "baseVersion": 2 })),
            Some(&inv.member),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["currentVersion"], 3);
    assert_eq!(res.body["source"], source(&inv));
    let list = app
        .get(&format!("/api/apps/{id}/versions"), Some(&inv.member))
        .await;
    assert_eq!(list.body[0]["restoredFrom"], 1);
    assert_eq!(list.body[0]["createdBy"], inv.member_id);
}

#[sqlx::test]
async fn the_check_endpoint_reports_without_saving(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let project = project_of(&app, &inv).await;
    let res = app
        .call(
            Method::POST,
            "/api/apps/check",
            Some(json!({
                "source": format!("export default function m(r, t) {{ t.table('{}'); }}", inv.clients),
                "lang": "js",
                "projectId": project,
                "access": { (inv.table.clone()): { "level": "read", "fields": [] } },
            })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["ok"], false);
    assert_eq!(res.body["errors"].as_array().unwrap().len(), 1);

    let id = create_app(&app, &inv, cash_flow(&inv)).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = app
        .call(
            Method::POST,
            "/api/apps/check",
            Some(json!({ "source": source(&inv), "lang": "js", "appId": id })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.body["ok"], true, "{}", res.text);
    let list = app
        .get(&format!("/api/apps/{id}/versions"), Some(&inv.admin))
        .await;
    assert_eq!(list.body.as_array().unwrap().len(), 1);
}

#[sqlx::test]
async fn sources_over_512_kb_are_too_large(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let id = create_app(&app, &inv, cash_flow(&inv)).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let big = format!("{}//{}\n", source(&inv), "x".repeat(512 * 1024));
    let res = save(&app, &inv, &id, &big, 1).await;
    assert_eq!(res.status, StatusCode::PAYLOAD_TOO_LARGE, "{}", res.text);
}

#[sqlx::test]
async fn an_app_takes_an_icon_and_can_drop_it(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let mut body = cash_flow(&inv);
    body["icon"] = json!({ "kind": "icon", "name": "chart" });
    let res = create_app(&app, &inv, body).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["icon"], json!({ "kind": "icon", "name": "chart" }));
    let id = res.body["id"].as_str().unwrap().to_owned();

    let ws = app.get("/api/workspace", Some(&inv.admin)).await;
    assert_eq!(ws.body["apps"][0]["icon"]["name"], "chart");

    let patch = |body: Value| {
        let (app, inv, id) = (&app, &inv, &id);
        async move {
            app.call(
                Method::PATCH,
                &format!("/api/apps/{id}"),
                Some(body),
                Some(&inv.admin),
            )
            .await
        }
    };
    let res = patch(json!({ "icon": { "kind": "emoji", "value": "📈" } })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["icon"]["value"], "📈");
    let res = patch(json!({ "name": "Cash" })).await;
    assert_eq!(res.body["icon"]["value"], "📈");
    let res = patch(json!({ "icon": { "kind": "glyph", "bits": "111010010" } })).await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
    assert_eq!(res.body["error"]["path"], "icon");
    let res = patch(json!({ "icon": { "kind": "emoji", "value": "x" } })).await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
    let res = patch(json!({ "icon": null })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["icon"], Value::Null);
}
