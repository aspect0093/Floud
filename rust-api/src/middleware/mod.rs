use axum::{
    extract::Request,
    middleware::Next,
    response::Response,
};
use tracing::{info, warn};
use uuid::Uuid;

/// Logs every request with a generated request id and the response status.
pub async fn request_logging_middleware(request: Request, next: Next) -> Result<Response, axum::http::StatusCode> {
    let request_id = Uuid::new_v4().to_string();
    let method = request.method().clone();
    let uri = request.uri().clone();
    info!(request_id = %request_id, method = %method, uri = %uri, "request started");

    let start = std::time::Instant::now();
    let response = next.run(request).await;
    let duration = start.elapsed();
    let status = response.status();

    if status.is_server_error() {
        warn!(request_id = %request_id, status = %status, duration_ms = %duration.as_millis(), "request failed");
    } else {
        info!(request_id = %request_id, status = %status, duration_ms = %duration.as_millis(), "request completed");
    }

    Ok(response)
}
