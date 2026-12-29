
//! Port of `SearchEngineFacade`: owns the index and everything derived from it.
//! All methods block; call them from `spawn_blocking` inside an async runtime.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use parking_lot::{Mutex, RwLock};
use rayon::prelude::*;

use super::diagnostics;
use crate::config::AppConfig;
use crate::datastructure::LruCache;
use crate::index::{
    IndexBuilder, InvertedIndex, SearchIndex, Tokenizer, inverted_index, persistence,
};
use super::filters::{Filters, Sort, mostly_papers};
use crate::judge::{self, Candidate, Judge};
use crate::model::{DocId, Passage, PassageResponse, SearchResponse, SearchResult, WebDocument};
use crate::query::{
    MatchRule, ParsedQuery, QueryParser, ResolvedQuery, SuggestionService, resolve, resolve_with,
};
use crate::ranking::{
    Ordered, PassageScorer, RankingSettings, RelevanceScorer, ResultRanker, ScorerFactory, compute_page_rank, passages,
};
use crate::semantic::{self, Embedder, PassageVectors, VectorIndex, Vectors};
use crate::storage::{DocumentStore, JsonDocumentStore, index_source, save_documents};
use crate::text::java_trim;

/// The scorer factory described by `app.ranking.*`.
pub fn scorer_factory(config: &AppConfig) -> ScorerFactory {
    let r = &config.ranking;
    ScorerFactory {
        scorer_type: r.scorer.clone(),
        k1: r.k1,
        b: r.b,
        page_rank_weight: r.beta,
        title_weight: r.gamma,
        recency_weight: r.delta,
        settings: RankingSettings {
            title: r.title,
            description: r.description,
            body: r.body,
            url: r.url,
            accent_insensitive: r.accent_insensitive,
            accent_discount: r.accent_discount,
            debug: r.debug,
        },
    }
}

/// Characters of a paper's abstract sent with a result, for the assistant to say what the paper does.
const SUMMARY_CHARS: usize = 900;
/// Articles whose text is read to answer a passage query.
const PASSAGE_ARTICLES: usize = 50;
const PASSAGES_PER_ARTICLE: usize = 2;
/// What the first article adds to the score of its passages; the n-th adds a n-th of it.
const ARTICLE_RANK_WEIGHT: f64 = 0.1;

/// One generation: index, scorer, PageRank and cache always belong together.
struct EngineState {
    index: InvertedIndex,
    scorer: Box<dyn RelevanceScorer>,
    page_rank: Arc<HashMap<DocId, f64>>,
    cache: LruCache<String, SearchResponse>,
    /// What the judge made of a query, so that every page of it shows the same list.
    judged: LruCache<String, Judged>,
    corpus_path: Option<PathBuf>,
    vectors: Vectors,
    /// The corpus holds papers: only then is the assistant asked for help.
    has_papers: bool,
}

/// The articles the judge kept for a query, in the chosen order.
#[derive(Clone)]
struct Judged {
    ordered: Vec<Ordered>,
    matched: bool,
}

/// Articles in display order, before their text is read.
struct Ranked {
    ordered: Vec<Ordered>,
    neighbours: Vec<(DocId, f32)>,
    /// The question as a vector, when it could be embedded.
    vector: Option<Vec<f32>>,
    total: usize,
    semantic_failed: bool,
}

pub struct SearchEngineFacade {
    config: Arc<AppConfig>,
    tokenizer: Arc<dyn Tokenizer>,
    parser: QueryParser,
    suggestions: SuggestionService,
    ranker: ResultRanker,
    factory: ScorerFactory,
    embedder: Embedder,
    judge: Judge,
    state: RwLock<Arc<EngineState>>,
    /// Serialises reindexing.
    rebuild: Mutex<()>,
}

