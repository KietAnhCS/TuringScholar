use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};

pub type DocId = u32;

/// What a search result shows about a paper or a conference beyond its text.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DocInfo {
    /// "paper" or "event".
    pub kind: String,
    #[serde(deserialize_with = "null_default", skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    /// Journal or conference.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub venue: Option<String>,
    /// "journal", "conference", "repository"... as OpenAlex calls it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub venue_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub citations: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pdf_url: Option<String>,
    /// "A*", "A", "B", "C" (conferences) or "Q1".."Q4" (journals).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank_by: Option<String>,
    /// The rank as a number, larger is better: A* 8, Q1 7, A 6, Q2 5, B 4, Q3 3, C 2, Q4 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score_name: Option<String>,
    /// Conferences only: the last day for papers (yyyy-mm-dd), where and when it is held.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deadline: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_dates: Option<String>,
}

/// One corpus entry. Field order and names are the Java JSON format.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WebDocument {
    pub doc_id: DocId,
    #[serde(deserialize_with = "null_default")]
    pub url: String,
    #[serde(deserialize_with = "null_default")]
    pub title: String,
    pub meta_description: Option<String>,
    pub body_text: Option<String>,
    #[serde(deserialize_with = "null_default")]
    pub outlinks: Vec<String>,
    pub crawled_at: Option<DateTime<Utc>>,
    #[serde(deserialize_with = "null_default")]
    pub language: String,
    /// When the publisher says it appeared; absent in older corpora.
    #[serde(deserialize_with = "lenient_time", skip_serializing_if = "Option::is_none")]
    pub published_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub info: Option<Box<DocInfo>>,
}

impl WebDocument {
    /// The best known date. A publication date after the crawl is a mistake of the page.
    pub fn date(&self) -> Option<DateTime<Utc>> {
        self.published_at
            .filter(|published| self.crawled_at.is_none_or(|crawled| *published <= crawled))
            .or(self.crawled_at)
    }

    pub fn without_body_text(&self) -> Self {
        Self {
            doc_id: self.doc_id,
            url: self.url.clone(),
            title: self.title.clone(),
            meta_description: self.meta_description.clone(),
            body_text: None,
            outlinks: self.outlinks.clone(),
            crawled_at: self.crawled_at,
            language: self.language.clone(),
            published_at: self.published_at,
            info: self.info.clone(),
        }
    }
}

pub(crate) fn null_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// RFC 3339 with any offset. An empty or odd date must not make the corpus unreadable.
fn lenient_time<'de, D: Deserializer<'de>>(d: D) -> Result<Option<DateTime<Utc>>, D::Error> {
    let text = Option::<String>::deserialize(d)?.unwrap_or_default();
    Ok(DateTime::parse_from_rfc3339(&text).ok().map(|time| time.to_utc()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_json() {
        let doc: WebDocument = serde_json::from_str(
            r#"{"docId":3,"url":"u","title":null,"outlinks":null,"crawledAt":"2026-07-29T15:19:47.204237900Z"}"#,
        )
        .unwrap();
        assert_eq!((doc.doc_id, doc.title.as_str(), doc.outlinks.len()), (3, "", 0));
        let out = serde_json::to_string(&doc).unwrap();
        assert!(out.contains(r#""metaDescription":null"#));
        assert!(out.contains(r#""crawledAt":"2026-07-29T15:19:47.204237900Z""#), "{out}");
        assert!(out.ends_with(r#""language":""}"#), "{out}");
    }

    #[test]
    fn published_at_is_optional() {
        let read = |json: &str| serde_json::from_str::<WebDocument>(json).unwrap();
        let doc = read(r#"{"crawledAt":"2026-07-29T00:00:00Z","publishedAt":"2026-07-28T07:00:00+07:00"}"#);
        assert_eq!(doc.date(), doc.published_at);
        assert!(serde_json::to_string(&doc).unwrap().contains(r#""publishedAt":"2026-07-28T00:00:00Z""#));
        assert_eq!(doc.without_body_text(), doc);
        for json in [
            r#"{"crawledAt":"2026-07-29T00:00:00Z"}"#,
            r#"{"crawledAt":"2026-07-29T00:00:00Z","publishedAt":""}"#,
            r#"{"crawledAt":"2026-07-29T00:00:00Z","publishedAt":null}"#,
            r#"{"crawledAt":"2026-07-29T00:00:00Z","publishedAt":"2027-01-01T00:00:00Z"}"#,
        ] {
            let doc = read(json);
            assert_eq!(doc.date(), doc.crawled_at, "{json}");
        }
    }
}
