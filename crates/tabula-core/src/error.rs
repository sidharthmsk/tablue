use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::request_id;

pub type ApiResult<T> = Result<T, ApiError>;

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub path: Option<String>,
    /// Extra structured data for the client, such as a check report.
    pub details: Option<serde_json::Value>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            path: None,
            details: None,
        }
    }

    pub fn at(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_request", message)
    }

    pub fn invalid_value(path: &str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_value", message).at(path)
    }

    /// A filter, sort or other query part that doesn't fit the table.
    pub fn invalid_query(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_query", message).at(path)
    }

    pub fn unauthenticated(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "unauthenticated", message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "forbidden", message)
    }

    /// An app asking for something outside its grants, or a non-record endpoint.
    pub fn app_forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "app_forbidden", message)
    }

    /// A missing, expired or someone else's app session token.
    pub fn app_session_expired() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "app_session_expired",
            "This app's session has ended. Reload the app.",
        )
    }

    /// A second workspace app; there is only one Home app.
    pub fn home_app_exists() -> Self {
        Self::new(
            StatusCode::CONFLICT,
            "home_app_exists",
            "This workspace already has a Home app.",
        )
    }

    /// A save based on a version that is no longer current.
    pub fn version_conflict() -> Self {
        Self::new(
            StatusCode::CONFLICT,
            "version_conflict",
            "Someone saved a newer version of this app. Load it and try again.",
        )
    }

    /// An app that failed its upload check; `details` holds the report.
    pub fn check_failed(report: &crate::apps::CheckReport) -> Self {
        let mut err = Self::new(
            StatusCode::BAD_REQUEST,
            "app_check_failed",
            report
                .errors
                .first()
                .map_or("The app didn't pass its check".to_owned(), |e| {
                    format!("Line {}: {}", e.line, e.message)
                }),
        );
        err.details = serde_json::to_value(report).ok();
        err
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", message)
    }

    /// A field deleted by someone else; the client refetches the schema.
    pub fn field_not_found() -> Self {
        Self::new(
            StatusCode::NOT_FOUND,
            "field_not_found",
            "That field no longer exists. Reload to see the latest fields.",
        )
    }

    pub fn name_taken(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, "name_taken", message)
    }

    /// More than 1,000 records, or a body over the size limit.
    pub fn too_large(message: impl Into<String>) -> Self {
        Self::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large", message)
    }

    pub fn rate_limited() -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "Too many attempts. Try again in a few minutes.",
        )
    }

    pub fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "Something went wrong",
        )
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(err: sqlx::Error) -> Self {
        if let Some(db) = err.as_database_error() {
            match db.code().as_deref() {
                Some("57014") => {
                    return Self::new(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "query_timeout",
                        "The query took too long. Try narrowing the filter.",
                    );
                }
                // 55P03 lock_timeout, 40P01 deadlock_detected: a lock wait
                // Postgres aborted. The client retries.
                Some("55P03" | "40P01") => {
                    return Self::new(
                        StatusCode::CONFLICT,
                        "table_busy",
                        "The table is busy. Try again in a moment.",
                    );
                }
                _ => {}
            }
        }
        tracing::error!(error = %err, "database error");
        Self::internal()
    }
}

pub fn is_unique_violation(err: &sqlx::Error, constraint: &str) -> bool {
    err.as_database_error().is_some_and(|db| {
        db.code().as_deref() == Some("23505") && db.constraint() == Some(constraint)
    })
}

/// For `map_err`: a unique violation on `constraint` becomes `name_taken` at
/// `name`; anything else goes through the usual mapping.
pub fn name_taken_on(
    constraint: &'static str,
    message: &'static str,
) -> impl FnOnce(sqlx::Error) -> ApiError {
    move |err| {
        if is_unique_violation(&err, constraint) {
            ApiError::name_taken(message).at("name")
        } else {
            err.into()
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut error = json!({
            "code": self.code,
            "message": self.message,
            "requestId": request_id::current(),
        });
        if let Some(path) = self.path {
            error["path"] = path.into();
        }
        if let Some(details) = self.details {
            error["details"] = details;
        }
        (self.status, Json(json!({ "error": error }))).into_response()
    }
}
