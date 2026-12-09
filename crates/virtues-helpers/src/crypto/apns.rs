//! The token Apple's push service takes from a provider: a JWT signed with
//! ES256 by a `.p8` key of the Apple team that publishes the app
//! (`services/virtues-api/src/routes/apns.rs` sends it).
//!
//! Apple refuses a token older than an hour and answers
//! `TooManyProviderTokenUpdates` when a provider makes them more often than
//! every 20 minutes, so the caller keeps one token and makes a new one when
//! it is about 50 minutes old.
//!
//! The key can send a notification to every phone that runs the app, so it
//! stays in virtues-api's environment and never goes to a box.

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

use super::CryptoError;

/// Signs provider tokens for one key.
pub struct ApnsSigner {
    key: EcdsaKeyPair,
    rng: SystemRandom,
    key_id: String,
    team_id: String,
}

impl ApnsSigner {
    /// `p8` is the key as Apple issued it. The whole file works, with its
    /// `-----BEGIN PRIVATE KEY-----` lines, and so does the base64 between
    /// them on one line, which is the form an env file can hold. `\n` written
    /// as two characters is ignored too.
    ///
    /// Errors never include any of the key.
    pub fn from_p8(p8: &str, key_id: &str, team_id: &str) -> Result<Self, CryptoError> {
        let body: String = p8
            .replace("\\n", "\n")
            .lines()
            .filter(|l| !l.trim_start().starts_with("-----"))
            .flat_map(|l| l.chars())
            .filter(|c| !c.is_whitespace())
            .collect();
        let der = STANDARD
            .decode(body)
            .map_err(|_| CryptoError::InvalidKey("the APNs key is not base64".into()))?;
        let rng = SystemRandom::new();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der, &rng)
            .map_err(|_| CryptoError::InvalidKey("the APNs key is not a P-256 PKCS#8 key".into()))?;
        let key_id = key_id.trim();
        let team_id = team_id.trim();
        // Both go into the token as plain JSON strings. Apple issues them as
        // ten letters and digits; anything else is a pasting mistake.
        for (name, v) in [("key id", key_id), ("team id", team_id)] {
            if v.is_empty() || !v.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err(CryptoError::InvalidKey(format!("the APNs {name} must be letters and digits")));
            }
        }
        Ok(Self { key, rng, key_id: key_id.to_owned(), team_id: team_id.to_owned() })
    }

    /// A token issued at `issued_at` (seconds since the epoch). It goes in
    /// the `authorization: bearer` header of each send.
    pub fn token(&self, issued_at: i64) -> Result<String, CryptoError> {
        let header = format!(r#"{{"alg":"ES256","kid":"{}"}}"#, self.key_id);
        let claims = format!(r#"{{"iss":"{}","iat":{issued_at}}}"#, self.team_id);
        let signing_input =
            format!("{}.{}", URL_SAFE_NO_PAD.encode(header), URL_SAFE_NO_PAD.encode(claims));
        // FIXED signing gives r || s, 64 bytes, which is the JWS form of an
        // ES256 signature. ASN.1 signing would give a DER sequence Apple refuses.
        let sig = self
            .key
            .sign(&self.rng, signing_input.as_bytes())
            .map_err(|_| CryptoError::EncryptionFailed)?;
        Ok(format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{KeyPair, UnparsedPublicKey, ECDSA_P256_SHA256_FIXED};

    /// A key made for this test, in the shape Apple's download has.
    fn p8() -> (String, Vec<u8>) {
        let rng = SystemRandom::new();
        let der = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let b64 = STANDARD.encode(der.as_ref());
        let lines: Vec<&str> = b64.as_bytes().chunks(64).map(|c| std::str::from_utf8(c).unwrap()).collect();
        let pem = format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n", lines.join("\n"));
        let public = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, der.as_ref(), &rng)
            .unwrap()
            .public_key()
            .as_ref()
            .to_vec();
        (pem, public)
    }

    #[test]
    fn a_token_names_the_key_and_team_and_verifies() {
        let (pem, public) = p8();
        let signer = ApnsSigner::from_p8(&pem, "ABC123DEFG", "TEAM456789").unwrap();
        let token = signer.token(1_900_000_000).unwrap();

        let parts: Vec<&str> = token.split('.').collect();
        assert_eq!(parts.len(), 3);
        let header: serde_json::Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
        let claims: serde_json::Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(header, serde_json::json!({ "alg": "ES256", "kid": "ABC123DEFG" }));
        assert_eq!(claims, serde_json::json!({ "iss": "TEAM456789", "iat": 1_900_000_000 }));

        let sig = URL_SAFE_NO_PAD.decode(parts[2]).unwrap();
        assert_eq!(sig.len(), 64, "r || s, not DER");
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, public)
            .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig)
            .expect("the signature verifies with the key's public half");
    }

    #[test]
    fn the_key_reads_from_one_line_and_from_escaped_newlines() {
        let (pem, _) = p8();
        let one_line: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
        assert!(ApnsSigner::from_p8(&one_line, "ABC123DEFG", "TEAM456789").is_ok());
        assert!(ApnsSigner::from_p8(&pem.replace('\n', "\\n"), "ABC123DEFG", "TEAM456789").is_ok());
    }

    #[test]
    fn a_bad_key_or_id_is_refused_without_echoing_it() {
        let err = ApnsSigner::from_p8("not a key", "ABC123DEFG", "TEAM456789").err().unwrap().to_string();
        assert!(!err.contains("not a key"), "{err}");
        let (pem, _) = p8();
        assert!(ApnsSigner::from_p8(&pem, "ABC\"1", "TEAM456789").is_err());
        assert!(ApnsSigner::from_p8(&pem, "ABC123DEFG", "").is_err());
    }
}
