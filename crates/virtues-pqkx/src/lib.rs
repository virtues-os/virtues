//! X25519MLKEM768, the hybrid post-quantum key exchange, on top of rustls's
//! `ring` provider.
//!
//! Why this file exists: rustls only ships X25519MLKEM768 in its `aws-lc-rs`
//! provider, and the whole tree is pinned to `ring` so the box and relay
//! cross/musl builds need no cmake or C toolchain (see Cargo.toml). Without a
//! hybrid group every handshake is X25519 alone, and anything recorded off the
//! wire today could be read once X25519 falls ("harvest now, decrypt later").
//! A life's record stays sensitive for decades, so that is the threat that
//! matters here, not a live attack.
//!
//! The construction is the one rustls itself uses (`crypto/aws_lc_rs/pq/
//! hybrid.rs`), with the ML-KEM half from RustCrypto's pure-Rust `ml-kem` and
//! the X25519 half from ring's own group. Wire layout per RFC 10024 (formerly
//! draft-ietf-tls-ecdhe-mlkem): for X25519MLKEM768 the ML-KEM element comes
//! FIRST, in both key shares and the combined secret. The secp256r1 hybrid
//! puts the classical element first, which is the easy thing to get wrong; the
//! interop test in tests/pq_handshake.rs is what proves we have it right.
//!
//! Both halves must be broken to read the traffic: X25519 still protects us if
//! ML-KEM turns out weak, and ML-KEM protects us from a quantum computer.
//!
//! `ml-kem` is at least 0.3.4, not the 0.2 that `age` pulls in: 0.3 runs FIPS
//! 203's encapsulation key check and is tested against the Wycheproof vectors,
//! and 0.3.3 and 0.3.4 fixed timing leaks that 0.2 still has (Cargo.toml has
//! the list). The crate has had no independent audit (its README says so),
//! which the hybrid is the hedge against.

use std::sync::Arc;

use ml_kem::ml_kem_768::{Ciphertext, DecapsulationKey, EncapsulationKey};
use ml_kem::{Decapsulate, Key, KeyExport, Seed, B32};
use ring::rand::{SecureRandom, SystemRandom};
use rustls::crypto::{
    ActiveKeyExchange, CompletedKeyExchange, CryptoProvider, SharedSecret,
    SupportedKxGroup,
};
use rustls::ffdhe_groups::FfdheGroup;
use rustls::{Error, NamedGroup, PeerMisbehaved, ProtocolVersion};
use zeroize::Zeroize;

const X25519_LEN: usize = 32;
/// ML-KEM-768 encapsulation key: the client's share.
const MLKEM768_EK_LEN: usize = 1184;
/// ML-KEM-768 ciphertext: the server's share.
const MLKEM768_CT_LEN: usize = 1088;
const INVALID_KEY_SHARE: Error = Error::PeerMisbehaved(PeerMisbehaved::InvalidKeyShare);

/// The hybrid group. Offered first; a peer that lacks it falls back to plain
/// X25519 within the same handshake (see `hybrid_component`), with no extra
/// round trip.
pub static X25519MLKEM768: &dyn SupportedKxGroup = &Hybrid;

/// `ring`'s default provider with [`X25519MLKEM768`] preferred. Everything
/// else (ciphers, signatures, the other groups) is ring's, untouched.
pub fn provider() -> CryptoProvider {
    // rustls deprecated this for exactly the gap this file fills ("no support
    // for post-quantum algorithms"); we add the hybrid on top of it.
    #[allow(deprecated)]
    let mut p = rustls::crypto::ring::default_provider();
    p.kx_groups.insert(0, X25519MLKEM768);
    p
}

/// [`provider`] in the `Arc` iroh's `Builder::crypto_provider` takes.
pub fn provider_arc() -> Arc<CryptoProvider> {
    Arc::new(provider())
}

/// ring's X25519 group: the classical half.
#[allow(deprecated)]
fn x25519() -> &'static dyn SupportedKxGroup {
    rustls::crypto::ring::kx_group::X25519
}

