pub mod passage;
pub mod search_response;
pub mod search_result;
pub mod web_document;

pub use passage::{Passage, PassageResponse};
pub use search_response::SearchResponse;
pub use search_result::SearchResult;
pub use web_document::{DocId, DocInfo, WebDocument};
