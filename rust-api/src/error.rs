use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    body: Value,
}

impl ApiError {
    /// Laravel-style API error envelope: `{"errors":[{code,status,detail,meta}]}`.
    pub fn api(status: StatusCode, code: &str, detail: impl Into<String>) -> Self {
        Self {
            status,
            body: json!({
                "errors": [{
                    "code": code,
                    "status": status.as_u16().to_string(),
                    "detail": detail.into(),
                    "meta": {},
                }]
            }),
        }
    }

    /// Plain `{"message": "..."}` response used by Laravel's HTTP exceptions.
    pub fn message(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            body: json!({ "message": message.into() }),
        }
    }

    pub fn unauthenticated() -> Self {
        Self::api(
            StatusCode::UNAUTHORIZED,
            "AuthenticationException",
            "Unauthenticated.",
        )
    }

    /// Symfony `AccessDeniedHttpException` (middleware-level denials).
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::api(
            StatusCode::FORBIDDEN,
            "AccessDeniedHttpException",
            message,
        )
    }

    /// Laravel `AuthorizationException` (controller-level `authorize()` failures).
    pub fn unauthorized_action() -> Self {
        // Laravel converts AuthorizationException to AccessDeniedHttpException before rendering.
        Self::api(
            StatusCode::FORBIDDEN,
            "AccessDeniedHttpException",
            "This action is unauthorized.",
        )
    }

    pub fn not_found(_detail: impl Into<String>) -> Self {
        // Laravel converts ModelNotFoundException to NotFoundHttpException and keeps this detail.
        Self::api(
            StatusCode::NOT_FOUND,
            "NotFoundHttpException",
            "The requested resource could not be found on the server.",
        )
    }

    pub fn validation_errors(errors: Vec<Value>) -> Self {
        Self {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            body: json!({ "errors": errors }),
        }
    }

    pub fn validation(detail: impl Into<String>) -> Self {
        Self::api(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ValidationException",
            detail,
        )
    }

    pub fn bad_request(detail: impl Into<String>) -> Self {
        Self::api(StatusCode::BAD_REQUEST, "BadRequestHttpException", detail)
    }

    pub fn bad_gateway(detail: impl Into<String>) -> Self {
        Self::api(StatusCode::BAD_GATEWAY, "HttpException", detail)
    }

    pub fn conflict(detail: impl Into<String>) -> Self {
        Self::api(StatusCode::CONFLICT, "DisplayException", detail)
    }

    pub fn internal(error: impl std::fmt::Display) -> Self {
        tracing::error!(error = %error, "internal error");
        Self::api(
            StatusCode::INTERNAL_SERVER_ERROR,
            "InternalServerError",
            "An internal server error occurred.",
        )
    }
}

impl From<crate::db::DbError> for ApiError {
    fn from(error: crate::db::DbError) -> Self {
        Self::internal(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(self.body)).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
