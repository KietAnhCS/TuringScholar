use crate::Result;
use crate::model::WebDocument;

pub trait DocumentStore: Send + Sync {
    fn is_available(&self) -> bool;
    fn load_all(&self) -> Result<Vec<WebDocument>>;
    fn describe(&self) -> String;
}
