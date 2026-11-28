//! The web UI, embedded in the binary (no build step, no CDN).
//!
//! Assets are served with `Cache-Control: no-cache` and a strong `ETag`
//! (a hash of the embedded file), so browsers revalidate on every load and
//! get an empty `304 Not Modified` until the binary is upgraded.

use std::sync::LazyLock;

use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

const INDEX_HTML: &str = include_str!("../static/index.html");
const APP_JS: &str = include_str!("../static/app.js");
const STYLE_CSS: &str = include_str!("../static/style.css");
const FAVICON_SVG: &str = include_str!("../static/favicon.svg");

const CSP: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
                   connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

#[derive(Debug, Clone, Copy)]
enum Asset {
    Index = 0,
    Script = 1,
    Style = 2,
    Favicon = 3,
}

impl Asset {
    const ALL: [Asset; 4] = [Asset::Index, Asset::Script, Asset::Style, Asset::Favicon];

    fn body(self) -> &'static str {
        match self {
            Asset::Index => INDEX_HTML,
            Asset::Script => APP_JS,
            Asset::Style => STYLE_CSS,
            Asset::Favicon => FAVICON_SVG,
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Asset::Index => "text/html; charset=utf-8",
            Asset::Script => "text/javascript; charset=utf-8",
            Asset::Style => "text/css; charset=utf-8",
            Asset::Favicon => "image/svg+xml",
        }
    }

    /// Strong ETag of the embedded file, computed once on first use.
    fn etag(self) -> &'static HeaderValue {
        static ETAGS: LazyLock<[HeaderValue; 4]> =
            LazyLock::new(|| Asset::ALL.map(|a| etag_for(a.body().as_bytes())));
        &ETAGS[self as usize]
    }
}

/// `"<fnv1a-64 hex>-<length hex>"`: stable across builds and Rust versions.
fn etag_for(bytes: &[u8]) -> HeaderValue {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    HeaderValue::from_str(&format!("W/\"{h:016x}-{:x}\"", bytes.len())).expect("ASCII ETag")
}

/// Whether `If-None-Match` matches `etag` (weak comparison, RFC 9110 13.1.2).
fn if_none_match(headers: &HeaderMap, etag: &HeaderValue) -> bool {
    let opaque = |t: &str| t.strip_prefix("W/").unwrap_or(t).to_owned();
    let want = opaque(etag.to_str().unwrap_or_default());
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .any(|tag| tag == "*" || opaque(tag) == want)
}

fn serve(asset: Asset, headers: &HeaderMap) -> Response {
    let etag = asset.etag().clone();
    let mut res = if if_none_match(headers, &etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        ([(header::CONTENT_TYPE, asset.content_type())], asset.body()).into_response()
    };
    let h = res.headers_mut();
    h.insert(header::ETAG, etag);
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if matches!(asset, Asset::Index) {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CSP),
        );
        h.insert(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        );
    }
    res
}

pub async fn index(headers: HeaderMap) -> Response {
    serve(Asset::Index, &headers)
}

pub async fn script(headers: HeaderMap) -> Response {
    serve(Asset::Script, &headers)
}

pub async fn style(headers: HeaderMap) -> Response {
    serve(Asset::Style, &headers)
}

pub async fn favicon(headers: HeaderMap) -> Response {
    serve(Asset::Favicon, &headers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn etags_are_stable_and_distinct() {
        assert_eq!(etag_for(b"abc"), etag_for(b"abc"));
        assert_ne!(etag_for(b"abc"), etag_for(b"abd"));
        let tags: Vec<_> = Asset::ALL.iter().map(|a| a.etag().clone()).collect();
        for (i, a) in tags.iter().enumerate() {
            assert!(a.to_str().unwrap().starts_with("W/\""));
            assert!(!tags[i + 1..].contains(a));
        }
    }

    #[test]
    fn if_none_match_forms() {
        let tag = etag_for(b"x");
        let t = tag.to_str().unwrap();
        let check = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::IF_NONE_MATCH, HeaderValue::from_str(v).unwrap());
            if_none_match(&h, &tag)
        };
        assert!(t.starts_with("W/\""), "{t}");
        assert!(check(t));
        assert!(check(t.trim_start_matches("W/")));
        assert!(check(&format!("\"other\", {t}")));
        assert!(check("*"));
        assert!(!check("\"other\""));
        assert!(!if_none_match(&HeaderMap::new(), &tag));
    }
}
