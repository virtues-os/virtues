//! Reachability probe — is the box answering *and* does it recognize us?
//!
//! Sends `GET /auth/session` over the warm iroh client and classifies the reply
//! the same way the desktop connect screen does: an authenticated session, an
//! explicit rejection (re-pair), or indeterminate (box unreachable / no body).

use virtues_iroh::VirtuesIrohClient;

/// Outcome of a `/auth/session` probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    /// Box answered and recognizes this device — load it.
    Authed,
    /// Box answered but rejected us (401 / `"user":null`) — creds stale, re-pair.
    Rejected,
    /// No usable answer (box unreachable, timeout, no body) — retry later.
    Unknown,
}

/// Probe `/auth/session` over the iroh client.
pub async fn probe_session(client: &VirtuesIrohClient) -> SessionState {
    let raw = b"GET /auth/session HTTP/1.1\r\nHost: box\r\nConnection: close\r\n\r\n";
    match client.request_idempotent(raw).await {
        Ok(bytes) => classify(&bytes),
        // The box closed the connection because this device isn't on its
        // allowlist. That is an answer, and the same one a 401 gives: before
        // this arm it read as "unreachable", so a revoked or reset device was
        // told its server was off and to wait.
        Err(e) if virtues_iroh::is_not_allowlisted(&e) => SessionState::Rejected,
        Err(_) => SessionState::Unknown,
    }
}

/// Classify a raw `/auth/session` HTTP/1 response: a 401 or `{"user":null}`
/// is a rejection, `{"user":{…}}` is signed in, and anything else, including
/// a reply that can't be read, can't tell.
pub fn classify(raw: &[u8]) -> SessionState {
    let Ok(reply) = crate::http::parse_response(raw) else {
        return SessionState::Unknown;
    };
    if reply.status == 401 {
        return SessionState::Rejected;
    }
    match serde_json::from_slice::<serde_json::Value>(&reply.body).ok().as_ref().and_then(|v| v.get("user")) {
        Some(serde_json::Value::Object(_)) => SessionState::Authed,
        Some(serde_json::Value::Null) => SessionState::Rejected,
        _ => SessionState::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authed_body() {
        assert_eq!(
            classify(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"user\":{\"id\":\"u_1\"}}"),
            SessionState::Authed
        );
    }

    #[test]
    fn rejected_null_user() {
        assert_eq!(
            classify(b"HTTP/1.1 200 OK\r\n\r\n{\"user\":null}"),
            SessionState::Rejected
        );
    }

    #[test]
    fn rejected_401() {
        assert_eq!(classify(b"HTTP/1.1 401 Unauthorized\r\n\r\n"), SessionState::Rejected);
    }

    #[test]
    fn unknown_empty() {
        assert_eq!(classify(b""), SessionState::Unknown);
        assert_eq!(classify(b"HTTP/1.1 200 OK\r\n\r\n"), SessionState::Unknown);
    }

    #[test]
    fn header_text_never_reads_as_the_body() {
        let raw = b"HTTP/1.1 200 OK\r\nX-Note: \"user\":null\r\n\r\n{\"user\":{\"device_id\":\"d\"}}";
        assert_eq!(classify(raw), SessionState::Authed);
    }

    #[test]
    fn a_chunked_reply_split_inside_the_user_key_reads() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"us\r\n9\r\ner\":null}\r\n0\r\n\r\n";
        assert_eq!(classify(raw), SessionState::Rejected);
    }
}
