//! Chính sách URL (cổng của `legacy/desktop-app/src/main/urlPolicy.ts`). Chủ: F3.
//!
//! Ranh giới bảo mật: danh sách CHO PHÉP (http/https), mọi thứ khác bị từ chối.
use tauri::Url;

/// Trang chủ nội bộ, do renderer vẽ.
pub const HOME_URL: &str = "vnsearch://home";
pub const MIN_ZOOM: f64 = 0.25;
pub const MAX_ZOOM: f64 = 5.0;

/// Host mà Tauri dùng để phục vụ giao diện app và IPC; thẻ web không được nạp.
const APP_HOSTS: [&str; 3] = ["tauri.localhost", "ipc.localhost", "asset.localhost"];

/// URL được phép mở trong thẻ (http/https hoặc [`HOME_URL`]), `None` nếu bị từ chối.
pub fn resolve_navigable(input: &str) -> Option<String> {
    // `String.prototype.trim` của JS bỏ cả BOM.
    let trimmed = input.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == HOME_URL {
        return Some(HOME_URL.to_string());
    }

    // `scheme:phần-còn-lại`. Không có `//` thì là scheme trần (`javascript:`,
    // `data:`…) và bị loại, trừ khi theo sau là chữ số (`localhost:8080`).
    let candidate = match split_scheme(trimmed) {
        Some(rest) if rest.starts_with("//") => trimmed.to_string(),
        Some(rest) if !rest.starts_with(|c: char| c.is_ascii_digit()) => return None,
        _ => format!("https://{trimmed}"),
    };

    let parsed = Url::parse(&candidate).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?.trim_end_matches('.');
    if host.is_empty() || APP_HOSTS.contains(&host) {
        return None;
    }
    Some(parsed.into())
}

/// Phần sau dấu `:` nếu chuỗi bắt đầu bằng một scheme.
fn split_scheme(input: &str) -> Option<&str> {
    let (scheme, rest) = input.split_once(':')?;
    let valid = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
    valid.then_some(rest)
}

/// Ép hệ số phóng to về dải hợp lệ; giá trị không hữu hạn thành 1.
pub fn clamp_zoom_factor(factor: f64) -> f64 {
    if factor.is_finite() {
        factor.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rejected(inputs: &[&str]) {
        for input in inputs {
            assert_eq!(resolve_navigable(input), None, "{input:?}");
        }
    }

    fn resolves(cases: &[(&str, &str)]) {
        for (input, expected) in cases {
            assert_eq!(
                resolve_navigable(input).as_deref(),
                Some(*expected),
                "{input:?}"
            );
        }
    }

    #[test]
    fn rejects_file() {
        rejected(&[
            "file:///C:/Users/kelly/.ssh/id_rsa",
            "file:///etc/passwd",
            "file://may-chu-noi-bo/o-chia-se",
        ]);
    }

    #[test]
    fn rejects_schemes_without_slashes() {
        rejected(&[
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "mailto:ai-do@vi-du.com",
            "vbscript:msgbox(1)",
            "about:blank",
        ]);
    }

    #[test]
    fn rejects_uppercase_and_padded_variants() {
        rejected(&["FILE:///C:/Windows/win.ini", "  JavaScript:alert(1)  "]);
    }

    #[test]
    fn rejects_browser_internal_schemes() {
        rejected(&[
            "chrome://settings",
            "devtools://devtools/bundled/inspector.html",
            "blob:https://vi-du.com/abc-123",
            "tauri://localhost/index.html",
        ]);
    }

    #[test]
    fn rejects_empty_input() {
        rejected(&["", "   ", "\u{feff}"]);
    }

    #[test]
    fn rejects_urls_without_host() {
        rejected(&["http://", "https://"]);
        // WHATWG gộp ba dấu gạch chéo: phần sau trở thành host thật.
        resolves(&[("http:///chi-co-duong-dan", "http://chi-co-duong-dan/")]);
    }

    #[test]
    fn rejects_app_hosts() {
        rejected(&[
            "http://tauri.localhost",
            "https://tauri.localhost/index.html",
            "HTTP://TAURI.LocalHost/",
            "http://tauri.localhost./",
            "http://user@tauri.localhost:80/",
            "http://tauri%2Elocalhost/",
            "tauri.localhost",
            "ipc.localhost/browser_navigate",
            "http://asset.localhost/C:/secret",
        ]);
        resolves(&[(
            "http://tauri.localhost.vi-du.com/",
            "http://tauri.localhost.vi-du.com/",
        )]);
    }

    #[test]
    fn keeps_full_http_urls() {
        resolves(&[
            (
                "https://vnexpress.net/thoi-su",
                "https://vnexpress.net/thoi-su",
            ),
            ("http://vi-du.com/a?b=c#d", "http://vi-du.com/a?b=c#d"),
        ]);
    }

    #[test]
    fn adds_https_to_bare_domains() {
        resolves(&[
            ("vnexpress.net", "https://vnexpress.net/"),
            ("  tuoitre.vn/the-thao  ", "https://tuoitre.vn/the-thao"),
        ]);
    }

    #[test]
    fn does_not_mistake_host_port_for_scheme() {
        resolves(&[
            ("localhost:8080", "https://localhost:8080/"),
            (
                "localhost:8080/api/health",
                "https://localhost:8080/api/health",
            ),
            ("127.0.0.1:5173", "https://127.0.0.1:5173/"),
        ]);
    }

    #[test]
    fn keeps_home_url_only() {
        resolves(&[(HOME_URL, HOME_URL), ("  vnsearch://home  ", HOME_URL)]);
        rejected(&["vnsearch://cai-gi-do-khac"]);
    }

    #[test]
    fn zoom_keeps_values_in_range() {
        assert_eq!(clamp_zoom_factor(1.0), 1.0);
        assert_eq!(clamp_zoom_factor(1.5), 1.5);
    }

    #[test]
    fn zoom_clamps_out_of_range() {
        assert_eq!(clamp_zoom_factor(0.0), MIN_ZOOM);
        assert_eq!(clamp_zoom_factor(-3.0), MIN_ZOOM);
        assert_eq!(clamp_zoom_factor(1000.0), MAX_ZOOM);
    }

    #[test]
    fn zoom_non_finite_is_one() {
        // Ca chuỗi '2' của bản TS không xảy ra ở đây: kiểu là `f64`.
        assert_eq!(clamp_zoom_factor(f64::NAN), 1.0);
        assert_eq!(clamp_zoom_factor(f64::INFINITY), 1.0);
    }
}
