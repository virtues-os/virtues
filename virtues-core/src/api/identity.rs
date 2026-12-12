//! `GET /api/box/identity` — who is this box, publicly.
//!
//! Exists for the two-boxes-on-one-LAN problem, seen live 2026-08-10: a prod
//! and a test box in one house rendered as two identical "Virtues box" chips
//! in the app, distinguishable only by IP. The subnet scan probes an endpoint
//! that proves *a* box exists without learning anything about it; this is the
//! endpoint it asks next.
//!
//! Deliberately public (LAN-readable, pre-auth) and deliberately tiny. The
//! label is the server's number ("Virtues 4812", [`public_label`]), which the
//! box already broadcasts in its AP SSID and BLE advertisement — a stranger
//! on the LAN learns nothing the airwaves don't already say. It is never the
//! owner's name: a server on a Mac answers this on every network the Mac
//! joins, and "Nick's server" would tell a café who is sitting there. The
//! owner's name for the server ([`box_label`]) goes only to surfaces the owner
//! reaches. `claimed` is already public via `/api/setup/state`. Version and
//! everything else stay off this surface; discovery needs a name and a state,
//! not a fingerprint.
//!
//! `linked` is the same kind of fact and earns its place the same way: the
//! app's setup flow has to know whether the box still needs step 2, and the
//! alternative is asking the person to read their own hardware and report
//! back. It is one bit — "does an account key exist" — never the key, never
//! the account, never the code. A stranger learns that a box they can already
//! see is or isn't paying for relay reach, which changes nothing they could
//! do about it.

use axum::{extract::State, response::IntoResponse, Json};

use crate::server::AppState;

/// The owner's name and the assistant's, each if set.
async fn names(pool: &sqlx::PgPool) -> (Option<String>, Option<String>) {
    let person = match sqlx::query_scalar::<_, Option<String>>(
        "SELECT preferred_name FROM app_user_profile LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    {
        Ok(v) => v.flatten(),
        Err(e) => {
            tracing::warn!(error = %e, "box label: couldn't read the owner's name");
            None
        }
    };
    let assistant = crate::api::assistant_profile::get_assistant_name(pool).await.ok();
    let set = |s: Option<String>| s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    (set(person), set(assistant))
}

/// What the owner calls this box: the atlas link page, which the owner signs
/// in to. "Virtues 4812" until it has an owner; after, the owner's: "Nick's
/// server". Never for an unpaired caller ([`public_label`]). The owner, not
/// the assistant, because most people keep the default assistant name, and
/// the same name in every house tells no two servers apart. A renamed
/// assistant ("Juno's server") stands in only until the owner has said what
/// to call them; the default name never does, since "Virtues's server" says
/// nothing.
pub async fn box_label(pool: &sqlx::PgPool) -> String {
    if crate::api::pair::is_unclaimed(pool).await {
        return format!("Virtues {}", crate::codename::box_number());
    }
    let (person, assistant) = names(pool).await;
    list_name(person.as_deref(), assistant.as_deref())
}

fn list_name(person: Option<&str>, assistant: Option<&str>) -> String {
    let default = crate::api::assistant_profile::DEFAULT_ASSISTANT_NAME;
    match (person, assistant) {
        (Some(p), _) => format!("{p}'s server"),
        // "Virtues" was the default before Ada, and tells no servers apart either.
        (None, Some(a)) if a != default && a != "Virtues" => format!("{a}'s server"),
        _ => "Your server".into(),
    }
}

/// The label this server gives anyone who asks without pairing: its number,
/// claimed or not. A machine with no machine id (a Mac) has the number
/// "0000", which tells no two servers apart, so it is just "Virtues".
pub fn public_label() -> String {
    public_label_for(&crate::codename::box_number())
}

fn public_label_for(number: &str) -> String {
    if number == "0000" {
        "Virtues".into()
    } else {
        format!("Virtues {number}")
    }
}

pub async fn identity_handler(State(state): State<AppState>) -> impl IntoResponse {
    let pool = state.db.pool();
    Json(serde_json::json!({
        // Machine-shaped ("virtues-4812") and for people ("Virtues 4812").
        // Older apps read `label` as it is.
        "name": format!("virtues-{}", crate::codename::box_number()),
        "label": public_label(),
        // Fails CLOSED — a DB blip must not tell the LAN this box is unclaimed.
        "claimed": !crate::api::pair::is_unclaimed(pool).await,
        // Setup's step 2, as one bit — see the module docs.
        "linked": crate::virtues_api::renew::read_api_key(pool)
            .await
            .ok()
            .flatten()
            .is_some(),
        "online": crate::cli::link::has_internet(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_public_label_is_the_number_only() {
        assert_eq!(public_label_for("4812"), "Virtues 4812");
        assert_eq!(public_label_for("0000"), "Virtues");
    }

    #[test]
    fn a_list_names_the_owner_first() {
        assert_eq!(list_name(Some("Nick"), Some("Ari")), "Nick's server");
        assert_eq!(list_name(None, Some("Juno")), "Juno's server", "until the owner has a name");
        assert_eq!(list_name(None, Some("Ada")), "Your server", "the default name tells no servers apart");
        assert_eq!(list_name(None, Some("Virtues")), "Your server", "nor does the default before it");
        assert_eq!(list_name(None, None), "Your server");
    }
}
