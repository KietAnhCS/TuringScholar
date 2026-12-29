
use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;

use super::AppState;
use super::error::{blocking, error_response, int_param};
use crate::text::is_java_blank;

const PATH: &str = "/api/suggest";

#[derive(Serialize)]
struct Body {
    suggestions: Vec<String>,
}

pub async fn handler(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let Some(limit) = int_param(&params, "limit", 10) else {
        return error_response(StatusCode::BAD_REQUEST, PATH);
    };
    let limit = if (1..=50).contains(&limit) {
        limit as usize
    } else {
        10
    };
    let prefix = ["q", "prefix"]
        .iter()
        .filter_map(|&k| params.get(k))
        .find(|v| !is_java_blank(v))
        .cloned();
    blocking(PATH, move || Body {
        suggestions: prefix.map_or_else(Vec::new, |p| state.engine.suggest(&p, limit)),
    })
    .await
}
