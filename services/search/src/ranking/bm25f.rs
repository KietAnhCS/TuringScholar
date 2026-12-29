
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::bm25::Bm25Scorer;
use super::relevance_scorer::{DocumentScorer, QueryTerms, RankingError, RelevanceScorer};
use super::settings::RankingSettings;
use crate::index::{Field, FieldIndex, PostingList, SearchIndex, for_candidates};
use crate::model::{DocId, WebDocument};
use crate::text::{contains_phrase, fold, is_java_blank, normalize, number_parts, syllables};

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Breakdown {
    pub title: f64,
    pub description: f64,
    pub body: f64,
    pub url: f64,
    pub tier: u8,
    pub exact_accents: bool,
    pub field_score: f64,
    pub quality_score: f64,
    pub final_score: f64,
}

/// Field-weighted BM25 inside strict title/description match tiers.
pub struct Bm25fScorer {
    settings: RankingSettings,
    weights: [f64; 4],
    k1: f64,
    b: f64,
    page_rank: Arc<HashMap<DocId, f64>>,
    crawled_at: Arc<HashMap<DocId, i64>>,
    beta: f64,
    delta: f64,
    max_page_rank: f64,
    newest: i64,
}

impl Bm25fScorer {
    pub fn new(settings: RankingSettings, k1: f64, b: f64) -> Result<Self, RankingError> {
        Self::with_signals(settings, k1, b, Arc::default(), Arc::default(), 0.0, 0.0)
    }

    /// `crawled_at` holds `WebDocument::date` in epoch milliseconds.
    pub fn with_signals(
        settings: RankingSettings,
        k1: f64,
        b: f64,
        page_rank: Arc<HashMap<DocId, f64>>,
        crawled_at: Arc<HashMap<DocId, i64>>,
        beta: f64,
        delta: f64,
    ) -> Result<Self, RankingError> {
        let nonnegative = |v: f64| v.is_finite() && v >= 0.0;
        if !(k1.is_finite() && k1 > 0.0 && (0.0..=1.0).contains(&b))
            || !nonnegative(beta)
            || !nonnegative(delta)
        {
            return Err(RankingError::InvalidParameter(
                "Invalid BM25F/supplemental parameters".into(),
            ));
        }
        settings.validate()?;
        let max_page_rank = page_rank.values().copied().reduce(f64::max).unwrap_or(0.0);
        let newest = crawled_at.values().copied().max().unwrap_or(0);
        Ok(Self {
            weights: settings.weights(),
            settings,
            k1,
            b,
            page_rank,
            crawled_at,
            beta,
            delta,
            max_page_rank,
            newest,
        })
    }

    pub fn prepare_details<'a>(
        &'a self,
        original: &str,
        terms: &QueryTerms,
        index: &'a dyn SearchIndex,
    ) -> Result<Prepared<'a>, RankingError> {
        let fields = index.field_index().ok_or(RankingError::MissingFieldIndex)?;
        let mut words: Vec<String> = terms.keys().flat_map(|term| syllables(term)).collect();
        if !is_java_blank(original) {
            words.extend(syllables(original));
        }
        // Java `String.compareTo` order, so floating-point sums are reproducible.
        words.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        words.dedup();

        let phrase = normalize(original);
        let phrase_words: HashSet<String> = syllables(original).into_iter().collect();
        let view = for_candidates(index, self.settings.accent_insensitive);
        let candidates: &dyn SearchIndex = match &view {
            Some(view) => view,
            None => index,
        };
        let total = index.total_docs();
        let mut idf_sum = 0.0;
        let terms = words
            .into_iter()
            .map(|word| {
                let idf = Bm25Scorer::idf(total, candidates.document_frequency(&word));
                idf_sum += idf;
                let folded = fold(&word);
                Term {
                    exact: Field::ALL.map(|field| fields.postings(field, &word, false)),
                    loose: Field::ALL.map(|field| fields.postings(field, &folded, true)),
                    in_phrase: phrase_words.contains(&word),
                    folded,
                    word,
                    idf,
                }
            })
            .collect();
        Ok(Prepared {
            scorer: self,
            index,
            fields,
            terms,
            idf_sum,
            phrase,
        })
    }
}

impl Default for Bm25fScorer {
    fn default() -> Self {
        Self::new(RankingSettings::default(), 1.2, 0.75).expect("default parameters are valid")
    }
}

struct Term {
    word: String,
    folded: String,
    idf: f64,
    /// Postings per field, in `Field::ALL` order.
    exact: [PostingList; 4],
    loose: [PostingList; 4],
    /// Whether the word is part of the query as typed.
    in_phrase: bool,
}

fn frequency(list: &PostingList, doc: DocId) -> u32 {
    list.binary_search_by_key(&doc, |p| p.doc_id)
        .map_or(0, |at| list[at].term_frequency)
}

pub struct Prepared<'a> {
    scorer: &'a Bm25fScorer,
    index: &'a dyn SearchIndex,
    fields: &'a FieldIndex,
    terms: Vec<Term>,
    idf_sum: f64,
    phrase: String,
}

