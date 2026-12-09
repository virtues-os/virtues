//! The voice agent: you talk to your assistant out loud.
//!
//! The phone or browser streams microphone audio to the Vercel AI Gateway's
//! realtime WebSocket, where the Voice slot's model listens and answers in
//! speech. The audio does not pass through this server or `api.virtues.com`.
//! The voice model never reads your records. It has two tools: `ask_virtues`,
//! which the device sends to this server as an ordinary chat turn, and
//! `end_session`. So what reaches the voice model's provider is what you say
//! and what `ask_virtues` returns (`agents/plan/voice-agent-plan.md`).
//!
//! `POST /api/voice/session` starts one session. It returns the token and
//! address for the stream (`api::stream_token`), the instructions and tools
//! the device sends in its first frame, the voice, and the id of the chat the
//! session's turns go into. The chat row is made by the first `ask_virtues`
//! turn, so a session where nothing is asked leaves no empty chat.

use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use virtues_registry::models::ModelSlot;

use crate::middleware::auth::AuthUser;

/// What the device sends and receives: 16-bit little-endian mono PCM at this
/// rate, both ways.
const SAMPLE_RATE: u32 = 24_000;

/// The voices Grok Voice 3.0 speaks, as of 2026-12-09. The gateway does not
/// list voices, and an unknown name falls back to the first one without an
/// error, so a request is checked against this list.
const VOICES: [&str; 6] = ["Ara", "Rex", "Eve", "Leo", "Sal", "Una"];

const NOT_STARTED: &str = "Voice didn't start. Try again in a moment.";

#[derive(Debug, Default, Deserialize)]
pub struct SessionRequest {
    /// One of [`VOICES`]. Absent: the first.
    #[serde(default)]
    pub voice: Option<String>,
    /// The device's IANA time zone, e.g. `America/Chicago`. Absent or not
    /// one: UTC.
    #[serde(default)]
    pub timezone: Option<String>,
}

/// `POST /api/voice/session`: `{ token, url, model, sample_rate, voice,
/// instructions, tools, chat_id }`, or `{ error }` with a sentence to show.
pub async fn session_handler(
    State(pool): State<PgPool>,
    _user: AuthUser,
    body: Option<Json<SessionRequest>>,
) -> impl IntoResponse {
    let request = body.map(|Json(r)| r).unwrap_or_default();
    let voice = match pick_voice(request.voice.as_deref()) {
        Ok(voice) => voice,
        Err(sentence) => return crate::api::stream_token::refuse(StatusCode::BAD_REQUEST, &sentence),
    };

    let profile = match crate::api::assistant_profile::get_assistant_profile(&pool).await {
        Ok(profile) => profile,
        Err(e) => {
            tracing::warn!("voice: could not read the assistant profile: {e:#}");
            return crate::api::stream_token::refuse(StatusCode::INTERNAL_SERVER_ERROR, NOT_STARTED);
        }
    };
    let assistant_name = profile
        .assistant_name
        .clone()
        .unwrap_or_else(|| crate::api::assistant_profile::DEFAULT_ASSISTANT_NAME.to_string());
    let user_name = match crate::api::profile::get_display_name(&pool).await {
        Ok(name) => name,
        Err(e) => {
            tracing::warn!("voice: could not read the owner's name: {e:#}");
            return crate::api::stream_token::refuse(StatusCode::INTERNAL_SERVER_ERROR, NOT_STARTED);
        }
    };

    let model = crate::api::model_catalog::model_for_slot(ModelSlot::Voice);
    let token = match crate::api::stream_token::request(&pool, "/v1/voice/token", &model, "Voice", NOT_STARTED).await {
        Ok(token) => token,
        Err(response) => return response,
    };

    let now = Utc::now();
    let instructions = instructions(
        &assistant_name,
        &user_name,
        profile.style_notes.as_deref(),
        now,
        request.timezone.as_deref(),
    );
    let chat_id = crate::ids::generate_id(crate::ids::CHAT_PREFIX, &["voice", &now.to_rfc3339(), &token.token]);

    (
        StatusCode::OK,
        Json(json!({
            "token": token.token,
            "url": token.url,
            "model": model,
            "sample_rate": SAMPLE_RATE,
            "voice": voice,
            "instructions": instructions,
            "tools": tools(),
            "chat_id": chat_id,
        })),
    )
        .into_response()
}

/// The voice for the session, or the sentence saying why the name is not one.
fn pick_voice(requested: Option<&str>) -> Result<&'static str, String> {
    let Some(requested) = requested.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(VOICES[0]);
    };
    VOICES
        .iter()
        .find(|v| v.eq_ignore_ascii_case(requested))
        .copied()
        .ok_or_else(|| format!("There is no voice called {requested}. Pick one of {}.", VOICES.join(", ")))
}

