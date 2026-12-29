#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub term: String,
    pub no_diacritic_term: String,
    pub position: u32,
}

pub trait Tokenizer: Send + Sync {
    fn tokenize(&self, text: &str) -> Vec<Token>;
    /// Part of the index file fingerprint.
    fn name(&self) -> String;
}