impl Prepared<'_> {
    /// False when no tier above 1 is possible, which is the case for most documents. Every such
    /// tier needs all query words in the title, or the whole phrase in the title or description.
    fn may_have_structural_match(&self, doc: DocId) -> bool {
        let has_all = |field: usize, phrase_only: bool| {
            let mut words = self
                .terms
                .iter()
                .filter(|t| t.in_phrase || !phrase_only)
                .peekable();
            words.peek().is_some()
                && words.all(|t| {
                    frequency(&t.exact[field], doc) > 0
                        || (self.scorer.settings.accent_insensitive
                            && frequency(&t.loose[field], doc) > 0)
                })
        };
        const TITLE: usize = 0;
        const DESCRIPTION: usize = 1;
        has_all(TITLE, false) || has_all(TITLE, true) || has_all(DESCRIPTION, true)
    }

    pub fn explain(&self, doc: DocId) -> Breakdown {
        let Some(document) = self.index.document(doc) else {
            return Breakdown::default();
        };
        if self.terms.is_empty() || self.idf_sum == 0.0 {
            return Breakdown::default();
        }
        let s = self.scorer;
        let fields = self.fields;
        let mut scores = [0.0; 4];
        // `Field::ALL` is in weight order: title, description, body, url.
        for (i, field) in Field::ALL.into_iter().enumerate() {
            let average = fields.average_length(field);
            let norm =
                s.k1 * (1.0 - s.b + s.b * f64::from(fields.length(field, doc)) / average.max(1.0));
            let mut score = 0.0;
            for term in &self.terms {
                let mut value = saturate(frequency(&term.exact[i], doc), norm);
                if s.settings.accent_insensitive {
                    let folded = frequency(&term.loose[i], doc);
                    value = value.max(s.settings.accent_discount * saturate(folded, norm));
                }
                score += term.idf * value;
            }
            scores[i] = s.weights[i] * score / self.idf_sum;
        }
        let relevance = scores[0] + scores[1] + scores[2] + scores[3];

        let page_rank = if s.max_page_rank <= 0.0 {
            0.0
        } else {
            (s.page_rank.get(&doc).copied().unwrap_or(0.0) / s.max_page_rank).clamp(0.0, 1.0)
        };
        let recency = s.crawled_at.get(&doc).map_or(0.0, |&crawled| {
            let age_days = ((s.newest as f64 - crawled as f64) / 86_400_000.0).max(0.0);
            (-age_days / 30.0).exp()
        });

        let (exact_tier, folded_tier) = if self.may_have_structural_match(doc) {
            self.tiers(document)
        } else {
            (1, 1)
        };
        let tier = exact_tier.max(folded_tier);
        if relevance == 0.0 && tier <= 1 {
            return Breakdown::default();
        }
        let exact_accents = if tier <= 1 {
            self.terms
                .iter()
                .any(|t| t.exact.iter().any(|list| frequency(list, doc) > 0))
        } else {
            exact_tier >= folded_tier
        };
        let field_score = if exact_accents { 1.0 } else { 0.0 } + relevance;
        Breakdown {
            title: scores[0],
            description: scores[1],
            body: scores[2],
            url: scores[3],
            tier,
            exact_accents,
            field_score,
            quality_score: s.beta * page_rank + s.delta * recency,
            final_score: f64::from(tier) * 2.0 + field_score,
        }
    }

    /// Match tiers with accents respected and ignored.
    fn tiers(&self, document: &WebDocument) -> (u8, u8) {
        let title = normalize(&document.title);
        let description = normalize(document.meta_description.as_deref().unwrap_or(""));
        let words: HashSet<&str> = self.terms.iter().map(|t| t.word.as_str()).collect();
        let exact_tier = tier(&title, &description, &self.phrase, &words);
        let folded_tier = if self.scorer.settings.accent_insensitive {
            let folded: HashSet<&str> = self.terms.iter().map(|t| t.folded.as_str()).collect();
            tier(
                &fold(&title),
                &fold(&description),
                &fold(&self.phrase),
                &folded,
            )
        } else {
            0
        };
        (exact_tier, folded_tier)
    }
}

fn saturate(frequency: u32, norm: f64) -> f64 {
    if frequency == 0 {
        0.0
    } else {
        f64::from(frequency) / (f64::from(frequency) + norm)
    }
}

/// Inputs are normalised. 5 = title is the query ... 1 = no structural match.
fn tier(title: &str, description: &str, phrase: &str, query: &HashSet<&str>) -> u8 {
    if !phrase.is_empty() && title == phrase {
        return 5;
    }
    if contains_phrase(title, phrase) {
        return 4;
    }
    let title_words = syllables(title);
    let title_words: HashSet<&str> = title_words
        .iter()
        .flat_map(|word| number_parts(word).into_iter().chain([word.as_str()]))
        .collect();
    if !query.is_empty() && query.iter().all(|word| title_words.contains(word)) {
        return 3;
    }
    if contains_phrase(description, phrase) {
        return 2;
    }
    1
}

/// `prepare*` panic with `RankingError::MissingFieldIndex` when the index has no field index.
impl RelevanceScorer for Bm25fScorer {
    fn name(&self) -> String {
        "BM25F (strict tiers v2; 60/20/15/5 configurable fields)".into()
    }
    fn prepare<'a>(&'a self, terms: &QueryTerms, index: &'a dyn SearchIndex) -> DocumentScorer<'a> {
        self.prepare_with_query("", terms, index)
    }
    fn prepare_with_query<'a>(
        &'a self,
        original: &str,
        terms: &QueryTerms,
        index: &'a dyn SearchIndex,
    ) -> DocumentScorer<'a> {
        let prepared = self
            .prepare_details(original, terms, index)
            .unwrap_or_else(|e| panic!("{e}"));
        Box::new(move |doc| {
            let result = prepared.explain(doc);
            if self.settings.debug {
                tracing::info!(
                    "ranking title={} titleScore={} metaScore={} contentScore={} urlScore={} tier={} finalScore={}",
                    index.document(doc).map_or("", |d| d.title.as_str()),
                    result.title,
                    result.description,
                    result.body,
                    result.url,
                    result.tier,
                    result.final_score
                );
            }
            result.final_score
        })
    }
    fn as_bm25f(&self) -> Option<&Bm25fScorer> {
        Some(self)
    }
}
