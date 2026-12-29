/// Crate-wide error. Areas with their own error enum (index, ranking, codec) convert into `Other`
/// through `?` where needed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    InvalidArgument(String),
    #[error("{0}")]
    Other(String),
}

impl Error {
    pub fn other(e: impl std::fmt::Display) -> Self {
        Self::Other(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
