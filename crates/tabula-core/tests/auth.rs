mod common;

use axum::http::{Method, StatusCode};
use common::TestApp;
use serde_json::json;
use sqlx::PgPool;

#[sqlx::test]
async fn setup_creates_an_admin_and_logs_them_in(pool: PgPool) {
    let app = TestApp::new(pool);
    let res = app
        .call(
            Method::POST,
            "/api/setup",
            Some(json!({ "name": "Ada Lovelace", "email": "Ada@Example.com", "password": "correct horse" })),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["role"], "admin");
    assert_eq!(res.body["initials"], "AL");
    assert_eq!(res.body["active"], true);
    assert!(res.body["id"].as_str().unwrap().starts_with("usr_"));

    let set_cookie = res.set_cookie().unwrap();
    assert!(set_cookie.contains("HttpOnly"), "{set_cookie}");
    assert!(set_cookie.contains("SameSite=Lax"), "{set_cookie}");
    assert!(set_cookie.contains("Path=/"), "{set_cookie}");
    assert!(!set_cookie.contains("Secure"), "{set_cookie}");

    let me = app.get("/api/me", res.session_cookie().as_deref()).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body["id"], res.body["id"]);
}

#[sqlx::test]
async fn concurrent_setups_create_exactly_one_admin(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let body =
        |email: &str| Some(json!({ "name": "X", "email": email, "password": "correct horse" }));
    let (a, b) = tokio::join!(
        app.call(Method::POST, "/api/setup", body("a@example.com"), None),
        app.call(Method::POST, "/api/setup", body("b@example.com"), None),
    );
    let mut statuses = [a.status.as_u16(), b.status.as_u16()];
    statuses.sort();
    assert_eq!(statuses, [200, 403]);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM tabula.users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[sqlx::test]
async fn login_checks_the_password(pool: PgPool) {
    let app = TestApp::new(pool);
    app.setup_admin().await;

    let ok = app.login("ADA@example.com", TestApp::ADMIN_PASSWORD).await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.text);
    assert!(ok.session_cookie().is_some());

    let wrong = app.login(TestApp::ADMIN_EMAIL, "wrong password").await;
    let unknown = app.login("nobody@example.com", "wrong password").await;
    for res in [wrong, unknown] {
        assert_eq!(res.status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            res.body["error"]["message"],
            "Email or password is incorrect"
        );
        assert!(res.session_cookie().is_none());
    }
}

#[sqlx::test]
async fn login_is_rate_limited_per_email(pool: PgPool) {
    let app = TestApp::new(pool);
    app.setup_admin().await;
    for _ in 0..10 {
        assert_eq!(
            app.login(TestApp::ADMIN_EMAIL, "wrong password")
                .await
                .status,
            StatusCode::UNAUTHORIZED
        );
    }
    let res = app
        .login(TestApp::ADMIN_EMAIL, TestApp::ADMIN_PASSWORD)
        .await;
    assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(res.code(), "rate_limited");
}

#[sqlx::test]
async fn logout_ends_the_session(pool: PgPool) {
    let app = TestApp::new(pool);
    let cookie = app.setup_admin().await;
    let res = app
        .call(Method::POST, "/api/auth/logout", None, Some(&cookie))
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    assert!(res.set_cookie().unwrap().contains("Max-Age=0"));
    assert_eq!(
        app.get("/api/me", Some(&cookie)).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test]
async fn sessions_expire_after_30_idle_days(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let cookie = app.setup_admin().await;
    sqlx::query("UPDATE tabula.sessions SET last_seen_at = now() - interval '31 days'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        app.get("/api/me", Some(&cookie)).await.status,
        StatusCode::UNAUTHORIZED
    );
}
