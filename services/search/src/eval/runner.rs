
//! Known-item experiment over 12 ranking configurations; writes a Markdown report.
//! Numbers and tables follow the Java runner. The prose is shorter and describes the
//! multiplicative decorators that the code really applies.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use super::harness::{EvaluationHarness, RankingConfig};
use super::known_item::{KnownItemQuery, KnownItemQueryGenerator, MAX_DF_RATIO, MIN_DF};
use super::{metrics, significance};
use crate::index::{InvertedIndex, SearchIndex, VietnameseTokenizer};
use crate::model::{DocId, WebDocument};
use crate::query::{QueryParser, resolve};
use crate::ranking::{Bm25Scorer, RelevanceScorer, ResultRanker, TfIdfScorer, compute_page_rank};

const TOP_N: usize = 10;
const TERMS_PER_QUERY: usize = 3;
const SEED: i64 = 42;

const TFIDF_BARE: &str = "TF-IDF thuần";
const BM25_BARE: &str = "BM25 thuần";
const TFIDF_TITLE: &str = "TF-IDF + title";
const TFIDF_PR: &str = "TF-IDF + PageRank";
const TFIDF_FULL: &str = "TF-IDF + PR + title";
const CURRENT: &str = "BM25F (đang dùng)";

/// A default data path; falls back to `../search/` when run from elsewhere, like `AppConfig`.
pub(super) fn data_path(default: &str) -> PathBuf {
    let fallback = Path::new("../search").join(default);
    let parent_exists = |p: &Path| p.parent().is_some_and(Path::exists);
    if !parent_exists(Path::new(default)) && parent_exists(&fallback) {
        fallback
    } else {
        PathBuf::from(default)
    }
}

/// Indexes in doc id order, keeping the corpus ids.
pub(super) fn build_index(mut docs: Vec<WebDocument>) -> crate::Result<InvertedIndex> {
    docs.sort_by_key(|d| d.doc_id);
    let mut index = InvertedIndex::new(Arc::new(VietnameseTokenizer::new()));
    for doc in &docs {
        index.add_document(doc).map_err(crate::Error::other)?;
    }
    Ok(index)
}

fn bare(bm25: bool) -> Box<dyn RelevanceScorer> {
    if bm25 {
        Box::new(Bm25Scorer::default())
    } else {
        Box::new(TfIdfScorer)
    }
}

fn build_configs(
    index: &InvertedIndex,
    page_rank: &Arc<HashMap<DocId, f64>>,
) -> Vec<RankingConfig> {
    let of = |label: &str, bm25: bool, beta: f64, gamma: f64| {
        RankingConfig::of(label, bare(bm25), page_rank.clone(), beta, gamma)
    };
    let mut configs = vec![
        RankingConfig::production(CURRENT, index, page_rank),
        of(TFIDF_BARE, false, 0.0, 0.0),
        of(BM25_BARE, true, 0.0, 0.0),
        of(TFIDF_TITLE, false, 0.0, 0.1),
        of(TFIDF_PR, false, 0.3, 0.0),
        of(TFIDF_FULL, false, 0.3, 0.1),
    ];
    for beta in [0.05, 0.10, 0.20, 0.50, 0.80] {
        configs.push(of(&format!("TF-IDF beta={beta:.2}"), false, beta, 0.1));
    }
    configs.push(of("BM25 + PR + title", true, 0.3, 0.1));
    configs
}

struct ConfigResult {
    label: String,
    mrr: f64,
    success1: f64,
    success5: f64,
    success10: f64,
    avg_query_ms: f64,
    reciprocal_ranks: Vec<f64>,
}

fn evaluate(
    harness: &EvaluationHarness<'_>,
    config: &RankingConfig,
    queries: &[KnownItemQuery],
) -> ConfigResult {
    let mut reciprocal_ranks = Vec::with_capacity(queries.len());
    let mut hits = [0.0f64; 3];
    let mut nanos = 0u128;
    for query in queries {
        let start = Instant::now();
        let ranked = harness.search(&query.query_text, config, TOP_N);
        nanos += start.elapsed().as_nanos();

        reciprocal_ranks.push(metrics::reciprocal_rank_of(&ranked, &query.target_url));
        for (hit, k) in hits.iter_mut().zip([1, 5, 10]) {
            *hit += metrics::success_at_k(&ranked, &query.target_url, k);
        }
    }
    let n = queries.len() as f64;
    ConfigResult {
        label: config.label.clone(),
        mrr: metrics::mean_reciprocal_rank(&reciprocal_ranks),
        success1: hits[0] / n,
        success5: hits[1] / n,
        success10: hits[2] / n,
        avg_query_ms: nanos as f64 / 1e6 / n,
        reciprocal_ranks,
    }
}

