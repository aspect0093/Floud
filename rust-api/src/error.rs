use thiserror::Error;

#[derive(Error, Debug)]
pub enum AppError {
    #[error("not found: {0}")]
    NotFound(String),

    #[error("already exists: {0}")]
    AlreadyExists(String),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("unauthorized: {0}")]
    Unauthorized(String),

    #[error("forbidden: {0}")]
    Forbidden(String),

    #[error("database error: {0}")]
    Database(String),

    #[error("mongodb error: {0}")]
    MongoDb(String),

    #[error("redis error: {0}")]
    Redis(String),

    #[error("jwt error: {0}")]
    Jwt(String),

    #[error("internal error: {0}")]
    Internal(String),

    #[error("service unavailable: {0}")]
    ServiceUnavailable(String),
}

impl AppError {
    pub fn status_code(&self) -> axum::http::StatusCode {
        match self {
            AppError::NotFound(_) => axum::http::StatusCode::NOT_FOUND,
            AppError::AlreadyExists(_) => axum::http::StatusCode::CONFLICT,
            AppError::Validation(_) => axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            AppError::Unauthorized(_) => axum::http::StatusCode::UNAUTHORIZED,
            AppError::Forbidden(_) => axum::http::StatusCode::FORBIDDEN,
            AppError::ServiceUnavailable(_) => axum::http::StatusCode::SERVICE_UNAVAILABLE,
            AppError::Database(_)
            | AppError::MongoDb(_)
            | AppError::Redis(_)
            | AppError::Jwt(_)
            | AppError::Internal(_) => axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

/// JSON error body returned to clients, matching the panel's error shape.
#[derive(serde::Serialize)]
pub struct ErrorBody {
    pub error: String,
    pub message: String,
}

impl From<AppError> for axum::response::Response {
    fn from(err: AppError) -> Self {
        let body = ErrorBody {
            error: err.status_code().to_string(),
            message: err.to_string(),
        };
        let mut resp = axum::response::Json(body).into_response();
        *resp.status_mut() = err.status_code();
        resp
    }
}

impl axum::response::IntoResponse for AppError {
    fn into_response(self) -> axum::response::Response {
        self.into() // uses From<AppError> for Response above
    }
}

pub type AppResult<T> = Result<T, AppError>;
