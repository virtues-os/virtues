//! A file on disk, answered in byte ranges.
//!
//! A browser asks for a video in byte ranges: WebKit (Safari, and the web
//! views of the Mac and phone apps) asks for its first two bytes, then for
//! the rest. A route that ignores the range sends the whole file every time,
//! and on a phone a large file sent whole can stall. So a route that can
//! serve a video streams its file through [`file_response`], which answers
//! the range and reads the file as it sends it, never whole into memory. The
//! compression layer leaves a 206 alone (`api_compression` in
//! `server/mod.rs`).

use std::io::SeekFrom;
use std::path::Path;

use axum::{
    body::Body,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// Outcome of resolving a Range header against an object size.
#[derive(Debug, PartialEq)]
pub(crate) enum RangeOutcome {
    /// No (or ignorable) range — serve the full object with 200.
    Full,
    /// Serve `(start, len)` with 206.
    Partial(u64, u64),
    /// Range present but unsatisfiable — 416.
    Unsatisfiable,
}

/// Resolve a single-range `Range: bytes=…` header against a total size.
/// Malformed and multi-range headers are ignored (RFC 7233 permits a full 200
/// response); syntactically valid but out-of-bounds ranges are unsatisfiable.
pub(crate) fn resolve_range(header: Option<&str>, total: u64) -> RangeOutcome {
    let Some(header) = header else {
        return RangeOutcome::Full;
    };
    let Some(spec) = header.trim().strip_prefix("bytes=") else {
        return RangeOutcome::Full;
    };
    if spec.contains(',') {
        return RangeOutcome::Full;
    }
    let Some((start_s, end_s)) = spec.split_once('-') else {
        return RangeOutcome::Full;
    };
    let (start_s, end_s) = (start_s.trim(), end_s.trim());
    match (start_s.is_empty(), end_s.is_empty()) {
        (true, true) => RangeOutcome::Full,
        // Suffix form: last N bytes.
        (true, false) => {
            let Ok(n) = end_s.parse::<u64>() else {
                return RangeOutcome::Full;
            };
            if n == 0 || total == 0 {
                return RangeOutcome::Unsatisfiable;
            }
            let start = total.saturating_sub(n);
            RangeOutcome::Partial(start, total - start)
        }
        // Open-ended: from start to EOF.
        (false, true) => {
            let Ok(start) = start_s.parse::<u64>() else {
                return RangeOutcome::Full;
            };
            if start >= total {
                return RangeOutcome::Unsatisfiable;
            }
            RangeOutcome::Partial(start, total - start)
        }
        // Bounded: start–end inclusive, end clamped to EOF.
        (false, false) => {
            let (Ok(start), Ok(end)) = (start_s.parse::<u64>(), end_s.parse::<u64>()) else {
                return RangeOutcome::Full;
            };
            if start > end {
                return RangeOutcome::Full;
            }
            if start >= total {
                return RangeOutcome::Unsatisfiable;
            }
            let end = end.min(total - 1);
            RangeOutcome::Partial(start, end - start + 1)
        }
    }
}

/// Answer with the file at `path`, read from disk as it is sent: all of it
/// with 200, the part a `Range` header asks for with 206, or 416 when that
/// part starts past its end. `headers` go on every answer (the file's type
/// and whatever the route adds), with `Accept-Ranges: bytes` and the length
/// of what is sent. A path that is not a file it can open is 404.
pub(crate) async fn file_response(path: &Path, mut headers: HeaderMap, req_headers: &HeaderMap) -> Response {
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let total = match file.metadata().await {
        Ok(meta) if meta.is_file() => meta.len(),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    let range = req_headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let (status, len) = match resolve_range(range, total) {
        RangeOutcome::Full => (StatusCode::OK, total),
        RangeOutcome::Partial(start, len) => {
            if let Err(e) = file.seek(SeekFrom::Start(start)).await {
                tracing::warn!(path = %path.display(), error = %e, "could not seek to a requested range");
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
            headers.insert(header::CONTENT_RANGE, byte_range(format!("bytes {start}-{}/{total}", start + len - 1)));
            (StatusCode::PARTIAL_CONTENT, len)
        }
        RangeOutcome::Unsatisfiable => {
            headers.insert(header::CONTENT_RANGE, byte_range(format!("bytes */{total}")));
            return (StatusCode::RANGE_NOT_SATISFIABLE, headers).into_response();
        }
    };
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(file.take(len)));
    (status, headers, body).into_response()
}

/// A `Content-Range` value, which is digits, spaces and `bytes-*/` only.
fn byte_range(value: String) -> HeaderValue {
    HeaderValue::try_from(value).expect("a byte range is a valid header value")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_header_serves_full() {
        assert_eq!(resolve_range(None, 100), RangeOutcome::Full);
    }

    #[test]
    fn bounded_range() {
        assert_eq!(
            resolve_range(Some("bytes=0-49"), 100),
            RangeOutcome::Partial(0, 50)
        );
        assert_eq!(
            resolve_range(Some("bytes=10-19"), 100),
            RangeOutcome::Partial(10, 10)
        );
        // End past EOF clamps
        assert_eq!(
            resolve_range(Some("bytes=90-199"), 100),
            RangeOutcome::Partial(90, 10)
        );
    }

    #[test]
    fn open_ended_range() {
        assert_eq!(
            resolve_range(Some("bytes=40-"), 100),
            RangeOutcome::Partial(40, 60)
        );
    }

    #[test]
    fn suffix_range() {
        assert_eq!(
            resolve_range(Some("bytes=-10"), 100),
            RangeOutcome::Partial(90, 10)
        );
        // Suffix longer than the object serves the whole object
        assert_eq!(
            resolve_range(Some("bytes=-500"), 100),
            RangeOutcome::Partial(0, 100)
        );
    }

    #[test]
    fn unsatisfiable_ranges() {
        assert_eq!(
            resolve_range(Some("bytes=100-"), 100),
            RangeOutcome::Unsatisfiable
        );
        assert_eq!(
            resolve_range(Some("bytes=200-300"), 100),
            RangeOutcome::Unsatisfiable
        );
        assert_eq!(
            resolve_range(Some("bytes=-0"), 100),
            RangeOutcome::Unsatisfiable
        );
        // Any range against an empty object is unsatisfiable
        assert_eq!(
            resolve_range(Some("bytes=0-10"), 0),
            RangeOutcome::Unsatisfiable
        );
        assert_eq!(
            resolve_range(Some("bytes=-5"), 0),
            RangeOutcome::Unsatisfiable
        );
    }

    #[test]
    fn ignored_forms_serve_full() {
        // Multi-range: permitted to ignore, serve 200
        assert_eq!(resolve_range(Some("bytes=0-1,5-9"), 100), RangeOutcome::Full);
        // Malformed
        assert_eq!(resolve_range(Some("bytes=abc-def"), 100), RangeOutcome::Full);
        assert_eq!(resolve_range(Some("bytes=50-10"), 100), RangeOutcome::Full);
        assert_eq!(resolve_range(Some("bytes=-"), 100), RangeOutcome::Full);
        assert_eq!(resolve_range(Some("items=0-10"), 100), RangeOutcome::Full);
    }

    async fn answer(path: &Path, range: Option<&str>) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut route = HeaderMap::new();
        route.insert(header::CONTENT_TYPE, HeaderValue::from_static("video/mp4"));
        let mut req = HeaderMap::new();
        if let Some(range) = range {
            req.insert(header::RANGE, HeaderValue::from_str(range).unwrap());
        }
        let res = file_response(path, route, &req).await;
        let (parts, body) = res.into_parts();
        let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        (parts.status, parts.headers, bytes.to_vec())
    }

    fn header_of<'a>(headers: &'a HeaderMap, name: header::HeaderName) -> &'a str {
        headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or_default()
    }

    /// Without a range the whole file is sent, with its length, the route's
    /// headers, and word that ranges may be asked for.
    #[tokio::test]
    async fn a_file_without_a_range_is_sent_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("loop.mp4");
        std::fs::write(&path, b"0123456789").unwrap();
        let (status, headers, body) = answer(&path, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, b"0123456789");
        assert_eq!(header_of(&headers, header::CONTENT_LENGTH), "10");
        assert_eq!(header_of(&headers, header::ACCEPT_RANGES), "bytes");
        assert_eq!(header_of(&headers, header::CONTENT_TYPE), "video/mp4");
        assert!(headers.get(header::CONTENT_RANGE).is_none());
    }

    /// WebKit asks for a video's first two bytes, then for the rest. Each
    /// answer is 206 with exactly the bytes asked for.
    #[tokio::test]
    async fn a_range_is_sent_as_206_with_only_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("loop.mp4");
        std::fs::write(&path, b"0123456789").unwrap();
        for (range, bytes, content_range) in [
            ("bytes=0-1", &b"01"[..], "bytes 0-1/10"),
            ("bytes=2-5", b"2345", "bytes 2-5/10"),
            ("bytes=7-", b"789", "bytes 7-9/10"),
            ("bytes=-3", b"789", "bytes 7-9/10"),
            ("bytes=8-400", b"89", "bytes 8-9/10"),
        ] {
            let (status, headers, body) = answer(&path, Some(range)).await;
            assert_eq!(status, StatusCode::PARTIAL_CONTENT, "{range}");
            assert_eq!(body, bytes, "{range}");
            assert_eq!(header_of(&headers, header::CONTENT_RANGE), content_range, "{range}");
            assert_eq!(header_of(&headers, header::CONTENT_LENGTH), bytes.len().to_string(), "{range}");
            assert_eq!(header_of(&headers, header::CONTENT_TYPE), "video/mp4", "{range}");
        }
    }

    #[tokio::test]
    async fn a_range_past_the_end_is_416_with_the_length() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("loop.mp4");
        std::fs::write(&path, b"0123456789").unwrap();
        let (status, headers, body) = answer(&path, Some("bytes=10-")).await;
        assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(header_of(&headers, header::CONTENT_RANGE), "bytes */10");
        assert!(body.is_empty());
    }

    #[tokio::test]
    async fn a_missing_file_or_a_folder_is_404() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(answer(&dir.path().join("absent.mp4"), None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(answer(dir.path(), None).await.0, StatusCode::NOT_FOUND);
    }
}