/// First configuration with the highest MRR.
fn best(results: &[ConfigResult]) -> &ConfigResult {
    results
        .iter()
        .fold(&results[0], |b, r| if r.mrr > b.mrr { r } else { b })
}

fn find<'a>(results: &'a [ConfigResult], label: &str) -> Option<&'a ConfigResult> {
    results.iter().find(|r| r.label == label)
}

fn render_table(results: &[ConfigResult]) -> String {
    let top = best(results);
    let mut out = String::from(
        "| Cấu hình xếp hạng | MRR | Success@1 | Success@5 | Success@10 | ms/truy vấn |\n|---|---|---|---|---|---|\n",
    );
    for r in results {
        let bold = if std::ptr::eq(r, top) { "**" } else { "" };
        let _ = writeln!(
            out,
            "| {bold}{}{bold} | {bold}{:.4}{bold} | {:.1}% | {:.1}% | {:.1}% | {:.2} |",
            r.label,
            r.mrr,
            r.success1 * 100.0,
            r.success5 * 100.0,
            r.success10 * 100.0,
            r.avg_query_ms
        );
    }
    out
}

/// A tiny p-value is shown as a bound: 100 000 permutations cannot resolve "0".
fn format_p(p: f64) -> String {
    if p < 1e-4 {
        "< 0,0001".into()
    } else {
        format!("{p:.4}").replace('.', ",")
    }
}

/// Only pairs with a prior hypothesis, to limit multiple comparisons.
fn render_significance(results: &[ConfigResult]) -> String {
    let pairs = [
        (BM25_BARE, TFIDF_BARE),
        (TFIDF_TITLE, TFIDF_BARE),
        (TFIDF_PR, TFIDF_BARE),
        (CURRENT, TFIDF_BARE),
        (CURRENT, BM25_BARE),
        (CURRENT, TFIDF_FULL),
    ];
    let mut out = String::from(
        "## 4. Kiểm định ý nghĩa thống kê\n\n\
         Kiểm định theo cặp trên reciprocal rank của từng truy vấn: paired t-test và hoán vị dấu\n\
         (100.000 lần, seed 42). Chỉ kết luận \"có ý nghĩa\" khi cả hai cùng p < 0,05.\n\n\
         | So sánh (A với B) | ΔMRR | KTC 95 % | p (t-test) | p (hoán vị) | Kết luận |\n\
         |---|---|---|---|---|---|\n",
    );
    for (first, second) in pairs {
        let (Some(a), Some(b)) = (find(results, first), find(results, second)) else {
            continue;
        };
        let Ok(test) = significance::paired_test(&a.reciprocal_ranks, &b.reciprocal_ranks) else {
            continue;
        };
        let verdict = if test.tests_disagree() {
            "hai kiểm định **không đồng ý**"
        } else if test.is_significant() {
            "**có ý nghĩa**"
        } else {
            "**chưa kết luận được**"
        };
        let _ = writeln!(
            out,
            "| {first} **vs** {second} | {:+.4} | [{:+.4}, {:+.4}] | {} | {} | {verdict} |",
            test.mean_difference,
            test.confidence_low,
            test.confidence_high,
            format_p(test.p_value_t_test),
            format_p(test.p_value_randomization)
        );
    }
    out.push_str("\n\"Chưa kết luận được\" không có nghĩa là hai cấu hình ngang nhau.\n");
    out
}

