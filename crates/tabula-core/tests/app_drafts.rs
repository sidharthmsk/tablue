mod common;

use axum::http::{Method, StatusCode};
use common::{Invoices, TestApp};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn project(app: &TestApp, inv: &Invoices) -> String {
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

/// A draft with write access to Invoices' status, and its session token.
async fn draft(app: &TestApp, inv: &Invoices) -> (String, String) {
    let project = project(app, inv).await;
    let res = app
        .call(
            Method::POST,
            "/api/apps/drafts",
            Some(json!({
                "projectId": project,
                "access": { (inv.table.clone()): { "level": "write", "fields": [inv.f("status")] } },
                "source": format!("export default function m(r, t) {{ t.table('{}'); '{}'; }}", inv.table, inv.f("status")),
                "lang": "js",
            })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let id = res.body["draftId"].as_str().unwrap().to_owned();
    let res = app
        .call(
            Method::POST,
            &format!("/api/apps/drafts/{id}/session"),
            None,
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["version"], 0);
    (id, res.body["token"].as_str().unwrap().to_owned())
}

#[sqlx::test]
async fn a_draft_with_errors_is_refused(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let project = project(&app, &inv).await;
    let res = app
        .call(
            Method::POST,
            "/api/apps/drafts",
            Some(json!({
                "projectId": project,
                "access": {},
                "source": "export default function m() { fetch('/x'); }",
                "lang": "js",
            })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
    assert_eq!(res.code(), "app_check_failed");
}

#[sqlx::test]
async fn draft_sessions_only_read(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let (_, token) = draft(&app, &inv).await;
    let headers = [("X-Tabula-App", token.as_str())];
    let base = format!("/api/tables/{}/records", inv.table);

    let res = app
        .call_with(
            Method::POST,
            &format!("{base}/query"),
            Some(json!({})),
            Some(&inv.admin),
            &headers,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let id = res.body["records"][0]["id"].as_str().unwrap().to_owned();
    let mut keys: Vec<&str> = res.body["records"][0]["fields"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    let mut want = vec![inv.f("name"), inv.f("status")];
    want.sort();
    assert_eq!(keys, want);

    let update: Value = json!({ "records": [{ "id": id, "fields": { (inv.f("status")): null } }] });
    let res = app
        .call_with(
            Method::PATCH,
            &base,
            Some(update),
            Some(&inv.admin),
            &headers,
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.text);
    assert_eq!(res.code(), "app_forbidden");
}

#[sqlx::test]
async fn the_draft_frame_is_its_makers_only(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let (id, _) = draft(&app, &inv).await;
    let path = format!("/app-frame/draft/{id}?theme=dark");

    let res = app.get(&path, Some(&inv.admin)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert!(res.text.contains("data-theme=\"dark\""));
    assert_eq!(res.headers["cache-control"], "no-store");
    assert!(
        res.headers["content-security-policy"]
            .to_str()
            .unwrap()
            .starts_with("sandbox allow-scripts")
    );

    let res = app.get(&path, Some(&inv.member)).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = app
        .call(
            Method::POST,
            &format!("/api/apps/drafts/{id}/session"),
            None,
            Some(&inv.member),
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn the_prompt_lists_granted_fields_only(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let project = project(&app, &inv).await;
    let res = app
        .call(
            Method::POST,
            "/api/apps/prompt",
            Some(json!({
                "projectId": project,
                "name": "Cash flow",
                "access": { (inv.table.clone()): { "level": "read", "fields": [inv.f("status")] } },
                "task": "Show totals",
                "samples": true,
            })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let prompt = res.body["prompt"].as_str().unwrap();
    let dts = res.body["dts"].as_str().unwrap();
    assert!(prompt.starts_with("# Cash flow, a Tablue app"));
    assert!(prompt.contains(inv.f("status")) && prompt.contains(inv.f("name")));
    assert!(!prompt.contains(inv.f("amount")));
    assert!(prompt.contains("## Sample records"));
    assert!(dts.contains(&format!("{}: ReadHandle<", inv.table)));
    assert!(!dts.contains(&inv.clients));
}
