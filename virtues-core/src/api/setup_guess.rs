//! What Meet the assistant fills in before anyone has typed
//! (`GET /api/setup/guesses`): what to call you and where home is, each with
//! where it came from, so the step can say so under the field.
//!
//! The name is the first name on the mail you send most, else on your
//! profile's full name. Home is the city of the place you sleep most
//! (`place_review::home_city`). Read in code with no model call. A guess is
//! only a starting value: nothing here is saved, and the step saves what the
//! person leaves in the field.

use axum::{extract::State, response::IntoResponse, response::Response, Json};
use chrono::{Duration, Utc};
use serde::Serialize;
use sqlx::PgPool;

use crate::error::Result;
use crate::server::AppState;

/// How far back sent mail is read for the name.
const MAIL_DAYS: i64 = 365;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct NameGuess {
    pub value: String,
    /// `mail` or `profile`.
    pub from: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct HomeGuess {
    pub city: String,
    /// The IANA zone of the place, such as `Europe/Lisbon`.
    pub zone: String,
    /// `places`.
    pub from: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Guesses {
    pub name: Option<NameGuess>,
    pub home: Option<HomeGuess>,
}

/// The name a person goes by, from a sender name: the first word, or the
/// part after the comma in "Last, First". `None` for an address or a name
/// with no letters.
fn first_name(raw: &str) -> Option<String> {
    let raw = raw.trim().trim_matches('"').trim();
    if raw.is_empty() || raw.contains('@') {
        return None;
    }
    let given = match raw.split_once(',') {
        Some((_, after)) if !after.trim().is_empty() => after.trim(),
        _ => raw,
    };
    let word = given.split_whitespace().next()?;
    word.chars().any(char::is_alphabetic).then(|| word.to_string())
}

async fn name(pool: &PgPool) -> Result<Option<NameGuess>> {
    let senders: Vec<String> = sqlx::query_scalar(
        "SELECT from_name FROM data_communication_email
         WHERE direction = 'sent' AND from_name IS NOT NULL AND btrim(from_name) <> ''
           AND deleted_at_source IS NULL AND occurred_at >= $1
         GROUP BY from_name ORDER BY count(*) DESC, from_name LIMIT 5",
    )
    .bind(Utc::now() - Duration::days(MAIL_DAYS))
    .fetch_all(pool)
    .await?;
    if let Some(value) = senders.iter().find_map(|s| first_name(s)) {
        return Ok(Some(NameGuess { value, from: "mail" }));
    }
    let full: Option<String> = sqlx::query_scalar("SELECT full_name FROM app_user_profile LIMIT 1")
        .fetch_optional(pool)
        .await?
        // absent-ok: no profile row yet is a fresh box with no name on it.
        .flatten();
    Ok(full.as_deref().and_then(first_name).map(|value| NameGuess { value, from: "profile" }))
}

pub async fn guesses(pool: &PgPool) -> Result<Guesses> {
    let home = crate::api::place_review::home_city(pool)
        .await?
        .map(|(city, tz)| HomeGuess { city, zone: tz.name().to_string(), from: "places" });
    Ok(Guesses { name: name(pool).await?, home })
}

/// `GET /api/setup/guesses` -> [`Guesses`].
pub async fn guesses_handler(State(state): State<AppState>) -> Response {
    guesses(state.db.pool()).await.map(Json).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sender_name_gives_the_first_name() {
        assert_eq!(first_name("Nick Ari").as_deref(), Some("Nick"));
        assert_eq!(first_name("\"Okafor, David\"").as_deref(), Some("David"));
        assert_eq!(first_name("nick@example.com"), None);
        assert_eq!(first_name("  "), None);
        assert_eq!(first_name("1234"), None);
    }

    async fn sent(pool: &PgPool, id: &str, from_name: &str, direction: &str) {
        sqlx::query(
            "INSERT INTO data_communication_email
               (id, message_id, from_email, from_name, direction, occurred_at,
                source_stream_id, source_table, source_provider)
             VALUES ($1, $1, 'nick@example.com', $2, $3, now() - interval '2 days', $1, 'stream_gmail', 'google')",
        )
        .bind(id)
        .bind(from_name)
        .bind(direction)
        .execute(pool)
        .await
        .unwrap();
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_name_is_the_one_on_the_mail_you_send_most(pool: PgPool) -> sqlx::Result<()> {
        sent(&pool, "e1", "Nick Ari", "sent").await;
        sent(&pool, "e2", "Nick Ari", "sent").await;
        sent(&pool, "e3", "N. Ari (work)", "sent").await;
        // Mail to you carries other people's names.
        sent(&pool, "e4", "David Okafor", "received").await;
        sent(&pool, "e5", "David Okafor", "received").await;
        sent(&pool, "e6", "David Okafor", "received").await;
        let g = guesses(&pool).await.unwrap();
        assert_eq!(g.name, Some(NameGuess { value: "Nick".into(), from: "mail" }));
        Ok(())
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn without_mail_the_profile_name_is_used_and_nothing_else_is_made_up(pool: PgPool) -> sqlx::Result<()> {
        let g = guesses(&pool).await.unwrap();
        assert_eq!(g, Guesses { name: None, home: None });
        sqlx::query("UPDATE app_user_profile SET full_name = 'Nick Ari'").execute(&pool).await?;
        let g = guesses(&pool).await.unwrap();
        assert_eq!(g.name, Some(NameGuess { value: "Nick".into(), from: "profile" }));
        Ok(())
    }
}
