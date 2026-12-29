
//! Spring-shaped errors, and the request parameter conventions shared by the handlers.

use std::collections::HashMap;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use chrono::{SecondsFormat, Utc};
use serde::Serialize;

#[derive(Serialize)]
struct ErrorBody<'a> {
    timestamp: String,
    status: u16,
    error: &'a str,
    path: &'a str,
}

/// Spring-shaped body: `{timestamp, status, error, path}`.
pub fn error_response(status: StatusCode, path: &str) -> Response {
    let body = ErrorBody {
        timestamp: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        status: status.as_u16(),
        error: status.canonical_reason().unwrap_or("Error"),
        path,
    };
    (status, Json(body)).into_response()
}

/// Missing or empty: `default`. `None`: not a 32-bit integer.
pub(super) fn int_param(params: &HashMap<String, String>, key: &str, default: i32) -> Option<i32> {
    let value: String = params.get(key).map_or_else(String::new, |v| {
        v.chars().filter(|c| !c.is_whitespace()).collect()
    });
    if value.is_empty() {
        Some(default)
    } else {
        value.parse().ok()
    }
}

/// Spring boolean conversion.
pub(super) fn bool_param(
    params: &HashMap<String, String>,
    key: &str,
    default: bool,
) -> Option<bool> {
    let value = params.get(key).map_or("", |v| v.trim());
    match value.to_ascii_lowercase().as_str() {
        "" => Some(default),
        "true" | "on" | "yes" | "1" => Some(true),
        "false" | "off" | "no" | "0" => Some(false),
        _ => None,
    }
}

/// Runs index work off the async workers.
pub(super) async fn blocking<T: Serialize + Send + 'static>(
    path: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Response {
    match tokio::task::spawn_blocking(work).await {
        Ok(body) => Json(body).into_response(),
        Err(e) => {
            tracing::error!("{path} failed: {e}");
            error_response(StatusCode::INTERNAL_SERVER_ERROR, path)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameters() {
        let p = |v: &str| HashMap::from([("k".to_owned(), v.to_owned())]);
        assert_eq!(int_param(&HashMap::new(), "k", 7), Some(7));
        assert_eq!(int_param(&p(""), "k", 7), Some(7));
        assert_eq!(int_param(&p(" -3 "), "k", 7), Some(-3));
        assert_eq!(int_param(&p("x"), "k", 7), None);
        assert_eq!(int_param(&p("2147483648"), "k", 7), None);
        assert_eq!(bool_param(&p("ON"), "k", false), Some(true));
        assert_eq!(bool_param(&p("0"), "k", true), Some(false));
        assert_eq!(bool_param(&p("maybe"), "k", true), None);
    }
}
