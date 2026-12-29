pub mod corpus_json;
pub mod document_store;
pub mod index_source;
pub mod json_document_store;

pub use corpus_json::{load_documents, save_documents, write_atomic};
pub use document_store::DocumentStore;
pub use json_document_store::JsonDocumentStore;
