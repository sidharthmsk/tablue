mod common;

use axum::http::{Method, StatusCode};
use common::{Invoices, TestApp};
use serde_json::json;
use sqlx::PgPool;

/// Creates a one-version app over Invoices and returns its ID.
async fn app_id(app: &TestApp, inv: &Invoices) -> String {
    let ws = app.get("/api/workspace", Some(&inv.admin)).await;
    let project = ws.body["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == inv.table.as_str())
        .unwrap()["projectId"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = app
        .call(
            Method::POST,
            &format!("/api/projects/{project}/apps"),
            Some(json!({
                "name": "Hello",
                "access": { (inv.table.clone()): { "level": "read", "fields": [] } },
                "source": "export default function mount(root) { root.textContent = '</script>'; }\n",
                "lang": "js",
            })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body["id"].as_str().unwrap().to_owned()
}

#[sqlx::test]
async fn the_frame_page_is_sandboxed_and_never_cached(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let id = app_id(&app, &inv).await;
    let res = app
        .call_with(
            Method::GET,
            &format!("/app-frame/{id}/1?theme=dark"),
            None,
            Some(&inv.admin),
            &[("host", "tabula.test:8787")],
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.headers["cache-control"], "no-store");
    assert!(
        res.headers["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    let csp = res.headers["content-security-policy"].to_str().unwrap();
    let nonce = csp
        .split("'nonce-")
        .nth(1)
        .and_then(|s| s.split('\'').next())
        .unwrap();
    let rt = "http://tabula.test:8787/app-runtime/";
    assert_eq!(
        csp,
        format!(
            "sandbox allow-scripts; default-src 'none'; script-src 'nonce-{nonce}' {rt}; \
             style-src {rt} 'unsafe-inline'; font-src {rt}; img-src data: blob:; connect-src 'none'; \
             form-action 'none'; base-uri 'none'; frame-ancestors 'self'"
        )
    );
    assert_eq!(
        res.text.matches(&format!("nonce=\"{nonce}\"")).count(),
        2,
        "{}",
        res.text
    );
    assert!(
        res.text
            .contains("data-theme=\"dark\" style=\"color-scheme: dark\"")
    );
    assert!(res.text.contains("__tabula_start(mount);"));
    assert!(res.text.contains("<\\/script>"), "{}", res.text);
}

#[sqlx::test]
async fn the_frame_needs_a_session_and_an_existing_version(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let id = app_id(&app, &inv).await;
    let res = app.get(&format!("/app-frame/{id}/1"), None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
    let res = app
        .get(&format!("/app-frame/{id}/2"), Some(&inv.admin))
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = app.get("/app-frame/app_nope00/1", Some(&inv.admin)).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn the_frame_origin_comes_from_public_url(pool: PgPool) {
    let state = tabula_core::AppState::new(
        pool.clone(),
        tabula_core::AuthMode::Accounts {
            secure_cookies: false,
        },
        false,
    )
    .with_public_url(Some("https://t.example.com/"));
    let app = TestApp::with_state(pool, state);
    let inv = app.invoices().await;
    let id = app_id(&app, &inv).await;
    let res = app
        .get(&format!("/app-frame/{id}/1?theme=bogus"), Some(&inv.admin))
        .await;
    let csp = res.headers["content-security-policy"].to_str().unwrap();
    assert!(
        csp.contains(" https://t.example.com/app-runtime/;"),
        "{csp}"
    );
    assert!(res.text.contains("data-theme=\"light\""));
}
