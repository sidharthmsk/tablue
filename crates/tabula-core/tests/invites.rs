mod common;

use axum::http::{Method, StatusCode};
use common::{MEMBER_PASSWORD, TestApp, token_of};
use serde_json::json;
use sqlx::PgPool;

async fn create_invite(app: &TestApp, admin: &str, email: &str) -> String {
    let res = app
        .call(
            Method::POST,
            "/api/invites",
            Some(json!({ "email": email, "role": "member" })),
            Some(admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body["link"].as_str().unwrap().to_owned()
}

#[sqlx::test]
async fn an_invited_person_can_join_and_log_in(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let link = create_invite(&app, &admin, "grace@example.com").await;
    assert!(link.starts_with("/invite/"));

    let info = app
        .get(&format!("/api/invites/{}", token_of(&link)), None)
        .await;
    assert_eq!(
        info.body,
        json!({ "kind": "invite", "email": "grace@example.com", "name": null })
    );

    let res = app
        .call(
            Method::POST,
            &format!("/api/invites/{}", token_of(&link)),
            Some(json!({ "name": "Grace Hopper", "password": MEMBER_PASSWORD })),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["role"], "member");
    assert_eq!(res.body["email"], "grace@example.com");
    assert_eq!(
        app.get("/api/me", res.session_cookie().as_deref())
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        app.login("grace@example.com", MEMBER_PASSWORD).await.status,
        StatusCode::OK
    );
}

#[sqlx::test]
async fn invite_links_are_single_use(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let link = create_invite(&app, &admin, "grace@example.com").await;
    let path = format!("/api/invites/{}", token_of(&link));
    let body = json!({ "name": "Grace", "password": MEMBER_PASSWORD });
    assert_eq!(
        app.call(Method::POST, &path, Some(body.clone()), None)
            .await
            .status,
        StatusCode::OK
    );

    let again = app.call(Method::POST, &path, Some(body), None).await;
    assert_eq!(again.status, StatusCode::NOT_FOUND);
    assert_eq!(app.get(&path, None).await.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn members_cannot_manage_people(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let (member_id, member) = app.invite_member(&admin, "grace@example.com").await;

    let res = app
        .call(
            Method::POST,
            "/api/invites",
            Some(json!({ "email": "x@example.com", "role": "member" })),
            Some(&member),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/users/{member_id}"),
            Some(json!({ "role": "admin" })),
            Some(&member),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);
    let res = app
        .call(
            Method::POST,
            &format!("/api/users/{member_id}/reset-link"),
            None,
            Some(&member),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);
}

#[sqlx::test]
async fn a_reset_link_sets_a_new_password_and_ends_old_sessions(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let (member_id, old_session) = app.invite_member(&admin, "grace@example.com").await;

    let res = app
        .call(
            Method::POST,
            &format!("/api/users/{member_id}/reset-link"),
            None,
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let path = format!(
        "/api/invites/{}",
        token_of(res.body["link"].as_str().unwrap())
    );

    let info = app.get(&path, None).await;
    assert_eq!(
        info.body,
        json!({ "kind": "reset", "email": "grace@example.com", "name": "Grace Hopper" })
    );

    let res = app
        .call(
            Method::POST,
            &path,
            Some(json!({ "password": "brand new password" })),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["id"], member_id.as_str());
    assert!(res.session_cookie().is_some());

    assert_eq!(
        app.get("/api/me", Some(&old_session)).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.login("grace@example.com", MEMBER_PASSWORD).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.login("grace@example.com", "brand new password")
            .await
            .status,
        StatusCode::OK
    );
}

#[sqlx::test]
async fn deactivating_someone_ends_their_sessions_and_keeps_their_row(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let (member_id, member) = app.invite_member(&admin, "grace@example.com").await;

    let res = app
        .call(
            Method::PATCH,
            &format!("/api/users/{member_id}"),
            Some(json!({ "active": false })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["active"], false);
    assert_eq!(res.body["name"], "Grace Hopper");

    assert_eq!(
        app.get("/api/me", Some(&member)).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.login("grace@example.com", MEMBER_PASSWORD).await.status,
        StatusCode::UNAUTHORIZED
    );

    let res = app
        .call(
            Method::PATCH,
            &format!("/api/users/{member_id}"),
            Some(json!({ "active": true, "role": "admin" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.body["active"], true);
    assert_eq!(res.body["role"], "admin");
    assert_eq!(
        app.login("grace@example.com", MEMBER_PASSWORD).await.status,
        StatusCode::OK
    );
}