/// Size of the bare TF-IDF score and of raw PageRank over the top results.
fn analyse_score_scales(
    index: &InvertedIndex,
    page_rank: &Arc<HashMap<DocId, f64>>,
    queries: &[KnownItemQuery],
) -> String {
    let config = RankingConfig::of("thang đo", bare(false), page_rank.clone(), 0.3, 0.1);
    let parser = QueryParser::default();
    let ranker = ResultRanker::default();
    let tfidf = TfIdfScorer;

    let (mut sum_tfidf, mut sum_pr, mut max_tfidf, mut max_pr) = (0.0, 0.0, 0.0f64, 0.0f64);
    let mut samples = 0usize;
    for query in queries {
        let parsed = parser.parse(&query.query_text);
        let resolved = resolve(index, &parsed, true);
        if resolved.candidate_doc_ids.is_empty() {
            continue;
        }
        for result in ranker.rank(
            &resolved.candidate_doc_ids,
            &resolved.query_term_frequency,
            index,
            config.scorer.as_ref(),
            page_rank,
            TOP_N,
            "",
        ) {
            let doc_id = result.document.doc_id;
            let score = tfidf.score(&resolved.query_term_frequency, doc_id, index);
            sum_tfidf += score;
            sum_pr += result.page_rank_score;
            max_tfidf = max_tfidf.max(score);
            max_pr = max_pr.max(result.page_rank_score);
            samples += 1;
        }
    }
    if samples == 0 {
        return String::new();
    }
    format!(
        "## 7. Thang đo của các thành phần điểm\n\n\
         Đo trên {samples} cặp (truy vấn, kết quả top-{TOP_N}):\n\n\
         | Thành phần | Trung bình | Lớn nhất |\n|---|---|---|\n\
         | TF-IDF cosine (chưa bọc) | {:.6} | {max_tfidf:.6} |\n\
         | PageRank thô | {:.8} | {max_pr:.8} |\n\n\
         Hai đại lượng lệch thang đo, nhưng điểm cuối không cộng chúng với nhau: các decorator\n\
         **nhân** điểm gốc, `score·(1 + β·normLogPR)` và `score·(1 + γ·titleRatio)`. Vì vậy β là\n\
         mức tăng tương đối tối đa, không phải tỷ lệ đóng góp của PageRank.\n",
        sum_tfidf / samples as f64,
        sum_pr / samples as f64,
    )
}

struct Corpus {
    path: String,
    docs: usize,
    terms: usize,
    average_length: f64,
    index_seconds: f64,
    iterations: usize,
    page_rank_seconds: f64,
}

fn build_report(corpus: &Corpus, queries: &[KnownItemQuery], results: &[ConfigResult]) -> String {
    let mut out = format!(
        "# Đánh giá chất lượng tìm kiếm (bản Rust)\n\n\
         > Sinh tự động bởi `services/search/src/eval/runner.rs`. Đừng sửa tay.\n\n\
         ```bash\ncargo run --release --bin eval -- {} {}\n```\n\n\
         ## 1. Phương pháp\n\n\
         Known-item search: chọn trước một tài liệu, sinh truy vấn từ {TERMS_PER_QUERY} term có\n\
         TF-IDF cao nhất của tiêu đề và mô tả (term trong tiêu đề nhân đôi, {MIN_DF} ≤ df ≤ {:.0}% số\n\
         tài liệu), và tài liệu đó là đáp án đúng duy nhất. Độ đo: MRR@{TOP_N} và Success@k.\n\n",
        corpus.path,
        queries.len(),
        MAX_DF_RATIO * 100.0
    );
    let _ = write!(
        out,
        "## 2. Corpus\n\n| Thông số | Giá trị |\n|---|---|\n\
         | Số tài liệu | {} |\n| Số term phân biệt | {} |\n| Độ dài tài liệu trung bình | {:.1} token |\n\
         | Thời gian dựng chỉ mục | {:.1} giây |\n| Số vòng lặp PageRank | {} |\n\
         | Thời gian tính PageRank | {:.1} giây |\n| Số truy vấn | {} |\n| Seed | {SEED} |\n\n\
         | Ví dụ truy vấn | Tài liệu đích |\n|---|---|\n",
        corpus.docs,
        corpus.terms,
        corpus.average_length,
        corpus.index_seconds,
        corpus.iterations,
        corpus.page_rank_seconds,
        queries.len()
    );
    for q in queries.iter().take(5) {
        let _ = writeln!(out, "| `{}` | {} |", q.query_text, q.target_url);
    }
    let _ = write!(out, "\n## 3. Kết quả\n\n{}\n", render_table(results));
    out.push_str(&render_significance(results));

    let top = best(results);
    let mrr_of = |label| find(results, label).map_or(0.0, |r| r.mrr);
    let _ = write!(
        out,
        "\n## 5. Số liệu chính\n\n\
         - BM25 thuần: MRR {:.4}; TF-IDF thuần: {:.4}.\n\
         - Cấu hình đang dùng: MRR {:.4}; thêm riêng PageRank: {:.4}; thêm riêng title: {:.4}.\n\
         - Cao nhất trong {} cấu hình: **{}** (MRR {:.4}, Success@1 {:.1}%).\n\n",
        mrr_of(BM25_BARE),
        mrr_of(TFIDF_BARE),
        mrr_of(CURRENT),
        mrr_of(TFIDF_PR),
        mrr_of(TFIDF_TITLE),
        results.len(),
        top.label,
        top.mrr,
        top.success1 * 100.0
    );
    out.push_str(
        "## 6. Hạn chế\n\n\
         1. Mỗi truy vấn chỉ có một tài liệu đúng, nên không đo được truy vấn khám phá và bất lợi\n\
            cho tín hiệu uy tín như PageRank.\n\
         2. Truy vấn sinh máy từ chính tài liệu, không giống hẳn cách người thật gõ.\n\
         3. Lỗi tách từ giống nhau ở cả truy vấn lẫn tài liệu sẽ không bị phát hiện.\n\
         4. Cần nhãn do người gán (`qrels_eval`) để tính nDCG/MAP.\n\
         5. Cột ms/truy vấn chỉ để tham khảo.\n",
    );
    out
}