impl SearchEngineFacade {
    /// Loads or builds the index. Never fails on bad data.
    ///
    /// Panics on an invalid ranking configuration; check `scorer_factory(..).create_base()` first.
    pub fn init(config: Arc<AppConfig>, tokenizer: Arc<dyn Tokenizer>) -> Self {
        let factory = scorer_factory(&config);
        let suggestions = SuggestionService::new(tokenizer.clone());
        let (index, corpus_path) = load_corpus(&config, &tokenizer).unwrap_or_else(|e| {
            tracing::error!("cannot load the corpus, starting with an empty index: {e}");
            (InvertedIndex::new(tokenizer.clone()), None)
        });
        let state = derive_state(&config, &factory, &suggestions, index, corpus_path)
            .expect("invalid ranking configuration");
        Self {
            parser: QueryParser::new(tokenizer.clone()),
            tokenizer,
            suggestions,
            ranker: ResultRanker::default(),
            factory,
            embedder: Embedder::new(&config.embedder_url),
            judge: Judge::new(&config.judge_url),
            state: RwLock::new(Arc::new(state)),
            rebuild: Mutex::new(()),
            config,
        }
    }

    fn snapshot(&self) -> Arc<EngineState> {
        self.state.read().clone()
    }

    pub fn search(&self, raw: &str, page: u32, size: u32, debug: bool) -> SearchResponse {
        self.search_filtered(raw, page, size, debug, &Filters::default())
    }

    /// Where the venue ranks of this corpus are.
    pub fn venues_path(&self) -> PathBuf {
        self.config.crawled_path.with_file_name("venues.json")
    }

