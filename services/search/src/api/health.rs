
//! Public health check: 503 while the index is empty, so it is not sent traffic.

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use super::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Body {
    status: &'static str,
    indexed_documents: usize,
}

pub async fn handler(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let indexed_documents = state.engine.document_count();
    let (code, status) = if indexed_documents > 0 {
        (StatusCode::OK, "UP")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "OUT_OF_SERVICE")
    };
    (
        code,
        Json(Body {
            status,
            indexed_documents,
        }),
    )
        .into_response()
}
