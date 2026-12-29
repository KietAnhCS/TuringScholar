
use std::sync::Arc;

use axum::Router;
use axum::http::{StatusCode, Uri};
use axum::routing::get;

use super::cors::cors_layer;
use super::error::error_response;
use super::{health, passages, search, suggest, venues};
use crate::service::SearchEngineFacade;

#[derive(Clone)]
pub struct AppState {
    pub engine: Arc<SearchEngineFacade>,
}

/// The GET routes under `/api`, with CORS.
pub fn router(state: AppState, cors_origins: &[String]) -> Router {
    Router::new()
        .route("/api/search", get(search::handler))
        .route("/api/suggest", get(suggest::handler))
        .route("/api/passages", get(passages::handler))
        .route("/api/health", get(health::handler))
        .route("/api/venues", get(venues::handler))
        .route("/api/conferences", get(venues::conferences))
        .fallback(|uri: Uri| async move { error_response(StatusCode::NOT_FOUND, uri.path()) })
        .method_not_allowed_fallback(|uri: Uri| async move {
            error_response(StatusCode::METHOD_NOT_ALLOWED, uri.path())
        })
        .layer(cors_layer(cors_origins))
        .with_state(state)
}