    pub fn search_filtered(&self, raw: &str, page: u32, size: u32, debug: bool, filters: &Filters) -> SearchResponse {
        let debug = debug || self.config.ranking.debug;
        let start = Instant::now();
        let query = java_trim(raw);
        let state = self.snapshot();

        let key = format!("{}|p{page}|s{size}|{filters:?}", query.to_lowercase());
        if !debug && let Some(cached) = state.cache.get(&key) {
            return cached;
        }

        // The papers are in English: a Vietnamese query is searched with its English keywords, and judged as asked.
        let mut parsed = self.parser.parse(query);
        let mut english = None;
        let mut judge_failed = false;
        if state.has_papers && parsed.is_plain_keywords() && !query.is_ascii() {
            match self.judge.english(query) {
                Some(found) => {
                    parsed = self.parser.parse(&found);
                    english = Some(found);
                }
                None => judge_failed = true,
            }
        }
        let searched = english.as_deref().unwrap_or(query);
        let index: &dyn SearchIndex = &state.index;
        let resolved = resolve(index, &parsed, self.factory.accent_insensitive());

        let size_n = size as usize;
        let page_n = page.max(1) as usize;
        // A filter or another order looks at every match, not only at the best ones; the judge at the best of them.
        let depth = if filters.is_empty() {
            page_n.saturating_mul(size_n).max(judge::POOL)
        } else {
            index.total_docs() as usize
        };
        let Ranked {
            mut ordered,
            neighbours,
            mut total,
            semantic_failed,
            ..
        } = self.ranked(&state, searched, &parsed, &resolved, depth);
        let mut topic_check = None;
        let document = |found: &Ordered| index.document(found.doc_id);
        if !filters.is_empty() {
            ordered.retain(|found| document(found).is_some_and(|d| filters.accepts(d)));
        }
        // By relevance, what is on the topic comes first and the rest follows. Any other order would lift what
        // is off the topic above it, so only what is on the topic is put in that order.
        let by_relevance = filters.sort == Sort::Relevance;
        let checked = state.has_papers
            && parsed.is_plain_keywords()
            && !query.is_empty()
            && !ordered.is_empty()
            && mostly_papers(&ordered, document);
        // A list made while the vector service was away is not the list: it is not remembered.
        let judged = checked.then(|| self.judged(&state, query, filters, &ordered, !semantic_failed));
        match judged {
            Some(Some(judged)) => {
                topic_check = Some(if judged.matched { "matched" } else { "none" }.to_owned());
                if by_relevance {
                    let first: HashSet<DocId> = judged.ordered.iter().map(|o| o.doc_id).collect();
                    ordered.retain(|o| !first.contains(&o.doc_id));
                    ordered.splice(0..0, judged.ordered);
                } else {
                    ordered = judged.ordered;
                }
            }
            // Without the judge: what has every word of the question comes before what has most of them.
            Some(None) => {
                judge_failed = true;
                if !by_relevance {
                    let whole = resolve_with(index, &parsed, self.factory.accent_insensitive(), MatchRule::ALL);
                    filters.sort(&mut ordered, document);
                    ordered.sort_by_key(|found| whole.candidate_doc_ids.binary_search(&found.doc_id).is_err());
                }
            }
            None => filters.sort(&mut ordered, document),
        }
        if !filters.is_empty() {
            total = ordered.len();
        }

        let from = (page_n - 1).saturating_mul(size_n).min(ordered.len());
        let to = from.saturating_add(size_n).min(ordered.len());
        let shown = self
            .ranker
            .present(&ordered[from..to], &resolved.query_term_frequency, index);
        let results = shown
            .iter()
            .map(|r| SearchResult {
                title: r.document.title.clone(),
                url: r.document.url.clone(),
                snippet: r.snippet.clone(),
                summary: r.document.info.as_ref().filter(|i| i.kind == "paper")
                    .map(|_| index.body_text(r.document.doc_id).chars().take(SUMMARY_CHARS).collect()),
                score: r.final_score,
                page_rank_score: r.page_rank_score,
                crawled_at: r.document.crawled_at,
                published_at: r.document.published_at,
                similarity: neighbours
                    .iter()
                    .find(|(id, _)| *id == r.document.doc_id)
                    .map(|&(_, similarity)| f64::from(similarity)),
                info: r.document.info.clone(),
            })
            .collect();
        let elapsed = start.elapsed().as_millis() as u64;

        let diagnostics = debug.then(|| {
            let page_ids: Vec<DocId> = shown.iter().map(|r| r.document.doc_id).collect();
            let mut report = diagnostics::explain(
                raw,
                &parsed,
                &resolved,
                index,
                state.scorer.as_ref(),
                self.factory.accent_insensitive(),
                &page_ids,
                page,
                size,
            );
            let index_path = std::path::absolute(&self.config.index_path)
                .unwrap_or_else(|_| self.config.index_path.clone());
            report.insert("indexPath".into(), index_path.display().to_string().into());
            report.insert(
                "corpusPath".into(),
                state
                    .corpus_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .into(),
            );
            report.insert("indexFormat".into(), inverted_index::FORMAT_VERSION.into());
            report.insert("processId".into(), std::process::id().into());
            report.insert("cacheBypassed".into(), true.into());
            report
        });

        let response = SearchResponse {
            query: query.to_owned(),
            total_results: total,
            page,
            page_size: size,
            time_taken_ms: elapsed,
            results,
            dropped_terms: resolved.dropped_terms,
            topic_check,
            searched_as: english,
            diagnostics,
        };
        // An answer made without one of the two services must not outlive its outage.
        if !debug && !semantic_failed && !judge_failed {
            state.cache.put(key, response.clone());
        }
        // Only queries with results become suggestions, so typos are not learned.
        if total > 0 {
            self.suggestions.learn_from_query(query);
        }
        response
    }

    /// The most relevant candidates that the judge finds on the topic, by rank. `None` without the judge.
    fn judged(&self, state: &EngineState, query: &str, filters: &Filters, ordered: &[Ordered], remember: bool)
        -> Option<Judged> {
        let key = format!("{}|{filters:?}", query.to_lowercase());
        if let Some(judged) = state.judged.get(&key) {
            return Some(judged);
        }
        let index: &dyn SearchIndex = &state.index;
        let pool: Vec<(Ordered, &WebDocument)> = ordered
            .iter()
            .take(judge::POOL)
            .filter_map(|&found| index.document(found.doc_id).map(|d| (found, d)))
            .collect();
        let candidates: Vec<Candidate> = pool
            .iter()
            .map(|(_, d)| Candidate { title: &d.title, summary: d.meta_description.as_deref().unwrap_or("") })
            .collect();
        let keep = self.judge.keep(query, &candidates)?;
        let mut kept: Vec<Ordered> = pool
            .iter()
            .enumerate()
            .filter(|(at, _)| keep.contains(at))
            .map(|(_, &(found, _))| found)
            .collect();
        filters.sort(&mut kept, |found| index.document(found.doc_id));
        let judged = Judged { matched: !kept.is_empty(), ordered: kept };
        if remember {
            state.judged.put(key, judged.clone());
        }
        Some(judged)
    }