/// Randomness from ring's RNG, the one the rest of the handshake uses. It
/// reports failure, where `rand_core`'s OsRng panics, and a panic here would
/// take down the process instead of failing one handshake.
fn random<const N: usize>(out: &mut [u8; N]) -> Result<(), Error> {
    SystemRandom::new().fill(out).map_err(|_| Error::FailedToGetRandomBytes)
}

#[derive(Debug)]
struct Hybrid;

impl SupportedKxGroup for Hybrid {
    // Client side: send ek || x25519_pub.
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        let classical = x25519().start()?;
        let mut seed = [0u8; 64];
        random(&mut seed)?;
        let dk = DecapsulationKey::from_seed(Seed::from(seed));
        seed.zeroize();
        let pub_key = [dk.encapsulation_key().to_bytes().as_slice(), classical.pub_key()].concat();
        Ok(Box::new(Active { classical, dk, pub_key }))
    }

    // Server side: encapsulate to the client's ek, answer ct || x25519_pub.
    // A KEM has a data dependency between the two shares, so the default
    // (start, then complete) cannot be used here.
    fn start_and_complete(&self, client_share: &[u8]) -> Result<CompletedKeyExchange, Error> {
        if client_share.len() != MLKEM768_EK_LEN + X25519_LEN {
            return Err(INVALID_KEY_SHARE);
        }
        let (ek_bytes, x_share) = client_share.split_at(MLKEM768_EK_LEN);
        let ek_bytes: &Key<EncapsulationKey> = ek_bytes.try_into().map_err(|_| INVALID_KEY_SHARE)?;
        // `new` runs FIPS 203 §7.2's check: every coefficient reduced mod q.
        let ek = EncapsulationKey::new(ek_bytes).map_err(|_| INVALID_KEY_SHARE)?;

        let mut m = [0u8; 32];
        random(&mut m)?;
        let (ct, mut pq_secret) = ek.encapsulate_deterministic(&B32::from(m));
        m.zeroize();

        let cl = x25519().start_and_complete(x_share)?;

        let secret = SharedSecret::from([pq_secret.as_slice(), cl.secret.secret_bytes()].concat());
        pq_secret.as_mut_slice().zeroize();
        Ok(CompletedKeyExchange {
            group: NamedGroup::X25519MLKEM768,
            pub_key: [ct.as_slice(), &cl.pub_key].concat(),
            secret,
        })
    }

    fn ffdhe_group(&self) -> Option<FfdheGroup<'static>> {
        None
    }

    fn name(&self) -> NamedGroup {
        NamedGroup::X25519MLKEM768
    }

    fn usable_for_version(&self, version: ProtocolVersion) -> bool {
        version == ProtocolVersion::TLSv1_3
    }
}

struct Active {
    classical: Box<dyn ActiveKeyExchange>,
    /// Wiped on drop (ml-kem's `zeroize` feature).
    dk: DecapsulationKey,
    pub_key: Vec<u8>,
}

impl ActiveKeyExchange for Active {
    fn complete(self: Box<Self>, server_share: &[u8]) -> Result<SharedSecret, Error> {
        if server_share.len() != MLKEM768_CT_LEN + X25519_LEN {
            return Err(INVALID_KEY_SHARE);
        }
        let (ct_bytes, x_share) = server_share.split_at(MLKEM768_CT_LEN);
        let ct: &Ciphertext = ct_bytes.try_into().map_err(|_| INVALID_KEY_SHARE)?;
        // Decapsulation cannot fail on a well-sized ciphertext: a tampered one
        // yields an unrelated secret (implicit rejection), and the handshake's
        // Finished check fails on it.
        let mut pq_secret = self.dk.decapsulate(ct);
        let cl = self.classical.complete(x_share);
        let secret = cl.map(|cl| SharedSecret::from([pq_secret.as_slice(), cl.secret_bytes()].concat()));
        pq_secret.as_mut_slice().zeroize();
        secret
    }

    // Lets rustls answer a server that picked plain X25519 from this same
    // ClientHello, instead of sending a second X25519 share.
    fn hybrid_component(&self) -> Option<(NamedGroup, &[u8])> {
        Some((NamedGroup::X25519, self.classical.pub_key()))
    }

