
use crate::index::SearchIndex;
use crate::ranking::query_syllables::QuerySyllables;
use crate::ranking::{DocumentScorer, QueryTerms, RankingError, RelevanceScorer};

/// Multiplies the inner score by up to `1 + weight` for query words in the title.
pub struct TitleBoostScorer {
    inner: Box<dyn RelevanceScorer>,
    weight: f64,
}

impl TitleBoostScorer {
    pub fn new(inner: Box<dyn RelevanceScorer>, weight: f64) -> Result<Self, RankingError> {
        if weight < 0.0 {
            return Err(RankingError::InvalidParameter(format!(
                "weight phai >= 0, nhan duoc: {weight}"
            )));
        }
        Ok(Self { inner, weight })
    }
}

impl RelevanceScorer for TitleBoostScorer {
    fn name(&self) -> String {
        format!("{} + title x{:.2}", self.inner.name(), self.weight)
    }

    fn prepare<'a>(&'a self, terms: &QueryTerms, index: &'a dyn SearchIndex) -> DocumentScorer<'a> {
        let base = self.inner.prepare(terms, index);
        if self.weight == 0.0 {
            return base;
        }
        let syllables = QuerySyllables::from_terms(terms.keys().map(String::as_str));
        if syllables.is_empty() {
            return base;
        }
        Box::new(move |doc| {
            let score = base(doc);
            if score == 0.0 {
                return score;
            }
            match index.document(doc) {
                Some(d) => score * (1.0 + self.weight * syllables.title_match_ratio(&d.title)),
                None => score,
            }
        })
    }
}
