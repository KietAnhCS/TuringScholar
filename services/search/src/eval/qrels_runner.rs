//! Evaluation on written queries with relevance labels: `data/eval/queries.json` holds the
//! queries, `data/eval/qrels.json` the labels.
//!
//! `pool` lists the documents to label, `tune` compares settings on the dev half of the queries,
//! `eval` reports every system on the held-out test half.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use indexmap::IndexMap;
use serde::Deserialize;

use super::harness::{EvaluationHarness, RankingConfig};
use super::metrics::Qrels;
use super::runner::{build_index, data_path};
use super::{metrics, pool, significance};
use crate::config::SemanticProps;
use crate::index::{InvertedIndex, SearchIndex};
use crate::model::DocId;
use crate::query::MatchRule;
use crate::ranking::{Bm25Scorer, TfIdfScorer, compute_page_rank};
use crate::semantic::{self, PassageVectors, VectorIndex};

const TOP_N: usize = pool::POOL_DEPTH;
const REPORT_PATH: &str = "data/written-queries.md";
const NO_ANSWER: &str = "no-answer";

/// The model the server uses, tuned on the dev half.
const MODEL: &str = "bge-m3";
const HYBRID: &str = "BM25F + vector bge-m3";
/// The same model, one vector for every passage.
const PASSAGES: &str = "bge-m3 theo đoạn";
/// Similarity cuts of the models it is compared with, chosen the same way.
const COMPARED: [(&str, f32); 2] = [("e5", 0.86), ("bkai", 0.45)];

const OLD: &str = "BM25F, chỉ cần trùng 1 từ (cũ)";
const CURRENT: &str = "BM25F, khớp phần lớn số từ";

#[derive(Debug, Deserialize)]
struct Query {
    group: String,
    split: String,
    query: String,
}

/// Article vectors and the vectors of the evaluation queries, from one model.
struct Vectors {
    name: String,
    index: semantic::Vectors,
    queries: HashMap<String, Vec<f32>>,
}

/// One way to answer a query. `lexical` without `vectors` is keyword search, both is hybrid.
struct System<'a> {
    label: String,
    lexical: Option<(&'a RankingConfig, MatchRule)>,
    vectors: Option<(&'a Vectors, SemanticProps)>,
}

impl System<'_> {
    fn search(&self, harness: &EvaluationHarness<'_>, index: &InvertedIndex, query: &str) -> Vec<String> {
        let lexical = self.lexical.map_or_else(Vec::new, |(config, rule)| {
            harness.search_ids(query, config, rule, semantic::LEXICAL_DEPTH)
        });
        let ids = match &self.vectors {
            None => lexical,
            Some((vectors, props)) => {
                let near: Vec<DocId> = vectors
                    .queries
                    .get(query)
                    .map_or_else(Vec::new, |v| {
                        vectors.index.nearest(v, semantic::DEPTH, props.min_similarity)
                    })
                    .into_iter()
                    .map(|(id, _)| id)
                    .collect();
                semantic::fuse(&lexical, &near, props.weight)
            }
        };
        ids.into_iter()
            .take(TOP_N)
            .filter_map(|id| index.document(id))
            .map(|d| d.url.clone())
            .collect()
    }
}

/// `data/vectors-<name>.json` with its `data/eval/query-vectors-<name>.json`, and the passage vectors.
fn load_vectors(index: &InvertedIndex) -> Vec<Vectors> {
    let mut found: Vec<Vectors> = std::iter::once(MODEL)
        .chain(COMPARED.map(|(name, _)| name))
        .filter_map(|name| {
            let documents = index
                .all_documents()
                .iter()
                .map(|(&id, d)| (id, d.url.as_str()));
            let vectors = VectorIndex::load(&data_path(&format!("data/vectors-{name}.json")), documents);
            let queries = std::fs::read(data_path(&format!("data/eval/query-vectors-{name}.json")));
            match (vectors, queries) {
                (Ok(vectors), Ok(queries)) => Some(Vectors {
                    name: name.to_owned(),
                    index: semantic::Vectors { articles: Some(vectors), passages: None },
                    queries: serde_json::from_slice(&queries).ok()?,
                }),
                _ => {
                    println!("  khong co vector {name}, bo qua");
                    None
                }
            }
        })
        .collect();
    let documents = index.all_documents().iter().map(|(&id, d)| (id, d.url.as_str()));
    let path = data_path(&format!("data/passages-{MODEL}.json"));
    let passages = PassageVectors::load(&path, documents, |id| index.body_text(id).to_string());
    if let (Ok(passages), Some(articles)) = (passages, found.iter().find(|v| v.name == MODEL)) {
        println!("  vector theo doan: {} bai", passages.len());
        let queries = articles.queries.clone();
        found.push(Vectors { name: PASSAGES.to_owned(), index: semantic::Vectors { articles: None, passages: Some(passages) }, queries });
    }
    found
}