    fn order(
        &self,
        state: &EngineState,
        parsed: &ParsedQuery,
        resolved: &ResolvedQuery,
        ids: &[DocId],
        top_n: usize,
    ) -> Vec<Ordered> {
        self.ranker.order(
            ids,
            &resolved.query_term_frequency,
            &state.index,
            state.scorer.as_ref(),
            &state.page_rank,
            top_n,
            &parsed.normalized_text,
        )
    }

    /// Keyword ranking, merged with semantic neighbours for plain queries.
    fn ranked(
        &self,
        state: &EngineState,
        query: &str,
        parsed: &ParsedQuery,
        resolved: &ResolvedQuery,
        depth: usize,
    ) -> Ranked {
        let order = |ids: &[DocId], top_n: usize| self.order(state, parsed, resolved, ids, top_n);
        let mut ordered = order(
            &resolved.candidate_doc_ids,
            depth.max(semantic::LEXICAL_DEPTH),
        );
        let mut total = resolved.candidate_doc_ids.len();

        // Quotes, `-word` and `site:` ask for exact words, so only plain queries use meaning.
        let mut neighbours = Vec::new();
        let mut embedded = None;
        let mut semantic_failed = false;
        if let Some(model) = state.vectors.model()
            && parsed.is_plain_keywords()
        {
            match self.embedder.embed(query, model) {
                Some(vector) => {
                    let props = &self.config.semantic;
                    neighbours = state.vectors.nearest(&vector, semantic::DEPTH, props.min_similarity);
                    embedded = Some(vector);
                }
                None => semantic_failed = true,
            }
        }
        if !neighbours.is_empty() {
            let near: Vec<DocId> = neighbours.iter().map(|&(id, _)| id).collect();
            let extra: Vec<DocId> = near
                .iter()
                .copied()
                .filter(|id| resolved.candidate_doc_ids.binary_search(id).is_err())
                .collect();
            total += extra.len();
            // A fixed merge depth keeps pages consistent; deeper results follow unchanged.
            let tail = ordered.split_off(ordered.len().min(semantic::LEXICAL_DEPTH));
            let lexical: Vec<DocId> = ordered.iter().map(|r| r.doc_id).collect();
            let in_tail: Vec<DocId> = near
                .iter()
                .copied()
                .filter(|id| tail.iter().any(|r| r.doc_id == *id))
                .collect();
            let by_id: HashMap<DocId, Ordered> = ordered
                .into_iter()
                .chain(tail.iter().copied())
                .chain(order(&extra, extra.len()))
                .map(|r| (r.doc_id, r))
                .collect();
            ordered = semantic::fuse(&lexical, &near, self.config.semantic.weight)
                .iter()
                .filter_map(|id| by_id.get(id).copied())
                .chain(tail.into_iter().filter(|r| !in_tail.contains(&r.doc_id)))
                .collect();
        }
        Ranked {
            ordered,
            neighbours,
            vector: embedded,
            total,
            semantic_failed,
        }
    }

