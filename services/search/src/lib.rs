//! TuringScholar's search engine. See `docs/TuringScholar.pdf`.

// Stubs have unused parameters and fields. Remove this line at integration time.
#![allow(dead_code, unused_variables)]

pub mod api;
pub mod config;
pub mod datastructure;
pub mod error;
pub mod eval;
pub mod index;
pub mod java_random;
pub mod judge;
pub mod jurl;
pub mod model;
pub mod query;
pub mod ranking;
pub mod semantic;
pub mod service;
pub mod storage;
pub mod text;

pub use error::{Error, Result};
pub use model::DocId;
