//! The Mac app's half of phone pairing, run against the real server.
//!
//! The Mac app reaches its server by writing HTTP/1 request bytes onto an
//! iroh stream and parsing the answer itself (`virtues_reach_client::http`).
//! Unit tests on either side check that side against bytes someone typed, so
//! they pass while the two sides disagree. These tests send the app's own
//! request bytes to `build_app`, every layer included, served by
//! `virtues_iroh::serve` and encoded by hyper, read the answers with the app's
//! own parsers, and carry the result through the scan code into the phone's
//! store. The phone then makes a request as itself.
//!
//! What stays out: the relay (the client dials the server's address
//! directly) and the Tauri commands and pages around these calls.

use std::sync::{Arc, Mutex};

use sqlx::PgPool;
use virtues_iroh::{build_endpoint, serve, EndpointAddr, SecretKey, StaticAllow, VirtuesIrohClient};
use virtues_reach_client::{handoff, http, owner, pair, BoxStore, HandoffPayload, PairedBox};

/// A device's pairing store, in memory.
#[derive(Default)]
struct Store(Mutex<Option<PairedBox>>);

impl BoxStore for Store {
    fn load(&self) -> anyhow::Result<Option<PairedBox>> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn save(&self, rec: &PairedBox) -> anyhow::Result<()> {
        *self.0.lock().unwrap() = Some(rec.clone());
        Ok(())
    }
    fn delete(&self) -> anyhow::Result<()> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

fn free_udp_port() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// Fail unless `raw` carries its body with a Content-Length.
///
/// Apps people already have read a reply's body as everything after its
/// headers: the Mac app up to mac-v1.0.37 and the Mac collector
/// (`apps/mac-source/Sources/Core/HTTPWire.swift`). That is right for a body
/// sent with a Content-Length and wrong for a chunked one, where the body
/// starts with a size line. New apps read every framing
/// (`virtues_reach_client::http`), but these replies must keep a length for
/// the old ones.
fn assert_has_length(raw: &[u8], what: &str) {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("a head");
    let head = String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase();
    assert!(head.contains("\r\ncontent-length:"), "{what} has no Content-Length:\n{head}");
    assert!(!head.contains("\r\ntransfer-encoding:"), "{what} is chunked:\n{head}");
}

/// A client with `key` that dials the server at `port` directly.
async fn dial(key: SecretKey, server: &SecretKey, port: u16) -> VirtuesIrohClient {
    let endpoint = build_endpoint(key, None, None).await.expect("bind client endpoint");
    let addr = EndpointAddr::new(server.public()).with_ip_addr(format!("127.0.0.1:{port}").parse().unwrap());
    VirtuesIrohClient::new(endpoint, addr)
}

/// The Mac makes a scan code the way `create_handoff` does, and the phone
/// that scans it is paired and can reach the server as itself.
#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn a_scan_code_from_the_mac_pairs_the_phone(pool: PgPool) {
    let mac_seed = [51u8; 32];
    let mac_key = SecretKey::from_bytes(&mac_seed);
    let server_key = SecretKey::from_bytes(&[52u8; 32]);
    sqlx::query(
        "INSERT INTO app_device (id, user_id, kind, label, endpoint_id) \
         VALUES ('dev_wire_mac', $1, 'desktop_app', 'Mac', $2)",
    )
    .bind(crate::middleware::http::OWNER_USER_ID)
    .bind(mac_key.public().to_string())
    .execute(&pool)
    .await
    .unwrap();

    // The server: the whole app over iroh, its id and address published as a
    // bound endpoint publishes them.
    let port = free_udp_port();
    crate::relay::publish_reach_for_test(&server_key.public().to_string(), vec![format!("127.0.0.1:{port}")]);
    let endpoint = build_endpoint(server_key.clone(), None, Some(port)).await.expect("bind server endpoint");
    let allow = StaticAllow::new([mac_key.public()]);
    let _server = serve(endpoint, super::test_app(&pool), Arc::new(allow.clone()));

