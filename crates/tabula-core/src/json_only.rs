use axum::{
    extract::Request,
    http::{Method, header},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::error::ApiError;

/// Every request that can change data must be JSON. An HTML form on another
/// site can't send `application/json`, so together with `SameSite=Lax` this
/// blocks cross-site requests.
pub async fn middleware(req: Request, next: Next) -> Response {
    let reads = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    let json = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    // Uploads are raw bytes. They need a custom header instead, which a
    // cross-site form can't send either.
    let upload = req.method() == Method::POST
        && req.uri().path() == "/api/files"
        && req.headers().contains_key(crate::api::files::NAME_HEADER);
    if !reads && !json && !upload {
        return ApiError::invalid_request(
            "Requests that change data must use Content-Type: application/json",
        )
        .into_response();
    }
    next.run(req).await
}