    /// The passages that best match a question, at most two per article, best first.
    pub fn passages(&self, raw: &str, limit: usize) -> PassageResponse {
        let start = Instant::now();
        let query = java_trim(raw);
        let state = self.snapshot();
        let index: &dyn SearchIndex = &state.index;
        let parsed = self.parser.parse(query);
        let accent_insensitive = self.factory.accent_insensitive();
        let resolved = resolve(index, &parsed, accent_insensitive);
        let Ranked { ordered: mut articles, vector, .. } = self.ranked(&state, query, &parsed, &resolved, 0);
        // A whole sentence seldom has most of its words in one article: also look at partial matches.
        if articles.len() < PASSAGE_ARTICLES && parsed.is_plain_keywords() {
            let partial = resolve_with(index, &parsed, accent_insensitive, MatchRule::ANY);
            let more = self.order(&state, &parsed, &partial, &partial.candidate_doc_ids, 2 * PASSAGE_ARTICLES);
            let known: HashSet<DocId> = articles.iter().map(|a| a.doc_id).collect();
            articles.extend(more.into_iter().filter(|a| !known.contains(&a.doc_id)));
        }
        articles.truncate(PASSAGE_ARTICLES);

        let props = &self.config.semantic;
        // Articles that say it further down than their own vector reaches.
        if let (Some(vectors), Some(vector)) = (&state.vectors.passages, &vector) {
            let known: HashSet<DocId> = articles.iter().map(|a| a.doc_id).collect();
            let near = vectors.nearest(vector, PASSAGE_ARTICLES, props.min_similarity);
            let near: Vec<DocId> = near.into_iter().map(|(id, _)| id).filter(|id| !known.contains(id)).collect();
            articles.extend(self.order(&state, &parsed, &resolved, &near, near.len()));
        }
        let settings = &self.factory.settings;
        let discount = if accent_insensitive { settings.accent_discount } else { 0.0 };
        let scorer = PassageScorer::new(&parsed.normalized_text, index, discount);
        let best_of = |(rank, article): (usize, &Ordered)| -> Vec<(f64, Passage)> {
            let Some(document) = index.document(article.doc_id) else {
                return Vec::new();
            };
            let body = index.body_text(article.doc_id);
            let parts = passages::split(&body);
            // Similarity counts from the level where unrelated texts end, so it adds nothing to those.
            let near = match (&state.vectors.passages, &vector) {
                (Some(vectors), Some(vector)) => vectors.of_article(vector, article.doc_id),
                _ => Vec::new(),
            };
            let meaning = |position: usize| {
                let above = near.get(position).map_or(0.0, |s| f64::from(s - props.min_similarity)).max(0.0);
                props.passage_weight * above / f64::from(1.0 - props.min_similarity)
            };
            let mut scored: Vec<(usize, f64, f64)> = parts
                .iter()
                .map(|text| scorer.score(&document.title, text))
                .enumerate()
                .map(|(position, score)| (position, score, score + meaning(position)))
                .filter(|&(_, _, total)| total > 0.0)
                .collect();
            scored.sort_by(|a, b| b.2.total_cmp(&a.2));
            scored
                .into_iter()
                .take(PASSAGES_PER_ARTICLE)
                .map(|(position, score, total)| {
                    let passage = Passage {
                        url: document.url.clone(),
                        title: document.title.clone(),
                        text: parts[position].to_owned(),
                        position,
                        passage_count: parts.len(),
                        score,
                        similarity: near.get(position).copied().map(f64::from),
                        published_at: document.published_at,
                        crawled_at: document.crawled_at,
                    };
                    (total + ARTICLE_RANK_WEIGHT / (1.0 + rank as f64), passage)
                })
                .collect()
        };
        let mut found: Vec<(f64, Passage)> = articles.par_iter().enumerate().flat_map_iter(best_of).collect();
        // Stable: ties keep the order of the articles.
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        found.truncate(limit);
        PassageResponse {
            query: query.to_owned(),
            passages: found.into_iter().map(|(_, passage)| passage).collect(),
            time_taken_ms: start.elapsed().as_millis() as u64,
        }
    }

    pub fn suggest(&self, prefix: &str, limit: usize) -> Vec<String> {
        self.suggestions.suggest(prefix, limit)
    }

    /// Rebuilds from the first non-empty corpus and swaps the whole state.
    pub fn reindex(&self) -> crate::Result<()> {
        let _guard = self.rebuild.lock();
        let mut docs = Vec::new();
        let mut source = None;
        for store in store_chain(&self.config) {
            if !store.is_available() {
                continue;
            }
            let fingerprint = index_source::fingerprint(store.path())?;
            let candidate = store.load_all()?;
            if !candidate.is_empty() {
                docs = candidate;
                source = Some((store.path().to_path_buf(), fingerprint));
                break;
            }
        }
        self.publish(docs, source)
    }