    // The Mac, paired with this server.
    let mac_store = Store::default();
    mac_store
        .save(&PairedBox {
            box_url: "http://127.0.0.1:8000".into(),
            device_id: Some("dev_wire_mac".into()),
            box_node_id: Some(server_key.public().to_string()),
            relay_url: None,
            box_direct_addrs: vec![],
            device_secret_hex: Some(hex::encode(mac_seed)),
            skill_ids: Default::default(),
        })
        .unwrap();
    let mac = dial(mac_key.clone(), &server_key, port).await;

    // 1. A nonce for the owner proof.
    let raw = mac.request(&owner::nonce_request()).await.expect("nonce request");
    assert_has_length(&raw, "the nonce reply");
    let (status, body) = http::split_response(&raw).expect("nonce reply framing");
    let nonce = owner::parse_nonce_response(status, &body)
        .unwrap_or_else(|e| panic!("nonce reply ({status}) unreadable: {e:#}\n{body}"))
        .expect("this server issues nonces");

    // 2. Enroll a key minted for the phone, with the proof.
    let proof = owner::sign_http_owner_proof(&mac_store, "POST", handoff::ENROLL_PATH, &nonce).unwrap();
    let phone = pair::mint_identity();
    let phone_node_id = phone.node_id.clone();
    let request = handoff::enroll_request(&phone_node_id, "mobile_app", Some("iPhone"), Some(&proof)).unwrap();
    let raw = mac.request(&request).await.expect("enroll request");
    assert_has_length(&raw, "the enroll reply");
    let (status, box_json) = http::split_response(&raw).expect("enroll reply framing");
    assert_eq!(status, 200, "enroll refused: {box_json}");
    handoff::check_enroll_reply(&box_json).expect("the Mac accepts the reply before drawing a code");

    // 3. The scan code, and the phone that reads it.
    let scanned = HandoffPayload::decode(&HandoffPayload::new(&phone, box_json).encode().unwrap()).unwrap();
    let phone_store = Store::default();
    let rec = pair::finish_consume(&phone_store, &scanned.box_json, scanned.identity().unwrap())
        .expect("the phone stores the pairing");
    assert_eq!(rec.box_node_id.as_deref(), Some(server_key.public().to_string().as_str()));
    let device_id = rec.device_id.clone().expect("the reply names the phone's device");
    let (stored_key,): (String,) = sqlx::query_as("SELECT endpoint_id FROM app_device WHERE id = $1")
        .bind(&device_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored_key, phone_node_id);

    // 4. The phone reaches the server as itself. The server's own allowlist
    //    follows the database (`relay::reconcile`); this one is updated the
    //    same way by hand.
    //    It dials what it stored: the server's id at its direct address.
    allow.replace([mac_key.public(), stored_key.parse().unwrap()]);
    let phone_seed: [u8; 32] = hex::decode(rec.device_secret_hex.unwrap()).unwrap().try_into().unwrap();
    let server_id: virtues_iroh::EndpointId = rec.box_node_id.unwrap().parse().unwrap();
    let mut addr = EndpointAddr::new(server_id);
    for a in &rec.box_direct_addrs {
        addr = addr.with_ip_addr(a.parse().unwrap());
    }
    let endpoint = build_endpoint(SecretKey::from_bytes(&phone_seed), None, None).await.unwrap();
    let phone_client = VirtuesIrohClient::new(endpoint, addr);
    let raw = phone_client
        .request(b"GET /auth/session HTTP/1.1\r\nHost: virtues\r\nConnection: close\r\n\r\n")
        .await
        .expect("phone request");
    let session = http::parse_response(&raw).expect("session reply framing");
    assert_eq!(session.status, 200, "{}", session.text());
    let session: serde_json::Value = serde_json::from_slice(&session.body).expect("session reply is JSON");
    assert!(session.get("user").is_some_and(|u| !u.is_null()), "the phone is signed in: {session}");
}
