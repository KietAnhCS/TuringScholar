
//! `EngineBeansConfig`: constructs the shared tokenizer and facade for `bin/server.rs`.

use std::sync::Arc;

use super::facade::{SearchEngineFacade, scorer_factory};
use crate::api::AppState;
use crate::config::AppConfig;
use crate::index::{Tokenizer, VietnameseTokenizer};

/// Fails only on an invalid ranking configuration. Blocks while the index is loaded or built.
pub fn build(config: Arc<AppConfig>) -> crate::Result<AppState> {
    let factory = scorer_factory(&config);
    factory.settings.validate().map_err(crate::Error::other)?;
    factory.create_base().map_err(crate::Error::other)?;

    // One tokenizer for indexing and queries, or terms would silently not match.
    let tokenizer: Arc<dyn Tokenizer> = Arc::new(VietnameseTokenizer::new());
    let engine = Arc::new(SearchEngineFacade::init(config.clone(), tokenizer));
    Ok(AppState { engine })
}