    /// For a finished crawl: the saved corpus becomes the source of truth, then reindex from it.
    pub fn replace_corpus(&self, docs: Vec<WebDocument>) -> crate::Result<()> {
        let _guard = self.rebuild.lock();
        let path = self.config.crawled_path.clone();
        save_documents(&docs, &path)?;
        let fingerprint = index_source::fingerprint(&path)?;
        self.publish(docs, Some((path, fingerprint)))
    }

    /// Caller holds `rebuild`.
    fn publish(
        &self,
        docs: Vec<WebDocument>,
        source: Option<(PathBuf, String)>,
    ) -> crate::Result<()> {
        let index = IndexBuilder::new(self.tokenizer.clone()).build(docs);
        let (path, fingerprint) = source.unzip();
        persist_index(&index, &self.config.index_path, fingerprint.as_deref());
        let state = derive_state(&self.config, &self.factory, &self.suggestions, index, path)?;
        *self.state.write() = Arc::new(state);
        Ok(())
    }

    pub fn document_count(&self) -> usize {
        self.snapshot().index.total_docs()
    }

    pub fn term_count(&self) -> usize {
        self.snapshot().index.term_count()
    }

    pub fn scorer_name(&self) -> String {
        self.snapshot().scorer.name()
    }

    pub fn document_at(&self, doc_id: DocId) -> Option<WebDocument> {
        self.snapshot().index.document(doc_id).cloned()
    }

    /// From one state snapshot, `WebDocument::date` descending, missing last, ties by doc id.
    pub fn documents_newest_first(&self) -> Vec<WebDocument> {
        let state = self.snapshot();
        let mut docs: Vec<&WebDocument> = state.index.all_documents().values().collect();
        // Stable over doc id order; `None < Some`, so reversing puts missing dates last.
        docs.sort_by_key(|d| std::cmp::Reverse(d.date()));
        docs.into_iter().cloned().collect()
    }
}

/// Crawled corpus, multi-domain CLI corpus, bundled seed.
fn store_chain(config: &AppConfig) -> [JsonDocumentStore; 3] {
    [
        JsonDocumentStore::new(&config.crawled_path, "crawled corpus"),
        JsonDocumentStore::new(&config.fallback_path, "multi-domain CLI corpus"),
        JsonDocumentStore::new(&config.seed_path, "seed corpus"),
    ]
}

/// Returns the index and the corpus it stands for.
fn load_corpus(
    config: &AppConfig,
    tokenizer: &Arc<dyn Tokenizer>,
) -> crate::Result<(InvertedIndex, Option<PathBuf>)> {
    // Choose the authoritative source before accepting a cached index.
    let mut corpus = None;
    for store in store_chain(config) {
        if store.has_documents()? {
            corpus = Some(store.path().to_path_buf());
            break;
        }
    }

    let index_path = &config.index_path;
    if index_path.exists() {
        let stale = match &corpus {
            Some(path) => !index_source::matches(index_path, path).unwrap_or(false),
            None => false,
        };
        if stale {
            tracing::warn!("index {} is stale, rebuilding", index_path.display());
        } else {
            match persistence::load(index_path, tokenizer.clone()) {
                Ok(index) if index.total_docs() > 0 => {
                    tracing::info!("loaded index with {} documents", index.total_docs());
                    return Ok((index, corpus));
                }
                Ok(_) => tracing::warn!("index {} is empty, rebuilding", index_path.display()),
                Err(e) => tracing::warn!("cannot read index {}: {e}", index_path.display()),
            }
        }
    }

    for store in store_chain(config) {
        if !store.is_available() {
            continue;
        }
        let fingerprint = index_source::fingerprint(store.path())?;
        let docs = store.load_all()?;
        if docs.is_empty() {
            tracing::warn!("skipping {}: no documents", store.describe());
            continue;
        }
        tracing::info!("loading {} documents from {}", docs.len(), store.describe());
        let index = IndexBuilder::new(tokenizer.clone()).build(docs);
        persist_index(&index, index_path, Some(&fingerprint));
        return Ok((index, Some(store.path().to_path_buf())));
    }
    tracing::warn!("no corpus found, starting with an empty index");
    Ok((InvertedIndex::new(tokenizer.clone()), None))
}

