use crate::{AgentStore, agents::Agent};
use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Path, Request, State, rejection::PathRejection},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use http_body_util::LengthLimitError;
use serde::Serialize;
use std::error::Error as _;

const REQUEST_BODY_LIMIT: usize = 512 * 1024;

pub fn router(agents: AgentStore) -> Router {
    Router::new()
        .route("/api/v1/agents", get(list))
        .route("/api/v1/agents/{id}", get(detail))
        .fallback(|| async {
            ApiError::new(StatusCode::NOT_FOUND, "invalid_request", "unknown endpoint")
        })
        .method_not_allowed_fallback(|| async {
            ApiError::new(
                StatusCode::METHOD_NOT_ALLOWED,
                "invalid_request",
                "method not allowed",
            )
        })
        .with_state(agents)
        .layer(middleware::from_fn(check_request_body))
}

async fn list(State(agents): State<AgentStore>) -> Json<Vec<Agent>> {
    Json(agents.lock().list())
}

async fn detail(
    State(agents): State<AgentStore>,
    id: Result<Path<String>, PathRejection>,
) -> Result<Json<Agent>, ApiError> {
    let Path(id) = id.map_err(|error| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            error.body_text(),
        )
    })?;
    agents.lock().get(&id).map(Json).ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "agent_not_found",
            format!("Agent {id:?} was not found"),
        )
    })
}

async fn check_request_body(request: Request, next: Next) -> Result<Response, ApiError> {
    if request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|length| length.to_str().ok()?.parse::<u64>().ok())
        .is_some_and(|length| length > REQUEST_BODY_LIMIT as u64)
    {
        return Err(ApiError::request_too_large());
    }
    let (parts, body) = request.into_parts();
    let body = to_bytes(body, REQUEST_BODY_LIMIT).await.map_err(|error| {
        if error
            .source()
            .is_some_and(|source| source.is::<LengthLimitError>())
        {
            ApiError::request_too_large()
        } else {
            ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "could not read request body",
            )
        }
    })?;
    Ok(next.run(Request::from_parts(parts, body.into())).await)
}

#[derive(Serialize)]
struct ErrorEnvelope {
    error: ErrorDetail,
}

#[derive(Serialize)]
struct ErrorDetail {
    code: &'static str,
    message: String,
}

struct ApiError {
    status: StatusCode,
    detail: ErrorDetail,
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            detail: ErrorDetail {
                code,
                message: message.into(),
            },
        }
    }

    fn request_too_large() -> Self {
        Self::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "request_too_large",
            "request body exceeds 512 KiB",
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(ErrorEnvelope { error: self.detail })).into_response()
    }
}