/// Mean metrics of one system over some queries.
#[derive(Default)]
struct Score {
    ndcg: Vec<f64>,
    reciprocal_rank: Vec<f64>,
    precision: Vec<f64>,
    first: Vec<f64>,
    unjudged: usize,
}

impl Score {
    fn add(&mut self, ranked: &[String], labels: &Qrels) {
        self.ndcg.push(metrics::ndcg_at_k(ranked, labels, TOP_N));
        self.reciprocal_rank
            .push(metrics::reciprocal_rank(ranked, labels));
        self.precision
            .push(metrics::precision_at_k(ranked, labels, TOP_N));
        self.first.push(metrics::precision_at_k(ranked, labels, 1));
        self.unjudged += ranked.iter().filter(|url| !labels.contains_key(*url)).count();
    }
}

struct Experiment<'a> {
    harness: EvaluationHarness<'a>,
    index: &'a InvertedIndex,
    queries: Vec<Query>,
    qrels: IndexMap<String, Qrels>,
}

impl Experiment<'_> {
    fn score(&self, system: &System<'_>, keep: impl Fn(&Query) -> bool) -> Score {
        let mut score = Score::default();
        for query in self.queries.iter().filter(|q| q.group != NO_ANSWER && keep(q)) {
            let ranked = system.search(&self.harness, self.index, &query.query);
            match self.qrels.get(&query.query) {
                Some(labels) => score.add(&ranked, labels),
                None => score.add(&ranked, &Qrels::default()),
            }
        }
        score
    }

    /// Results shown for queries the corpus cannot answer: 0 is right, `TOP_N` is all junk.
    fn junk(&self, system: &System<'_>, keep: impl Fn(&Query) -> bool) -> f64 {
        let counts: Vec<f64> = self
            .queries
            .iter()
            .filter(|q| q.group == NO_ANSWER && keep(q))
            .map(|q| system.search(&self.harness, self.index, &q.query).len() as f64)
            .collect();
        metrics::mean(&counts)
    }
}

/// Program body; `args` are the positional arguments without the program name.
pub fn run(args: &[String]) -> crate::Result<()> {
    let mode = args.first().map_or("eval", String::as_str);
    let corpus_path = args
        .get(1)
        .map_or_else(|| data_path("data/crawled-documents.json"), PathBuf::from);
    let eval_dir = data_path("data/eval");
    let qrels_path = eval_dir.join("qrels.json");

    println!("Nap corpus {} ...", corpus_path.display());
    let docs = crate::storage::load_documents(&corpus_path)?;
    let doc_count = docs.len();
    let index = build_index(docs)?;
    let page_rank = Arc::new(compute_page_rank(index.all_documents()).scores);
    println!("  {doc_count} tai lieu, {} term", index.term_count());

    let queries: Vec<Query> = serde_json::from_slice(&std::fs::read(eval_dir.join("queries.json"))?)?;
    let vectors = load_vectors(&index);
    let bm25f = RankingConfig::production(CURRENT, &index, &page_rank);
    let bm25 = RankingConfig::of(
        "BM25 + PR + title",
        Box::new(Bm25Scorer::default()),
        page_rank.clone(),
        0.3,
        0.1,
    );
    let tfidf = RankingConfig::of(
        "TF-IDF + PR + title",
        Box::new(TfIdfScorer),
        page_rank.clone(),
        0.3,
        0.1,
    );

    let keyword = |label: &str, config, rule| System {
        label: label.to_owned(),
        lexical: Some((config, rule)),
        vectors: None,
    };
    let mut systems = vec![
        keyword(OLD, &bm25f, MatchRule::ANY),
        keyword(CURRENT, &bm25f, MatchRule::DEFAULT),
        keyword(&tfidf.label, &tfidf, MatchRule::DEFAULT),
        keyword(&bm25.label, &bm25, MatchRule::DEFAULT),
    ];
    for v in &vectors {
        let mut props = SemanticProps::default();
        if let Some(&(_, cut)) = COMPARED.iter().find(|(name, _)| *name == v.name) {
            props.min_similarity = cut;
        }
        systems.push(System {
            label: format!("Chỉ vector {}", v.name),
            lexical: None,
            vectors: Some((v, props)),
        });
        systems.push(System {
            label: format!("BM25F + vector {}", v.name),
            lexical: Some((&bm25f, MatchRule::DEFAULT)),
            vectors: Some((v, props)),
        });
    }

    let harness = EvaluationHarness::new(&index, &page_rank);
    if mode.eq_ignore_ascii_case("pool") {
        let labelled = pool::load_qrels(&qrels_path).unwrap_or_default();
        let texts: Vec<&str> = queries.iter().map(|q| q.query.as_str()).collect();
        let labels: Vec<&str> = systems.iter().map(|s| s.label.as_str()).collect();
        let pools = pool::build_pools(&index, &texts, &labels, &labelled, |at, query| {
            systems[at].search(&harness, &index, query)
        });
        let path = eval_dir.join("pool-to-label.json");
        pool::write_pools(&pools, &path)?;
        println!("\n{}", pool::summarise(&pools));
        println!("Da ghi pool vao {}", path.display());
        println!("Dien \"relevance\" (0 = khong lien quan, 1 = lien quan, 2 = dung cai can tim),");
        println!("luu thanh {} roi chay lai voi \"eval\".", qrels_path.display());
        return Ok(());
    }

    let experiment = Experiment {
        harness,
        index: &index,
        queries,
        qrels: pool::load_qrels(&qrels_path)?,
    };
    if mode.eq_ignore_ascii_case("tune") {
        for name in [MODEL, PASSAGES] {
            println!("\n== {name}");
            tune(&experiment, &bm25f, vectors.iter().find(|v| v.name == name));
        }
        return Ok(());
    }
    let report = report(&experiment, &systems, doc_count);
    crate::storage::write_atomic(Path::new(REPORT_PATH), |w| Ok(w.write_all(report.as_bytes())?))?;
    println!("\n{report}\nDa ghi bao cao vao {REPORT_PATH}");
    Ok(())
}