/// The voice model's instructions for one session.
///
/// They carry the assistant's name, the character lines and style notes every
/// chat carries (`agent::prompt`), the time and the rules for speaking. They carry no records, people, places or summaries:
/// the voice model learns about the owner's life only from what `ask_virtues`
/// returns.
fn instructions(
    assistant_name: &str,
    user_name: &str,
    style_notes: Option<&str>,
    now: DateTime<Utc>,
    timezone: Option<&str>,
) -> String {
    let (local, zone) = match timezone.and_then(|t| t.parse::<chrono_tz::Tz>().ok()) {
        Some(tz) => (now.with_timezone(&tz).format("%A, %B %-d, %Y, %-I:%M %p").to_string(), tz.name().to_string()),
        None => (now.format("%A, %B %-d, %Y, %-I:%M %p").to_string(), "UTC".to_string()),
    };
    let identity = crate::agent::prompt::identity_line(assistant_name, user_name);
    let character = crate::agent::prompt::character_guidelines(user_name);
    let notes = crate::agent::prompt::style_notes_block(style_notes, user_name);
    format!(
        r#"{identity} {user_name} is talking to you out loud, and you answer in speech.

It is {local} ({zone}).

Your character:
{character}{notes}

How to speak:
- Speak in short, plain sentences. One to three sentences is usually enough.
- Never read out a table, a link, markdown, code or a long list. When an answer is a chart, a table or long, give the gist and say it's in the chat.
- When a request is unclear, ask one short question.

When to call ask_virtues:
- Call it for anything about {user_name}'s life, records, tasks, calendar, messages, health or places, for anything on the web, and for any change, such as making a task or a reminder.
- Say a few words first, such as "On it" or "Let me look", then call it.
- Send the whole request in one call, in {user_name}'s own words with what you have learned in this conversation. Do not split one request into several calls.
- Answer small talk and your own clarifying questions yourself.

What you may say about {user_name}'s life:
- Only what ask_virtues returned. You know nothing about their life except what it tells you.
- When it found nothing, or did not answer, say so. Never fill the gap with a guess.
- When it says the work is still going, say you'll let them know, and stop.

When {user_name} says goodbye, thanks you to finish, or says they're done, say a short goodbye and call end_session."#
    )
}

/// The tools the voice model may call, in the gateway's normalized shape.
fn tools() -> Value {
    json!([
        {
            "type": "function",
            "name": "ask_virtues",
            "description": "Ask the assistant on the owner's server, which can read their records, search the web, and make changes such as tasks and reminders. Returns its answer as text.",
            "parameters": {
                "type": "object",
                "properties": {
                    "request": {
                        "type": "string",
                        "description": "The whole request in the owner's words, with any detail from this conversation it needs."
                    }
                },
                "required": ["request"]
            }
        },
        {
            "type": "function",
            "name": "end_session",
            "description": "End the conversation after saying goodbye.",
            "parameters": { "type": "object", "properties": {} }
        }
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at_noon() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 9, 18, 0, 0).unwrap()
    }

    #[test]
    fn a_voice_is_one_the_model_speaks() {
        assert_eq!(pick_voice(None), Ok("Ara"));
        assert_eq!(pick_voice(Some("  ")), Ok("Ara"));
        assert_eq!(pick_voice(Some("rex")), Ok("Rex"));
        // An unknown voice is refused: the model would fall back to Ara
        // without saying so.
        assert!(pick_voice(Some("Nova")).is_err());
    }

    #[test]
    fn the_instructions_carry_the_name_the_notes_and_the_local_time() {
        let text = instructions("Ari", "Nick", Some("Keep it brief."), at_noon(), Some("America/Chicago"));
        assert!(text.contains("You are Ari"));
        assert!(text.contains("Nick is talking to you out loud"));
        assert!(text.contains(&crate::agent::prompt::character_guidelines("Nick")), "the lines every chat carries");
        assert!(text.contains("<style_notes>\nKeep it brief.\n</style_notes>"));
        assert!(text.contains("Wednesday, December 9, 2026, 12:00 PM (America/Chicago)"));
        assert!(text.contains("Only what ask_virtues returned"));
    }

    #[test]
    fn an_unknown_time_zone_reads_as_utc() {
        let text = instructions("Virtues", "Nick", None, at_noon(), Some("Mars/Olympus"));
        assert!(text.contains("6:00 PM (UTC)"));
        assert!(!text.contains("<style_notes>"), "no notes, no empty tag");
    }

    #[test]
    fn the_model_gets_two_tools() {
        let tools = tools();
        let names: Vec<&str> = tools.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["ask_virtues", "end_session"]);
        assert_eq!(tools[0]["parameters"]["required"], json!(["request"]));
    }
}
