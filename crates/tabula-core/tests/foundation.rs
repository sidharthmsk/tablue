mod common;

use axum::http::{StatusCode, header};
use common::TestApp;
use sqlx::PgPool;

#[sqlx::test]
async fn unknown_api_path_is_a_json_404_with_request_id(pool: PgPool) {
    let app = TestApp::new(pool);
    let res = app.get("/api/nope", None).await;

    assert_eq!(res.status, StatusCode::NOT_FOUND);
    assert_eq!(res.code(), "not_found");
    let request_id = res.body["error"]["requestId"].as_str().unwrap();
    assert!(
        request_id.starts_with("req_") && request_id.len() == 16,
        "{request_id}"
    );
    assert_eq!(res.headers["x-request-id"], request_id);
}

#[sqlx::test]
async fn writes_without_json_content_type_are_rejected(pool: PgPool) {
    use axum::{body::Body, http::Request};

    let app = TestApp::new(pool);
    let req = Request::post("/api/auth/login")
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from("email=a"))
        .unwrap();
    let res = app.send(req).await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST);
    assert_eq!(res.code(), "invalid_request");

    let req = Request::post("/api/nope").body(Body::empty()).unwrap();
    assert_eq!(app.send(req).await.code(), "invalid_request");

    // JSON writes pass through to routing.
    let res = app
        .call(axum::http::Method::POST, "/api/nope", None, None)
        .await;
    assert_eq!(res.code(), "not_found");
}