/// Dev half only, so the numbers in the report stay untouched by the choice.
fn tune(experiment: &Experiment<'_>, bm25f: &RankingConfig, vectors: Option<&Vectors>) {
    let dev = |q: &Query| q.split == "dev";
    let show = |name: String, system: &System<'_>| {
        let s = experiment.score(system, dev);
        println!(
            "{name:<34} nDCG {:.4} [{}]  MRR {:.4}  #1 {:.3}  rac {:.1}  chua gan nhan {}",
            metrics::mean(&s.ndcg),
            ["keyword", "paraphrase", "typed", "crosslingual"]
                .map(|g| {
                    let group = experiment.score(system, |q| dev(q) && q.group == g);
                    format!("{:.2}", metrics::mean(&group.ndcg))
                })
                .join(" "),
            metrics::mean(&s.reciprocal_rank),
            metrics::mean(&s.first),
            experiment.junk(system, dev),
            s.unjudged
        );
    };
    let system = |rule, vectors| System {
        label: String::new(),
        lexical: Some((bm25f, rule)),
        vectors,
    };
    for min_weight in [0.0, 0.5, 0.6, 0.7, 0.8, 0.9] {
        for relaxed_weight in [0.0, 0.4, 0.5, 0.6] {
            if relaxed_weight <= min_weight {
                // A zero weight still needs a majority, unlike `MatchRule::ANY`.
                let rule = MatchRule {
                    min_weight: f64::max(min_weight, 0.01),
                    relaxed_weight,
                };
                show(format!("khop {min_weight} / noi long {relaxed_weight}"), &system(rule, None));
            }
        }
    }
    let Some(vectors) = vectors else { return };
    for min_similarity in [0.0, 0.45, 0.50, 0.55, 0.60] {
        let props = SemanticProps {
            min_similarity,
            weight: 1.0,
            ..Default::default()
        };
        let only = System {
            label: String::new(),
            lexical: None,
            vectors: Some((vectors, props)),
        };
        show(format!("chi vector cosine >= {min_similarity}"), &only);
    }
    for min_similarity in [0.0, 0.45, 0.48, 0.50, 0.52, 0.55, 0.60] {
        for weight in [0.5, 1.0, 1.5, 2.0] {
            let props = SemanticProps {
                min_similarity,
                weight,
                ..Default::default()
            };
            show(
                format!("ghep cosine >= {min_similarity} trong so {weight}"),
                &system(MatchRule::DEFAULT, Some((vectors, props))),
            );
        }
    }
}

