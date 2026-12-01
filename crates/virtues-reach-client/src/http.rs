//! Read a raw HTTP/1 response from the box.
//!
//! The Rust callers reach the box by writing request bytes onto an iroh
//! bi-stream or the loopback port and reading the answer to EOF, so they parse
//! the answer themselves. Every one of them goes through [`parse_response`].
//!
//! The body is unframed here, in the precedence RFC 9112 gives the three
//! framings HTTP/1.1 allows:
//!   • `Transfer-Encoding: chunked` wins over any `Content-Length`;
//!   • `Content-Length` otherwise;
//!   • close-delimited (everything to EOF) when neither is present.
//!
//! Taking everything after the headers as the body is right for only the last
//! of those. The box chooses the framing, not the caller, and its JSON replies
//! can arrive chunked. Read raw, a chunked reply of 100 bytes starts with the
//! size line `64`, which a JSON parser reads as the number 64 followed by
//! trailing characters.

use anyhow::{anyhow, bail, Context, Result};

/// A response from the box with its framing undone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    /// Lowercased. Empty when the box sent no `Content-Type`.
    pub content_type: String,
    pub body: Vec<u8>,
}

impl Response {
    /// The body as text, with any invalid UTF-8 replaced.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Split a raw HTTP/1 response, read to EOF, into status, content type and an
/// unframed body. Fails on a malformed head, a malformed chunk, or a body
/// shorter than its framing says, which is a cut-off read and never a body.
pub fn parse_response(raw: &[u8]) -> Result<Response> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| anyhow!("your server sent a malformed answer"))?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .ok_or_else(|| anyhow!("your server sent a malformed status line"))?;

    let mut content_type = String::new();
    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    for line in lines {
        // A header line without a colon is skipped: refusing the whole answer
        // over one odd header would be worse than ignoring it.
        let Some((name, value)) = line.split_once(':') else { continue };
        let (name, value) = (name.trim(), value.trim());
        if name.eq_ignore_ascii_case("content-type") {
            content_type = value.to_ascii_lowercase();
        } else if name.eq_ignore_ascii_case("content-length") {
            content_length = value.parse().ok();
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            chunked = value.split(',').any(|c| c.trim().eq_ignore_ascii_case("chunked"));
        }
    }

    let body = &raw[split + 4..];
    // These carry no body whatever their headers say (RFC 9112 6.3). A 304
    // may name the length of the body it isn't sending.
    let body = if (100..200).contains(&status) || status == 204 || status == 304 {
        Vec::new()
    } else if chunked {
        dechunk(body)?
    } else if let Some(n) = content_length {
        if body.len() < n {
            bail!("your server's answer was cut off");
        }
        body[..n].to_vec()
    } else {
        body.to_vec()
    };
    Ok(Response { status, content_type, body })
}

/// Status and body text, for the callers that need nothing else.
pub fn split_response(raw: &[u8]) -> Result<(u16, String)> {
    let r = parse_response(raw)?;
    Ok((r.status, r.text()))
}

/// Reassemble a `Transfer-Encoding: chunked` body. Trailers after the zero
/// chunk are ignored.
fn dechunk(mut body: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let eol = body
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| anyhow!("your server sent a malformed chunk"))?;
        let size_line = String::from_utf8_lossy(&body[..eol]);
        // Chunk extensions (`1a;name=value`) are legal and ignorable.
        let size = usize::from_str_radix(size_line.split(';').next().unwrap_or("").trim(), 16)
            .context("read a chunk size")?;
        body = &body[eol + 2..];
        if size == 0 {
            return Ok(out);
        }
        // The chunk, then its CRLF.
        if body.len() < size.saturating_add(2) {
            bail!("your server's answer was cut off");
        }
        out.extend_from_slice(&body[..size]);
        body = &body[size + 2..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(raw: &[u8]) -> Option<Vec<u8>> {
        parse_response(raw).ok().map(|r| r.body)
    }

    #[test]
    fn status_content_type_and_a_close_delimited_body() {
        let r = parse_response(b"HTTP/1.1 404 Not Found\r\nContent-Type: Application/JSON\r\n\r\n{}").unwrap();
        assert_eq!(r.status, 404);
        assert_eq!(r.content_type, "application/json");
        assert_eq!(r.text(), "{}");
        assert!(parse_response(b"no terminator here").is_err());
        assert!(parse_response(b"HTTP/1.1 abc\r\n\r\n").is_err());
    }

    #[test]
    fn content_length_bounds_the_body() {
        // Whatever else arrived on the socket after the body is not the body.
        assert_eq!(body(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nbodyLEFTOVER"), Some(b"body".to_vec()));
        // Short of what was advertised is a cut-off read.
        assert_eq!(body(b"HTTP/1.1 200 OK\r\nContent-Length: 99\r\n\r\nbody"), None);
        // A 304 names a length it doesn't send.
        assert_eq!(body(b"HTTP/1.1 304 Not Modified\r\nContent-Length: 99\r\n\r\n"), Some(vec![]));
    }

    #[test]
    fn a_chunked_body_is_reassembled() {
        // Case-insensitive, with a chunk extension and a trailer.
        assert_eq!(
            body(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: Chunked\r\n\r\n4;x=1\r\nbody\r\n3\r\nend\r\n0\r\nX-T: 1\r\n\r\n"),
            Some(b"bodyend".to_vec())
        );
        // Chunked beats a content-length if a peer sends both.
        assert_eq!(
            body(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nbody\r\n0\r\n\r\n"),
            Some(b"body".to_vec())
        );
        // Cut off inside a chunk, or a size line that is not hex.
        assert_eq!(body(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nbo"), None);
        assert_eq!(body(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nnope\r\n"), None);
    }

    #[test]
    fn a_chunked_json_reply_whose_size_line_is_all_digits_parses() {
        // The owner-proof nonce reply is 100 bytes, so its size line is `64`.
        // Read raw, that parsed as the number 64 and then failed on `{`.
        let json = format!(r#"{{"expires_in_seconds":60,"nonce":"{}"}}"#, "a".repeat(64));
        assert_eq!(json.len(), 0x64);
        let raw = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n64\r\n{json}\r\n0\r\n\r\n");
        let (status, text) = split_response(raw.as_bytes()).unwrap();
        assert_eq!(status, 200);
        assert_eq!(text, json);
        assert!(serde_json::from_str::<serde_json::Value>(&text).is_ok());
    }
}
