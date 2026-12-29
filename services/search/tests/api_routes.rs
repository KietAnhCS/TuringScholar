//! Port of `SearchEngineFacadeApiTest`, plus the error and CORS contracts.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use vnsearch::api::router;
use vnsearch::config::AppConfig;
use vnsearch::service::engine;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

fn config(dir: &std::path::Path, corpus: &str) -> Arc<AppConfig> {
    let env = HashMap::from([
        (
            "APP_INDEX_PATH",
            dir.join("index.json").display().to_string(),
        ),
        ("APP_CRAWLER_DATA_PATH", corpus.to_owned()),
        (
            "APP_CRAWLER_FALLBACK_DATA_PATH",
            dir.join("none.json").display().to_string(),
        ),
        (
            "APP_SEED_PATH",
            dir.join("none-seed.json").display().to_string(),
        ),
    ]);
    Arc::new(AppConfig::from_lookup(|k| env.get(k).cloned(), "").unwrap())
}

fn app() -> Router {
    static DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
    static APP: OnceLock<Router> = OnceLock::new();
    APP.get_or_init(|| {
        let dir = DIR.get_or_init(|| tempfile::tempdir().unwrap());
        let corpus = dir.path().join("corpus.json");
        std::fs::copy(format!("{FIXTURES}/test-crawled-documents.json"), &corpus).unwrap();
        let config = config(dir.path(), &corpus.display().to_string());
        // Built on another thread: tests call this from inside a runtime.
        std::thread::scope(|s| {
            s.spawn(|| {
                let state = engine::build(config.clone()).unwrap();
                router(state, &config.cors_origins)
            })
            .join()
            .unwrap()
        })
    })
    .clone()
}

async fn send(app: Router, request: Request<Body>) -> (StatusCode, axum::http::HeaderMap, String) {
    let response = app.oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    (
        parts.status,
        parts.headers,
        String::from_utf8(bytes.to_vec()).unwrap(),
    )
}

async fn get(path: &str) -> (StatusCode, Value) {
    let (status, _, body) = send(app(), Request::get(path).body(Body::empty()).unwrap()).await;
    (status, serde_json::from_str(&body).unwrap())
}

/// "máy tính"
const MAY_TINH: &str = "m%C3%A1y%20t%C3%ADnh";

#[tokio::test]
async fn search_returns_matches_with_snippet_and_scores() {
    let (status, body) = get(&format!("/api/search?q={MAY_TINH}&page=1&size=10")).await;
    assert_eq!(status, StatusCode::OK);
    let text = body.to_string();
    assert!(
        text.contains("test.local/a") && text.contains("<mark>"),
        "{text}"
    );
    let first = &body["results"][0];
    assert!(first["score"].is_number() && first["pageRankScore"].is_number());
    assert!(!text.contains("tfidfScore"));
    assert_eq!((&body["page"], &body["pageSize"]), (&json!(1), &json!(10)));
    assert!(body.get("diagnostics").is_none());
}

#[tokio::test]
async fn passages_come_with_their_source() {
    let (status, body) = get(&format!("/api/passages?q={MAY_TINH}%20bao%20nhi%C3%AAu&limit=1")).await;
    assert_eq!(status, StatusCode::OK);
    let passages = body["passages"].as_array().unwrap();
    assert_eq!(passages.len(), 1);
    let first = &passages[0];
    assert_eq!((&first["url"], &first["position"]), (&json!("https://test.local/a"), &json!(0)));
    assert!(first["text"].as_str().unwrap().contains("Máy tính"), "{first}");
    let score = first["score"].as_f64().unwrap();
    assert!(score > 0.0 && score <= 1.0);
    assert!(first["crawledAt"].is_string() && first.get("publishedAt").is_none());

    let (_, body) = get("/api/passages?q=khongtontai12345").await;
    assert_eq!(body["passages"], json!([]));
    for path in ["/api/passages", "/api/passages?q=%20", "/api/passages?q=a&limit=x"] {
        assert_eq!(get(path).await.0, StatusCode::BAD_REQUEST, "{path}");
    }
}

#[tokio::test]
async fn search_parameters() {
    let (_, body) = get("/api/search?q=khongtontai12345").await;
    assert_eq!(body["totalResults"], 0);
    let (status, body) = get("/api/search?q=%20Test%20&page=0&size=500").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (&body["query"], &body["page"], &body["pageSize"]),
        (&json!("Test"), &json!(1), &json!(20))
    );
    for path in [
        "/api/search",
        "/api/search?q=a&page=x",
        "/api/search?q=a&debug=maybe",
    ] {
        let (status, body) = get(path).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
        assert_eq!(
            (&body["status"], &body["error"], &body["path"]),
            (&json!(400), &json!("Bad Request"), &json!("/api/search"))
        );
    }
}

#[tokio::test]
async fn diagnostics_bypass_cache_and_keep_result_order() {
    let plain = get(&format!("/api/search?q={MAY_TINH}&size=2")).await.1;
    let debug = get(&format!("/api/search?q={MAY_TINH}&size=2&debug=true"))
        .await
        .1;
    assert_eq!(plain["results"], debug["results"]);
    let report = &debug["diagnostics"];
    assert_eq!(report["cacheBypassed"], true);
    assert_eq!(report["normalizedQuery"], "máy tính");
    assert!(report["fieldIndexMatchCounts"]["title"].as_u64().unwrap() > 0);
    assert!(report["candidateCountAfterFiltering"].as_u64().unwrap() >= 1);
    assert!(report["documents"][0]["scores"]["tier"].as_u64().unwrap() > 0);
    let again = get(&format!("/api/search?q={MAY_TINH}&size=2")).await.1;
    assert!(again.get("diagnostics").is_none());
}

#[tokio::test]
async fn suggest_and_health() {
    let (status, body) = get("/api/suggest?prefix=c%C3%B4ng&limit=5").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["suggestions"].is_array());
    assert_eq!(
        get("/api/suggest?q=%20").await.1,
        json!({"suggestions": []})
    );

    let (status, body) = get("/api/health").await;
    assert_eq!((status, &body["status"]), (StatusCode::OK, &json!("UP")));
}

#[tokio::test]
async fn unknown_routes_methods_and_cors() {
    assert_eq!(get("/api/admin/stats").await.0, StatusCode::NOT_FOUND);
    let post = Request::post("/api/health").body(Body::empty()).unwrap();
    assert_eq!(send(app(), post).await.0, StatusCode::METHOD_NOT_ALLOWED);

    for (origin, allowed) in [
        ("http://tauri.localhost", true),
        ("http://localhost:5173", true),
        ("http://evil.example", false),
    ] {
        let preflight = Request::builder()
            .method(Method::OPTIONS)
            .uri("/api/search")
            .header(header::ORIGIN, origin)
            .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
            .body(Body::empty())
            .unwrap();
        let headers = send(app(), preflight).await.1;
        assert_eq!(
            headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN),
            allowed,
            "{origin}"
        );
    }
}

#[tokio::test]
async fn empty_index_is_out_of_service() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path(), &format!("{FIXTURES}/empty-corpus.json"));
    let app = tokio::task::spawn_blocking(move || {
        router(engine::build(config.clone()).unwrap(), &config.cors_origins)
    })
    .await
    .unwrap();
    let (status, _, body) = send(
        app,
        Request::get("/api/health").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body, r#"{"status":"OUT_OF_SERVICE","indexedDocuments":0}"#);
}
