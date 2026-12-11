//! Normalizing the identifiers a person answers to.
//!
//! This is the join that never happened. `wiki_people` holds hundreds of contacts, and
//! `data_communication_message` holds thousands of messages, and NONE of them are
//! connected — because the two sides spell the same person differently:
//!
//! ```text
//! iOS Contacts →  "(512) 555-0142"     (however you typed it)
//! chat.db      →  "+15125550142"       (E.164)
//! ```
//!
//! As strings those never match, so every message says `+15125550100` and none say
//! "Nick". Contacts were stored RAW, and the only matcher was a `LIKE '%digits%'`
//! substring scan over JSONB — which is both unindexed and wrong: a 7-digit number
//! matches inside a different country's 11-digit number.
//!
//! So: one normal form, computed once, on both sides. Phones become E.164; emails
//! become lowercase. Everything else (a short code like `12345`, a service handle)
//! passes through as-is — those aren't people, and pretending otherwise would
//! invent relationships.

/// The normal form of a phone number or email, or `None` if it isn't one we can
/// meaningfully key on.
pub fn normalize_handle(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains('@') {
        return Some(trimmed.to_ascii_lowercase());
    }
    normalize_phone(trimmed)
}

/// A phone number in E.164 (`+15125550142`), or `None` if it isn't one.
///
/// The country-code inference is deliberately narrow: a bare 10-digit number is
/// assumed North American, because that is what an iPhone in the US actually hands
/// you, and guessing wider would silently merge strangers. Anything shorter than 7
/// digits is a short code (`12345`, `654321`) — a bank, a 2FA robot, not a person —
/// and gets no handle at all, so it can never resolve to a human.
pub fn normalize_phone(raw: &str) -> Option<String> {
    let had_plus = raw.trim_start().starts_with('+');
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();

    if digits.len() < 7 {
        return None; // short code / junk — not a person
    }

    Some(match digits.len() {
        // Already international, or explicitly written as such.
        _ if had_plus => format!("+{digits}"),
        // 15125550142 → +15125550142
        11 if digits.starts_with('1') => format!("+{digits}"),
        // 5125550142 → +15125550142  (NANP, the common iPhone case)
        10 => format!("+1{digits}"),
        // Anything else: keep the digits, flagged international, rather than
        // guessing a country and inventing a match.
        _ => format!("+{digits}"),
    })
}

/// Every normalized handle for a contact — its emails and phones, in one set to be
/// stored on the person and indexed. Resolution is then a single containment check.
pub fn normalized_handles<'a>(
    emails: impl IntoIterator<Item = &'a str>,
    phones: impl IntoIterator<Item = &'a str>,
) -> Vec<String> {
    let mut out: Vec<String> = emails
        .into_iter()
        .chain(phones)
        .filter_map(normalize_handle)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Does this address belong to a machine rather than a person?
///
/// Narrow on purpose. Entity resolution uses it only to *refuse* a new
/// person, and an email thread only automated senders wrote is kept without
/// a title or summary. For a person: a false
/// positive costs one person you can still add by hand, a false negative a
/// robot on your People list.
pub fn is_automated_address(addr: &str) -> bool {
    let Some((local, domain)) = addr.rsplit_once('@') else {
        return true;
    };
    let local = local.split('+').next().unwrap_or(local).to_ascii_lowercase();
    let domain = domain.to_ascii_lowercase();
    // Rooms, resource calendars and group calendars are attendees, not people.
    if domain.ends_with("calendar.google.com") {
        return true;
    }
    let squashed: String = local.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    const PREFIXES: [&str; 3] = ["noreply", "donotreply", "mailerdaemon"];
    if PREFIXES.iter().any(|p| squashed.starts_with(p)) {
        return true;
    }
    const EXACT: [&str; 22] = [
        "notifications", "notification", "notify", "alerts", "alert", "billing",
        "info", "news", "newsletter", "newsletters", "updates", "postmaster",
        "bounce", "bounces", "receipts", "receipt", "marketing", "support",
        "invoice", "invoices", "calendar", "reply",
    ];
    EXACT.contains(&squashed.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_join_that_never_happened() {
        // The exact pair that left every contact with 0 resolved messages.
        assert_eq!(
            normalize_handle("(512) 555-0142"),
            normalize_handle("+15125550142")
        );
        assert_eq!(normalize_handle("512-555-0142").unwrap(), "+15125550142");
        assert_eq!(normalize_handle("+1 (512) 555-0142").unwrap(), "+15125550142");
        assert_eq!(normalize_handle("15125550142").unwrap(), "+15125550142");
    }

    #[test]
    fn emails_are_lowercased() {
        assert_eq!(normalize_handle("Nick@Example.com").unwrap(), "nick@example.com");
    }

    #[test]
    fn short_codes_are_not_people() {
        // A bank's 2FA sender must never resolve to a human.
        assert_eq!(normalize_phone("12345"), None);
        assert_eq!(normalize_phone("654321"), None);
    }

    #[test]
    fn distinct_numbers_stay_distinct() {
        // The old matcher was a substring scan: a 7-digit number matched INSIDE an
        // 11-digit one, silently attributing messages to the wrong person.
        let a = normalize_phone("+15125550142").unwrap();
        let b = normalize_phone("+445125550142").unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn international_is_preserved() {
        assert_eq!(normalize_phone("+44 20 7946 0958").unwrap(), "+442079460958");
    }

    #[test]
    fn machines_are_not_people() {
        for a in [
            "no-reply@shop.example.com",
            "noreply+1234@example.com",
            "do_not_reply@example.com",
            "notifications@example.com",
            "info@example.com",
            "c_123abc@resource.calendar.google.com",
            "team_abc@group.calendar.google.com",
            "not-an-address",
        ] {
            assert!(is_automated_address(a), "{a}");
        }
        for a in ["nick@example.com", "david.okafor@example.com", "supporting.cast@example.com"] {
            assert!(!is_automated_address(a), "{a}");
        }
    }
}
