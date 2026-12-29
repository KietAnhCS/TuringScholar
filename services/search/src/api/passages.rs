//! The parts of articles that best answer a question, for the AI assistant.

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;

use super::AppState;
use super::error::{blocking, error_response, int_param};
use crate::text::is_java_blank;

const PATH: &str = "/api/passages";
const MAX_LIMIT: i32 = 20;
const DEFAULT_LIMIT: i32 = 5;

pub async fn handler(State(state): State<AppState>, Query(params): Query<HashMap<String, String>>) -> Response {
    let (Some(q), Some(limit)) = (
        params.get("q").filter(|q| !is_java_blank(q)).cloned(),
        int_param(&params, "limit", DEFAULT_LIMIT),
    ) else {
        return error_response(StatusCode::BAD_REQUEST, PATH);
    };
    let limit = limit.clamp(1, MAX_LIMIT) as usize;
    blocking(PATH, move || state.engine.passages(&q, limit)).await
}
