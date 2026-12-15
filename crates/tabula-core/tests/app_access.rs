mod common;

use axum::{
    Json, Router,
    http::{Method, StatusCode},
    routing::{any, post},
};
use common::{Invoices, TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;

struct Granted {
    id: String,
    token: String,
}

/// An app with write access to Invoices' status and client fields (plus the
/// primary), and nothing on Clients unless `clients` is set. Returns it with
/// an app session for the admin.
async fn granted(app: &TestApp, inv: &Invoices, clients: bool) -> Granted {
    let ws = app.get("/api/workspace", Some(&inv.admin)).await;
    let project = ws.body["projects"][0]["id"].as_str().unwrap().to_owned();
    let mut access = json!({
        (inv.table.clone()): { "level": "write", "fields": [inv.f("status"), inv.f("client")] },
    });
    if clients {
        access[&inv.clients] = json!({ "level": "read", "fields": [] });
    }
    let mut src = format!(
        "export default function m(r, t) {{ t.table('{}'); '{}'; '{}'; }}",
        inv.table,
        inv.f("status"),
        inv.f("client")
    );
    if clients {
        src = format!("{src}\n'{}';", inv.clients);
    }
    let res = app
        .call(
            Method::POST,
            &format!("/api/projects/{project}/apps"),
            Some(json!({ "name": "Board", "access": access, "source": src, "lang": "js" })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let id = res.body["id"].as_str().unwrap().to_owned();
    let res = app
        .call(
            Method::POST,
            &format!("/api/apps/{id}/session"),
            None,
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["version"], 1);
    Granted {
        id,
        token: res.body["token"].as_str().unwrap().to_owned(),
    }
}

async fn as_app(
    app: &TestApp,
    cookie: &str,
    token: &str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> TestResponse {
    app.call_with(method, path, body, Some(cookie), &[("X-Tabula-App", token)])
        .await
}

#[sqlx::test]
async fn queries_return_only_granted_fields_and_titles(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let g = granted(&app, &inv, false).await;
    let path = format!("/api/tables/{}/records/query", inv.table);
    let res = as_app(
        &app,
        &inv.admin,
        &g.token,
        Method::POST,
        &path,
        Some(json!({ "sort": [{ "field": inv.f("name"), "dir": "asc" }] })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let fields = res.body["records"][0]["fields"].as_object().unwrap();
    let mut keys: Vec<&str> = fields.keys().map(String::as_str).collect();
    keys.sort();
    let mut want = vec![inv.f("name"), inv.f("status"), inv.f("client")];
    want.sort();
    assert_eq!(keys, want);
    assert_eq!(
        res.body["titles"]["rec_c1"],
        Value::Null,
        "Clients isn't granted"
    );

    let g2 = granted(&app, &inv, true).await;
    let res = as_app(
        &app,
        &inv.admin,
        &g2.token,
        Method::POST,
        &path,
        Some(json!({})),
    )
    .await;
    assert_eq!(res.body["titles"]["rec_c1"], "Kestrel Labs");
}

#[sqlx::test]
async fn ungranted_fields_look_like_missing_fields(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let g = granted(&app, &inv, false).await;
    let t = &inv.table;
    let amount = inv.f("amount");
    for (path, body) in [
        (
            format!("/api/tables/{t}/records/query"),
            json!({ "where": { (amount): { "gt": 1 } } }),
        ),
        (
            format!("/api/tables/{t}/records/query"),
            json!({ "sort": [{ "field": amount, "dir": "asc" }] }),
        ),
        (
            format!("/api/tables/{t}/records/query"),
            json!({ "fields": [amount] }),
        ),
        (
            format!("/api/tables/{t}/records/groups"),
            json!({ "field": amount }),
        ),
        (
            format!("/api/tables/{t}/records/aggregate"),
            json!({ "items": [{ "field": amount, "fn": "sum" }] }),
        ),
    ] {
        let res = as_app(
            &app,
            &inv.admin,
            &g.token,
            Method::POST,
            &path,
            Some(body.clone()),
        )
        .await;
        assert_eq!(
            res.status,
            StatusCode::NOT_FOUND,
            "{path} {body}: {}",
            res.text
        );
        assert_eq!(res.code(), "field_not_found");
    }
    let res = as_app(
        &app,
        &inv.admin,
        &g.token,
        Method::POST,
        &format!("/api/tables/{t}/records"),
        Some(json!({ "records": [{ "fields": { (amount): 5 } }] })),
    )
    .await;
    assert_eq!(res.code(), "field_not_found", "{}", res.text);
}

#[sqlx::test]
async fn search_only_looks_at_granted_fields(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let path = format!("/api/tables/{}/records/query", inv.table);
    let all = app
        .query(&inv.admin, &inv.table, json!({ "search": "rush" }))
        .await;
    assert_eq!(
        all.body["total"], 2,
        "notes match for the workspace: {}",
        all.text
    );
    let g = granted(&app, &inv, false).await;
    let res = as_app(
        &app,
        &inv.admin,
        &g.token,
        Method::POST,
        &path,
        Some(json!({ "search": "rush" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(
        res.body["total"], 0,
        "notes aren't granted, and the cached total isn't reused"
    );
    assert_eq!(res.body["records"], json!([]));
}

async fn meili_search() -> Json<Value> {
    Json(json!({ "hits": [{ "recordId": "rec_1" }] }))
}

#[sqlx::test]
async fn meilisearch_view_search_cannot_probe_ungranted_fields(pool: PgPool) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new()
        .route("/indexes/{index}/search", post(meili_search))
        .fallback(any(|| async { Json(json!({})) }));
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let state = tabula_core::AppState::new(
        pool.clone(),
        tabula_core::AuthMode::Accounts {
            secure_cookies: false,
        },
        false,
    )
    .with_meili(Some(tabula_core::Meili {
        url,
        key: None,
        index: "tabula".into(),
    }));
    let app = TestApp::with_state(pool, state);
    let inv = app.invoices().await;
    app.sql("INSERT INTO tabula.settings (key, value) VALUES ('search', '{\"backend\":\"meilisearch\",\"meili\":null}') ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value").await;
    app.hub.publish(tabula_core::ChangeEvent::Workspace);
    for _ in 0..100 {
        if app.get("/api/workspace", Some(&inv.admin)).await.body["search"] == "meilisearch" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    let g = granted(&app, &inv, false).await;
    let res = as_app(
        &app,
        &inv.admin,
        &g.token,
        Method::POST,
        &format!("/api/tables/{}/records/query", inv.table),
        Some(json!({ "search": "rush" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(
        res.body["total"], 0,
        "ungranted notes leaked through Meilisearch: {}",
        res.text
    );
    assert_eq!(res.body["records"], json!([]));
    assert!(res.body.get("searchSnippets").is_none(), "{}", res.text);
}

#[sqlx::test]
async fn writes_need_write_access(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let g = granted(&app, &inv, true).await;
    let res = as_app(
        &app,
        &inv.admin,
        &g.token,
        Method::PATCH,
        &format!("/api/tables/{}/records", inv.table),
        Some(json!({ "records": [{ "id": "rec_2", "fields": { (inv.f("status")): "Paid" } }] })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["records"][0]["fields"][inv.f("status")], "Paid");
    assert!(
        res.body["records"][0]["fields"]
            .get(inv.f("amount"))
            .is_none()
    );

    let res = as_app(
        &app,
        &inv.admin,
        &g.token,
        Method::DELETE,
        &format!("/api/tables/{}/records", inv.clients),
        Some(json!({ "ids": ["rec_c1"] })),
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.text);
    assert_eq!(res.code(), "app_forbidden");
}

#[sqlx::test]
async fn ungranted_tables_and_other_endpoints_are_forbidden(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let g = granted(&app, &inv, false).await;
    let res = as_app(
        &app,
        &inv.admin,
        &g.token,
        Method::POST,
        &format!("/api/tables/{}/records/query", inv.clients),
        Some(json!({})),
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.text);
    assert_eq!(res.code(), "app_forbidden");
    let res = as_app(
        &app,
        &inv.admin,
        &g.token,
        Method::GET,
        &format!("/api/tables/{}/records/rec_c1", inv.clients),
        None,
    )
    .await;
    assert_eq!(res.code(), "app_forbidden");
    for (method, path) in [
        (Method::GET, "/api/workspace".to_owned()),
        (Method::GET, format!("/api/tables/{}", inv.table)),
        (Method::GET, format!("/api/apps/{}", g.id)),
        (Method::POST, format!("/api/apps/{}/session", g.id)),
    ] {
        let res = as_app(&app, &inv.admin, &g.token, method, &path, None).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{path}: {}", res.text);
        assert_eq!(res.code(), "app_forbidden");
    }
}

#[sqlx::test]
async fn tokens_belong_to_one_user_and_expire(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let g = granted(&app, &inv, false).await;
    let path = format!("/api/tables/{}/records/query", inv.table);

    let res = as_app(
        &app,
        &inv.member,
        &g.token,
        Method::POST,
        &path,
        Some(json!({})),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.text);
    assert_eq!(res.code(), "app_session_expired");

    let res = as_app(
        &app,
        &inv.admin,
        "not-a-token",
        Method::POST,
        &path,
        Some(json!({})),
    )
    .await;
    assert_eq!(res.code(), "app_session_expired");

    app.sql("UPDATE tabula.app_sessions SET expires_at = now() - interval '1 minute'")
        .await;
    let res = as_app(
        &app,
        &inv.admin,
        &g.token,
        Method::POST,
        &path,
        Some(json!({})),
    )
    .await;
    assert_eq!(res.code(), "app_session_expired");
}

#[sqlx::test]
async fn deactivated_users_lose_their_app_sessions(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let ws = app.get("/api/workspace", Some(&inv.member)).await;
    let project = ws.body["projects"][0]["id"].as_str().unwrap().to_owned();
    let src = format!(
        "export default function m(r, t) {{ t.table('{}'); }}",
        inv.table
    );
    let res = app.call(
        Method::POST, &format!("/api/projects/{project}/apps"),
        Some(json!({ "name": "Mine", "access": { (inv.table.clone()): { "level": "read", "fields": [] } }, "source": src, "lang": "js" })),
        Some(&inv.member),
    ).await;
    let id = res.body["id"].as_str().unwrap().to_owned();
    let token = app
        .call(
            Method::POST,
            &format!("/api/apps/{id}/session"),
            None,
            Some(&inv.member),
        )
        .await
        .body["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let off = app
        .call(
            Method::PATCH,
            &format!("/api/users/{}", inv.member_id),
            Some(json!({ "active": false })),
            Some(&inv.admin),
        )
        .await;
    assert!(off.status.is_success(), "{}", off.text);
    let res = as_app(
        &app,
        &inv.member,
        &token,
        Method::POST,
        &format!("/api/tables/{}/records/query", inv.table),
        Some(json!({})),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.text);
}

#[sqlx::test]
async fn narrowed_grants_apply_to_open_sessions(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let g = granted(&app, &inv, false).await;
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/apps/{}", g.id),
            Some(json!({ "access": { (inv.table.clone()): { "level": "read", "fields": [] } } })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let res = as_app(
        &app,
        &inv.admin,
        &g.token,
        Method::PATCH,
        &format!("/api/tables/{}/records", inv.table),
        Some(json!({ "records": [{ "id": "rec_2", "fields": { (inv.f("status")): "Paid" } }] })),
    )
    .await;
    assert_eq!(res.code(), "app_forbidden", "{}", res.text);
    let res = as_app(
        &app,
        &inv.admin,
        &g.token,
        Method::POST,
        &format!("/api/tables/{}/records/query", inv.table),
        Some(json!({ "fields": [inv.f("status")] })),
    )
    .await;
    assert_eq!(res.code(), "field_not_found", "{}", res.text);
}

#[sqlx::test]
async fn requests_without_the_header_are_unchanged(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    granted(&app, &inv, false).await;
    let res = app
        .query(
            &inv.admin,
            &inv.table,
            json!({ "fields": [inv.f("amount")] }),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
}

#[sqlx::test]
async fn a_new_record_gets_defaults_for_fields_the_app_cannot_see(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    // A default on a field the app's grant leaves out.
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{}", inv.f("issued")),
            Some(json!({ "options": { "defaultValue": "2025-05-01" } })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);

    let ws = app.get("/api/workspace", Some(&inv.admin)).await;
    let project = ws.body["projects"][0]["id"].as_str().unwrap().to_owned();
    let access = json!({
        (inv.table.clone()): { "level": "write", "fields": [inv.f("notes")] },
    });
    let src = format!(
        "export default function m(r, t) {{ t.table('{}'); '{}'; }}",
        inv.table,
        inv.f("notes")
    );
    let res = app
        .call(
            Method::POST,
            &format!("/api/projects/{project}/apps"),
            Some(json!({ "name": "Notes", "access": access, "source": src, "lang": "js" })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let id = res.body["id"].as_str().unwrap().to_owned();
    let res = app
        .call(
            Method::POST,
            &format!("/api/apps/{id}/session"),
            None,
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let token = res.body["token"].as_str().unwrap().to_owned();

    let res = as_app(
        &app,
        &inv.admin,
        &token,
        Method::POST,
        &format!("/api/tables/{}/records", inv.table),
        Some(json!({ "records": [{ "fields": {} }] })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(
        res.body["records"][0]["fields"].get(inv.f("issued")),
        None,
        "the app still can't read the field"
    );
    let created = res.body["records"][0]["id"].as_str().unwrap();
    let q = app.qualified(&inv.table).await;
    assert_eq!(
        app.strings(&format!(
            "SELECT issued::text FROM {q} WHERE _id = '{created}'"
        ))
        .await,
        [Some("2025-05-01".to_owned())],
        "the row was written with the hidden field's default"
    );
}
