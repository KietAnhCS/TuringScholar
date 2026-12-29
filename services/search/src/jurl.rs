//! The parts of `java.net.URI` the port depends on. Unlike `url::Url` this never re-encodes,
//! punycodes or adds a `/`, so stored URLs stay byte-identical to Java's.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JUri<'a> {
    pub scheme: Option<&'a str>,
    /// `None` when Java's `getHost()` would be null (no authority, `_`, non-ASCII, ...).
    /// IPv6 literals keep their brackets.
    pub host: Option<&'a str>,
    pub port: Option<u16>,
    pub raw_path: &'a str,
    pub raw_query: Option<&'a str>,
}

/// `None` where `new URI(s)` would throw.
pub fn parse(s: &str) -> Option<JUri<'_>> {
    if !legal_chars(s) {
        return None;
    }
    let (body, fragment) = match s.split_once('#') {
        Some((b, f)) => (b, Some(f)),
        None => (s, None),
    };
    if fragment.is_some_and(|f| f.contains('#')) {
        return None;
    }
    let delim = body.find(['/', '?']).unwrap_or(body.len());
    let (scheme, rest) = match body[..delim].find(':') {
        Some(i) => {
            let scheme = &body[..i];
            let valid = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
            let rest = &body[i + 1..];
            if !valid || rest.is_empty() {
                return None;
            }
            if !rest.starts_with('/') {
                // Opaque URI: no host, path or query.
                return Some(JUri { scheme: Some(scheme), host: None, port: None, raw_path: "", raw_query: None });
            }
            (Some(scheme), rest)
        }
        None => (None, body),
    };
    let (mut host, mut port) = (None, None);
    let mut rest = rest;
    if let Some(after) = rest.strip_prefix("//") {
        let end = after.find(['/', '?']).unwrap_or(after.len());
        let authority = &after[..end];
        rest = &after[end..];
        if authority.is_empty() && rest.is_empty() && fragment.is_none() {
            return None;
        }
        (host, port) = server_authority(authority)?;
    }
    if rest.contains(['[', ']']) && !rest.contains('?') {
        return None;
    }
    let (raw_path, raw_query) = match rest.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (rest, None),
    };
    if raw_path.contains(['[', ']']) {
        return None;
    }
    Some(JUri { scheme, host, port, raw_path, raw_query })
}

pub fn host_of(url: &str) -> Option<String> {
    parse(url)?.host.map(str::to_owned)
}

fn legal_chars(s: &str) -> bool {
    let b = s.as_bytes();
    s.chars().enumerate().all(|(_, c)| {
        if c.is_ascii() {
            c > ' ' && c != '\x7F' && !"\"<>\\^`{|}".contains(c)
        } else {
            !c.is_control() && !c.is_whitespace()
        }
    }) && b.iter().enumerate().all(|(i, &c)| {
        c != b'%' || (i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit())
    })
}

type HostPort<'a> = (Option<&'a str>, Option<u16>);

/// Outer `None` = syntax error; `(None, None)` = registry-based authority.
fn server_authority(authority: &str) -> Option<HostPort<'_>> {
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let (host, port) = if host_port.starts_with('[') {
        let end = host_port.find(']')?;
        host_port[1..end].split('%').next()?.parse::<std::net::Ipv6Addr>().ok()?;
        let tail = &host_port[end + 1..];
        let port = match tail.strip_prefix(':') {
            Some(p) => Some(p),
            None if tail.is_empty() => None,
            None => return None,
        };
        (&host_port[..=end], port)
    } else {
        if authority.contains(['[', ']']) {
            return None;
        }
        let (host, port) = match host_port.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (host_port, None),
        };
        if !is_hostname(host) {
            return Some((None, None));
        }
        (host, port)
    };
    match port {
        None | Some("") => Some((Some(host), None)),
        Some(p) if p.bytes().all(|b| b.is_ascii_digit()) => match p.parse() {
            Ok(n) => Some((Some(host), Some(n))),
            Err(_) => Some((None, None)),
        },
        Some(_) => Some((None, None)),
    }
}

fn is_hostname(host: &str) -> bool {
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let host = host.strip_suffix('.').unwrap_or(host);
    let label_ok = |l: &str| {
        !l.is_empty()
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !l.starts_with('-')
            && !l.ends_with('-')
    };
    host.split('.').all(label_ok)
        && host.rsplit('.').next().is_some_and(|l| l.starts_with(|c: char| c.is_ascii_alphabetic()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_java_uri() {
        let u = parse("HTTP://user@Ex.com:8080/tin-tức/a%20b?q=1&x=[2]#f").unwrap();
        assert_eq!(u.scheme, Some("HTTP"));
        assert_eq!(u.host, Some("Ex.com"));
        assert_eq!(u.port, Some(8080));
        assert_eq!(u.raw_path, "/tin-tức/a%20b");
        assert_eq!(u.raw_query, Some("q=1&x=[2]"));
        assert_eq!(host_of("http://a_b.com/"), None);
        assert_eq!(host_of("http://tên.vn/"), None);
        assert_eq!(host_of("http://[::1]:80/"), Some("[::1]".into()));
        assert_eq!(host_of("http://127.0.0.1"), Some("127.0.0.1".into()));
        assert_eq!(parse("a/b?c").unwrap().raw_path, "a/b");
        assert_eq!(parse("mailto:x@y.z").unwrap().host, None);
        for bad in ["not a url", "http://a/|", "http://a/%zz", "http://a/#b#c", "1ab:x", "http:", "http://", "http://[::1/"] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }
}