    fn complete_hybrid_component(self: Box<Self>, peer: &[u8]) -> Result<SharedSecret, Error> {
        self.classical.complete(peer)
    }

    fn pub_key(&self) -> &[u8] {
        &self.pub_key
    }

    fn ffdhe_group(&self) -> Option<FfdheGroup<'static>> {
        None
    }

    fn group(&self) -> NamedGroup {
        NamedGroup::X25519MLKEM768
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handshake() -> (Vec<u8>, CompletedKeyExchange, Box<dyn ActiveKeyExchange>) {
        let client = X25519MLKEM768.start().unwrap();
        let share = client.pub_key().to_vec();
        let server = X25519MLKEM768.start_and_complete(&share).unwrap();
        (share, server, client)
    }

    #[test]
    fn shares_and_secret_agree() {
        let (share, server, client) = handshake();
        assert_eq!(share.len(), MLKEM768_EK_LEN + X25519_LEN);
        assert_eq!(server.pub_key.len(), MLKEM768_CT_LEN + X25519_LEN);
        let secret = client.complete(&server.pub_key).unwrap();
        assert_eq!(secret.secret_bytes(), server.secret.secret_bytes());
        assert_eq!(secret.secret_bytes().len(), 32 + 32);
    }

    #[test]
    fn fresh_keys_every_handshake() {
        let (a, ..) = handshake();
        let (b, ..) = handshake();
        assert_ne!(a[..MLKEM768_EK_LEN], b[..MLKEM768_EK_LEN]);
        assert_ne!(a[MLKEM768_EK_LEN..], b[MLKEM768_EK_LEN..]);
    }

    #[test]
    fn rejects_wrong_lengths() {
        let client = X25519MLKEM768.start().unwrap();
        let share = client.pub_key();
        assert!(X25519MLKEM768.start_and_complete(&share[..share.len() - 1]).is_err());
        assert!(X25519MLKEM768.start_and_complete(&[share, &[0]].concat()).is_err());
        // An X25519-only share sent under the hybrid's name.
        assert!(X25519MLKEM768.start_and_complete(&share[MLKEM768_EK_LEN..]).is_err());
        assert!(client.complete(&[0u8; MLKEM768_CT_LEN]).is_err());
    }

    #[test]
    fn rejects_unreduced_encapsulation_key() {
        let client = X25519MLKEM768.start().unwrap();
        let mut share = client.pub_key().to_vec();
        // First coefficient = 0xfff ≥ q = 3329.
        share[0] = 0xff;
        share[1] |= 0x0f;
        assert!(X25519MLKEM768.start_and_complete(&share).is_err());
    }

    #[test]
    fn rejects_a_low_order_x25519_point() {
        // An all-zero X25519 share gives an all-zero DH output; ring refuses
        // it, and that refusal must reach the hybrid, not be papered over by
        // the ML-KEM half.
        let client = X25519MLKEM768.start().unwrap();
        let mut share = client.pub_key().to_vec();
        share[MLKEM768_EK_LEN..].fill(0);
        assert!(X25519MLKEM768.start_and_complete(&share).is_err());

        let (_, server, client) = handshake();
        let mut reply = server.pub_key.clone();
        reply[MLKEM768_CT_LEN..].fill(0);
        assert!(client.complete(&reply).is_err());
    }

    #[test]
    fn a_tampered_ciphertext_gives_a_different_secret() {
        let (_, server, client) = handshake();
        let mut reply = server.pub_key.clone();
        reply[0] ^= 1;
        let secret = client.complete(&reply).unwrap();
        assert_ne!(secret.secret_bytes(), server.secret.secret_bytes());
    }

    #[test]
    fn ml_kem_comes_first() {
        // ML-KEM first in the client share, with the X25519 half at the end
        // and identical to what the classical fallback would send.
        let client = X25519MLKEM768.start().unwrap();
        let (group, x) = client.hybrid_component().unwrap();
        assert_eq!(group, NamedGroup::X25519);
        assert_eq!(&client.pub_key()[MLKEM768_EK_LEN..], x);
    }
}
