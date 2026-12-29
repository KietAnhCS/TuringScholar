
use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;

use super::AppState;
use super::error::{blocking, bool_param, error_response, int_param};
use crate::service::{Filters, Sort};

const PATH: &str = "/api/search";
const MAX_PAGE: i32 = 1_000;
const MAX_SIZE: i32 = 100;
const DEFAULT_SIZE: i32 = 20;

pub async fn handler(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let (Some(q), Some(page), Some(size), Some(debug)) = (
        params.get("q").cloned(),
        int_param(&params, "page", 1),
        int_param(&params, "size", DEFAULT_SIZE),
        bool_param(&params, "debug", false),
    ) else {
        return error_response(StatusCode::BAD_REQUEST, PATH);
    };
    let (Some(year_from), Some(min_tier), Some(pdf), Some(sort)) = (
        int_param(&params, "yearFrom", 0),
        int_param(&params, "minTier", 0),
        bool_param(&params, "pdf", false),
        Sort::parse(params.get("sort").map_or("", String::as_str)),
    ) else {
        return error_response(StatusCode::BAD_REQUEST, PATH);
    };
    let filters = Filters {
        kind: params.get("kind").filter(|k| !k.is_empty()).cloned(),
        year_from: (year_from > 0).then_some(year_from),
        min_tier: u8::try_from(min_tier).ok().filter(|&t| t > 0),
        rank: params.get("rank").filter(|r| !r.is_empty()).cloned(),
        pdf,
        sort,
    };
    let page = page.clamp(1, MAX_PAGE) as u32;
    let size = if (1..=MAX_SIZE).contains(&size) {
        size
    } else {
        DEFAULT_SIZE
    } as u32;
    blocking(PATH, move || state.engine.search_filtered(&q, page, size, debug, &filters)).await
}