/// The index file is a derived cache: failing to write it is only a warning.
fn persist_index(index: &InvertedIndex, path: &Path, fingerprint: Option<&str>) {
    let result = persistence::save(index, path)
        .map_err(|e| e.to_string())
        .and_then(|()| {
            fingerprint.map_or(Ok(()), |f| {
                index_source::save(path, f).map_err(|e| e.to_string())
            })
        });
    if let Err(e) = result {
        tracing::warn!("cannot write index {}: {e}", path.display());
    }
}

/// PageRank, scorer, suggestions and a fresh cache.
fn derive_state(
    config: &AppConfig,
    factory: &ScorerFactory,
    suggestions: &SuggestionService,
    index: InvertedIndex,
    corpus_path: Option<PathBuf>,
) -> crate::Result<EngineState> {
    let page_rank = Arc::new(if index.total_docs() > 0 {
        compute_page_rank(index.all_documents()).scores
    } else {
        HashMap::new()
    });
    let crawled_at: HashMap<DocId, i64> = index
        .all_documents()
        .iter()
        .filter_map(|(&id, d)| d.date().map(|t| (id, t.timestamp_millis())))
        .collect();
    let scorer = factory
        .create(page_rank.clone(), Arc::new(crawled_at))
        .map_err(crate::Error::other)?;
    suggestions.rebuild(&index);
    let cache = LruCache::new(config.cache_size).map_err(crate::Error::other)?;
    let judged = LruCache::new(config.cache_size).map_err(crate::Error::other)?;
    tracing::info!("scorer: {}", scorer.name());
    let vectors = load_vectors(config, &index);
    let has_papers = index.all_documents().values().any(|d| d.info.as_ref().is_some_and(|i| i.kind == "paper"));
    Ok(EngineState {
        index,
        scorer,
        page_rank,
        cache,
        judged,
        corpus_path,
        vectors,
        has_papers,
    })
}

fn load_vectors(config: &AppConfig, index: &InvertedIndex) -> Vectors {
    let documents = || index.all_documents().iter().map(|(&id, d)| (id, d.url.as_str()));
    let body = |id| index.body_text(id).to_string();
    let articles = usable(&config.vectors_path, |path| VectorIndex::load(path, documents()), VectorIndex::len);
    let mut passages = usable(
        &config.passage_vectors_path,
        |path| PassageVectors::load(path, documents(), body),
        PassageVectors::len,
    );
    // One question vector has to serve both.
    if let (Some(a), Some(p)) = (&articles, &passages)
        && a.model() != p.model()
    {
        tracing::warn!("passage vectors come from {}, article vectors from {}: ignored", p.model(), a.model());
        passages = None;
    }
    let vectors = Vectors { articles, passages };
    match vectors.model() {
        Some(model) => tracing::info!(
            "semantic search with {model}: {} of {} documents have an article vector, {} have passage vectors",
            vectors.articles.as_ref().map_or(0, VectorIndex::len),
            index.total_docs(),
            vectors.passages.as_ref().map_or(0, PassageVectors::len),
        ),
        None => tracing::info!("no vectors: keyword search only"),
    }
    vectors
}

fn usable<T>(path: &Path, load: impl Fn(&Path) -> crate::Result<T>, len: impl Fn(&T) -> usize) -> Option<T> {
    if !path.exists() {
        return None;
    }
    match load(path) {
        Ok(vectors) if len(&vectors) > 0 => Some(vectors),
        Ok(_) => {
            tracing::warn!("{} holds no vector of this corpus; run ai-search.bat update", path.display());
            None
        }
        Err(e) => {
            tracing::warn!("cannot read vectors {}: {e}", path.display());
            None
        }
    }
}