fn report(experiment: &Experiment<'_>, systems: &[System<'_>], doc_count: usize) -> String {
    let test = |q: &Query| q.split == "test";
    let answerable = |split: &str| {
        experiment
            .queries
            .iter()
            .filter(|q| q.group != NO_ANSWER && q.split == split)
            .count()
    };
    let mut out = format!(
        "# Đánh giá bằng câu hỏi viết tay\n\n\
         > Sinh tự động bởi `services/search/src/eval/qrels_runner.rs`. Đừng sửa tay.\n\n\
         - Corpus: {doc_count} bài báo. Câu hỏi: `data/eval/queries.json`, nhãn: `data/eval/qrels.json`.\n\
         - Câu hỏi và nhãn do AI (Claude) soạn, chưa có người kiểm lại.\n\
         - {} câu dev dùng để chọn tham số, {} câu test dưới đây không dùng để chọn.\n\
         - Nhãn theo kiểu pooling của TREC: gán phần hợp của top-{TOP_N} từ mọi hệ thống trong bảng.\n\n\
         ## Kết quả trên tập test\n\n\
         | Hệ thống | nDCG@{TOP_N} | MRR@{TOP_N} | P@{TOP_N} | Kết quả đầu đúng | Số kết quả rác khi kho không có bài | Chưa gán nhãn |\n\
         |---|---|---|---|---|---|---|\n",
        answerable("dev"),
        answerable("test")
    );
    let scores: Vec<Score> = systems.iter().map(|s| experiment.score(s, test)).collect();
    for (system, s) in systems.iter().zip(&scores) {
        let _ = writeln!(
            out,
            "| {} | {:.3} | {:.3} | {:.3} | {:.1}% | {:.1} / {TOP_N} | {} |",
            system.label,
            metrics::mean(&s.ndcg),
            metrics::mean(&s.reciprocal_rank),
            metrics::mean(&s.precision),
            metrics::mean(&s.first) * 100.0,
            experiment.junk(system, |_| true),
            s.unjudged
        );
    }
    out.push_str("\nCột \"rác\" tính trên mọi câu thuộc nhóm không có đáp án, cả dev lẫn test.\n");

    let mut groups: Vec<&str> = Vec::new();
    let mut seen = HashSet::new();
    for q in &experiment.queries {
        if q.group != NO_ANSWER && seen.insert(q.group.as_str()) {
            groups.push(&q.group);
        }
    }
    let _ = write!(out, "\n## nDCG@{TOP_N} theo nhóm câu hỏi (test)\n\n| Hệ thống |");
    for group in &groups {
        let n = experiment
            .queries
            .iter()
            .filter(|q| q.group == *group && test(q))
            .count();
        let _ = write!(out, " {group} ({n}) |");
    }
    let _ = writeln!(out, "\n|---|{}", "---|".repeat(groups.len()));
    for system in systems {
        let _ = write!(out, "| {} |", system.label);
        for group in &groups {
            let s = experiment.score(system, |q| test(q) && q.group == *group);
            let _ = write!(out, " {:.3} |", metrics::mean(&s.ndcg));
        }
        out.push('\n');
    }

    out.push_str(
        "\n## Kiểm định trên nDCG (test)\n\n\
         | So sánh (A với B) | Chênh lệch | KTC 95 % | p (t-test) | p (hoán vị) | Kết luận |\n|---|---|---|---|---|---|\n",
    );
    let at = |label: &str| systems.iter().position(|s| s.label == label);
    for (a, b) in [
        (CURRENT, OLD),
        (HYBRID, CURRENT),
        (HYBRID, OLD),
        (HYBRID, "BM25F + vector e5"),
        (HYBRID, "BM25F + vector bkai"),
        (HYBRID, "BM25F + vector bge-m3 theo đoạn"),
    ] {
        let (Some(i), Some(j)) = (at(a), at(b)) else {
            continue;
        };
        let Ok(t) = significance::paired_test(&scores[i].ndcg, &scores[j].ndcg) else {
            continue;
        };
        let verdict = if t.tests_disagree() {
            "hai kiểm định không đồng ý"
        } else if t.is_significant() {
            "**có ý nghĩa**"
        } else {
            "chưa kết luận được"
        };
        let _ = writeln!(
            out,
            "| {a} **vs** {b} | {:+.3} | [{:+.3}, {:+.3}] | {:.4} | {:.4} | {verdict} |",
            t.mean_difference,
            t.confidence_low,
            t.confidence_high,
            t.p_value_t_test,
            t.p_value_randomization
        );
    }
    out
}