/// Program body; `args` are the positional arguments without the program name.
pub fn run(args: &[String]) -> crate::Result<()> {
    let corpus_path = args
        .first()
        .map_or_else(|| data_path("data/crawled-documents.json"), PathBuf::from);
    let num_queries: usize = match args.get(1) {
        Some(v) => v
            .parse()
            .map_err(|_| crate::Error::InvalidArgument(format!("invalid query count: {v:?}")))?,
        None => 200,
    };
    let report_path = PathBuf::from(
        args.get(2)
            .map_or("data/known-item.md", String::as_str),
    );

    println!("Nap corpus tu {} ...", corpus_path.display());
    let docs = crate::storage::load_documents(&corpus_path)?;
    let doc_count = docs.len();
    println!("  {doc_count} tai lieu");

    println!("Dung chi muc dao ...");
    let start = Instant::now();
    let index = build_index(docs)?;
    let index_seconds = start.elapsed().as_secs_f64();
    println!(
        "  {} term, {:.1} token/tai lieu, mat {index_seconds:.1}s",
        index.term_count(),
        index.average_doc_length()
    );

    println!("Tinh PageRank ...");
    let start = Instant::now();
    let page_rank = compute_page_rank(index.all_documents());
    let page_rank_seconds = start.elapsed().as_secs_f64();
    println!(
        "  hoi tu sau {} vong lap, mat {page_rank_seconds:.1}s",
        page_rank.iterations
    );
    let iterations = page_rank.iterations;
    let scores = Arc::new(page_rank.scores);

    println!("Sinh {num_queries} truy van known-item ...");
    let queries = KnownItemQueryGenerator::new(Arc::new(VietnameseTokenizer::new())).generate(
        &index,
        num_queries,
        TERMS_PER_QUERY,
        SEED,
    );
    println!("  sinh duoc {} truy van", queries.len());
    if queries.is_empty() {
        return Err(crate::Error::Other(
            "Khong sinh duoc truy van nao - kiem tra lai corpus.".into(),
        ));
    }

    let harness = EvaluationHarness::new(&index, &scores);
    let results: Vec<ConfigResult> = build_configs(&index, &scores)
        .iter()
        .map(|config| {
            println!("Danh gia: {} ...", config.label);
            evaluate(&harness, config, &queries)
        })
        .collect();

    let scales = analyse_score_scales(&index, &scores, &queries);
    println!("{scales}");

    let corpus = Corpus {
        path: corpus_path.display().to_string(),
        docs: doc_count,
        terms: index.term_count(),
        average_length: index.average_doc_length(),
        index_seconds,
        iterations,
        page_rank_seconds,
    };
    let report = format!("{}\n{scales}", build_report(&corpus, &queries, &results));
    crate::storage::write_atomic(&report_path, |w| Ok(w.write_all(report.as_bytes())?))?;

    println!("\n{}", render_table(&results));
    println!("Da ghi bao cao day du vao {}", report_path.display());
    Ok(())
}
