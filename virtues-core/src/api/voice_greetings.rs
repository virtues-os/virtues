//! The voice agent's greetings: short spoken lines the phone plays the moment
//! you pause after the wake word, before any session is open.
//!
//! Your server writes up to ten lines in the assistant's manner with one Lite
//! call (the assistant's name and style notes in, one line each out), renders
//! each to audio in one voice through `api.virtues.com`'s speech route
//! (`POST /v1/voice/speech`, which holds the gateway key and pins zero
//! retention), and stores the clips under the state root. When the call fails
//! or returns too few usable lines, a fixed set is used, so a greeting never
//! depends on the Lite model answering well.
//!
//! The set is rewritten when it is asked for and its version no longer
//! matches: the version is a hash of the speech model, the voice, the
//! assistant's name and the style notes. The phone keeps the clips and asks
//! again when it opens; a new version means it downloads the set again.
//!
//! A greeting says only that the assistant is ready. It never mentions time
//! since you last talked, a missed day, a streak or anything from your record,
//! and the Lite call is given nothing from the record.

use std::path::{Path, PathBuf};

use axum::{
    extract::{Path as UrlPath, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use base64::Engine;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use virtues_registry::models::ModelSlot;

use crate::api::stream_token::refuse;
use crate::middleware::auth::AuthUser;

/// How many greetings a set holds.
const COUNT: usize = 10;

/// Fewer usable lines than this from the Lite call, and the fixed set is used.
const FEWEST_WRITTEN: usize = 5;

/// The longest greeting kept, in words and in characters.
const MOST_WORDS: usize = 5;
const MOST_CHARACTERS: usize = 40;

/// Lines rendered at once.
const RENDERS_AT_ONCE: usize = 4;

/// Bumped when the way a set is written or stored changes, so every phone
/// downloads the new set.
const FORMAT: u32 = 1;

/// Used when the Lite call fails or writes too few usable lines.
const FIXED: [&str; COUNT] = [
    "I'm here.",
    "Yes?",
    "Go ahead.",
    "What can I do?",
    "How can I help?",
    "Listening.",
    "Hey, what's up?",
    "Ready when you are.",
    "What do you need?",
    "I'm listening.",
];

/// Words that tie a greeting to time or to something you did or did not do.
/// A written line containing one is dropped.
const REFUSED_WORDS: [&str; 22] = [
    "again", "back", "been", "earlier", "evening", "forgot", "haven't", "lately", "last", "late",
    "long", "miss", "missed", "morning", "night", "since", "streak", "today", "tonight", "week",
    "while", "yesterday",
];

const NOT_MADE: &str = "Greetings couldn't be made. Try again in a while.";

/// Where greeting sets live: `VIRTUES_GREETINGS_DIR`, then `greetings` under
/// the state root, then `data/greetings` in a dev checkout.
fn state_dir() -> PathBuf {
    crate::paths::state_path("VIRTUES_GREETINGS_DIR", "greetings")
}

/// One voice's stored set, as written to `manifest.json` beside the clips.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Manifest {
    version: String,
    voice: String,
    lines: Vec<String>,
}

#[derive(Deserialize)]
pub struct GreetingsQuery {
    /// Absent: the voice chosen in Settings.
    #[serde(default)]
    voice: Option<String>,
}

/// `GET /api/voice/greetings?voice=Ara`: `{ version, voice, clips: [{ index,
/// text, url }] }`, rendering the set first when it is missing or out of
/// date, or `{ error }` with a sentence to show.
pub async fn greetings_handler(
    State(pool): State<PgPool>,
    _user: AuthUser,
    Query(query): Query<GreetingsQuery>,
) -> Response {
    let profile = match crate::api::assistant_profile::get_assistant_profile(&pool).await {
        Ok(profile) => profile,
        Err(e) => {
            tracing::warn!("greetings: could not read the assistant profile: {e:#}");
            return refuse(StatusCode::INTERNAL_SERVER_ERROR, NOT_MADE);
        }
    };
    let requested = query.voice.as_deref().or(profile.voice.as_deref()).unwrap_or_default();
    let Some(voice) = voice_name(requested) else {
        return refuse(StatusCode::BAD_REQUEST, "That is not a voice.");
    };
    let name = profile
        .assistant_name
        .clone()
        .unwrap_or_else(|| crate::api::assistant_profile::DEFAULT_ASSISTANT_NAME.to_string());
    let notes = profile.style_notes.clone().unwrap_or_default();
    let model = crate::api::model_catalog::model_for_slot(ModelSlot::Speech);
    let version = version_for(&model, voice, &name, &notes);
    let dir = state_dir().join(voice.to_ascii_lowercase());

    // One render at a time, so two phones asking at once pay once.
    static RENDERING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _rendering = RENDERING.lock().await;
    let manifest = match current(&dir, &version) {
        Some(manifest) => manifest,
        None => match render(&pool, &dir, &model, voice, &name, &notes, &version).await {
            Ok(manifest) => manifest,
            Err(refusal) => return refusal,
        },
    };
    Json(listing(&manifest)).into_response()
}

/// `GET /api/voice/greetings/:voice/:index`: one clip, `audio/mpeg`.
pub async fn clip_handler(_user: AuthUser, UrlPath((voice, index)): UrlPath<(String, usize)>) -> Response {
    let Some(voice) = voice_name(&voice) else {
        return refuse(StatusCode::NOT_FOUND, "There is no such greeting.");
    };
    let path = state_dir().join(voice.to_ascii_lowercase()).join(clip_file(index));
    match tokio::fs::read(&path).await {
        Ok(bytes) => ([(header::CONTENT_TYPE, "audio/mpeg"), (header::CACHE_CONTROL, "no-cache")], bytes).into_response(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            refuse(StatusCode::NOT_FOUND, "There is no such greeting.")
        }
        Err(e) => {
            tracing::warn!(path = %path.display(), "greetings: could not read a clip: {e}");
            refuse(StatusCode::INTERNAL_SERVER_ERROR, NOT_MADE)
        }
    }
}

/// One of the voices sessions offer, spelled as listed, so it is safe as a
/// folder name. Empty means the first voice, as in a session.
fn voice_name(requested: &str) -> Option<&'static str> {
    crate::api::voice::pick_voice(Some(requested)).ok()
}

fn clip_file(index: usize) -> String {
    format!("{index}.mp3")
}

/// The set's version: it changes when anything that shapes the clips does.
fn version_for(model: &str, voice: &str, name: &str, notes: &str) -> String {
    let mut hash = Sha256::new();
    for part in [FORMAT.to_string().as_str(), model, &voice.to_ascii_lowercase(), name.trim(), notes.trim()] {
        hash.update(part.as_bytes());
        hash.update([0]);
    }
    hex::encode(&hash.finalize()[..8])
}

/// The stored set when it has this version and every clip is on disk.
fn current(dir: &Path, version: &str) -> Option<Manifest> {
    // Absent or unreadable both mean "render again".
    let text = std::fs::read_to_string(dir.join("manifest.json")).ok()?;
    let manifest: Manifest = serde_json::from_str(&text).ok()?;
    let whole = manifest.version == version
        && !manifest.lines.is_empty()
        && (0..manifest.lines.len()).all(|i| dir.join(clip_file(i)).is_file());
    whole.then_some(manifest)
}

fn listing(manifest: &Manifest) -> serde_json::Value {
    let clips: Vec<_> = manifest
        .lines
        .iter()
        .enumerate()
        .map(|(index, text)| {
            json!({
                "index": index,
                "text": text,
                "url": format!("/api/voice/greetings/{}/{index}?v={}", manifest.voice, manifest.version),
            })
        })
        .collect();
    json!({ "version": manifest.version, "voice": manifest.voice, "clips": clips })
}

/// Write the lines, render each, and replace the stored set.
async fn render(
    pool: &PgPool,
    dir: &Path,
    model: &str,
    voice: &str,
    name: &str,
    notes: &str,
    version: &str,
) -> Result<Manifest, Response> {
    let lines = write_lines(pool, name, notes).await;
    let client = crate::virtues_api::client::BearerClient::from_env(pool.clone());
    // Owned per line: a stream of futures borrowing from this frame is not
    // `Send` enough for an axum handler.
    let rendered: Vec<Result<Vec<u8>, Response>> = futures::stream::iter(lines.clone())
        .map(|line| {
            let (client, model, voice) = (client.clone(), model.to_string(), voice.to_string());
            async move { speak(&client, &model, &voice, &line).await }
        })
        .buffered(RENDERS_AT_ONCE)
        .collect()
        .await;
    // Each rendered line is already paid for, so a line that failed is
    // dropped and the rest are kept: a retry would pay for all of them again.
    let mut kept = Vec::new();
    let mut clips = Vec::new();
    let mut refusal = None;
    for (line, clip) in lines.into_iter().zip(rendered) {
        match clip {
            Ok(bytes) => {
                kept.push(line);
                clips.push(bytes);
            }
            Err(e) => refusal = Some(e),
        }
    }
    if clips.is_empty() {
        return Err(refusal.unwrap_or_else(|| refuse(StatusCode::BAD_GATEWAY, NOT_MADE)));
    }

    let manifest = Manifest { version: version.to_string(), voice: voice.to_string(), lines: kept };
    store(dir, &manifest, &clips).map_err(|e| {
        tracing::warn!(dir = %dir.display(), "greetings: could not store the set: {e:#}");
        refuse(StatusCode::INTERNAL_SERVER_ERROR, NOT_MADE)
    })?;
    Ok(manifest)
}

/// One line spoken, as MP3 bytes.
async fn speak(
    client: &crate::virtues_api::client::BearerClient,
    model: &str,
    voice: &str,
    line: &str,
) -> Result<Vec<u8>, Response> {
    let body = json!({ "model": model, "text": line, "voice": voice });
    let resp = client.post_json("/v1/voice/speech", &body).await.map_err(|e| {
        tracing::warn!("greetings: the speech route did not answer: {e:#}");
        refuse(StatusCode::BAD_GATEWAY, NOT_MADE)
    })?;
    if resp.status == 402 {
        let sentence = crate::virtues_api::client::payment_required_message(&resp.body, "voice_greetings");
        return Err(refuse(StatusCode::PAYMENT_REQUIRED, &sentence));
    }
    if resp.status == 400 && resp.body["error"]["code"] == "unknown_voice" {
        return Err(refuse(StatusCode::BAD_REQUEST, &format!("There is no voice called {voice}.")));
    }
    if !resp.is_success() {
        tracing::warn!(status = resp.status, body = %resp.body, "greetings: the speech route refused a line");
        return Err(refuse(StatusCode::BAD_GATEWAY, NOT_MADE));
    }
    resp.body["audio"]
        .as_str()
        .and_then(|audio| base64::engine::general_purpose::STANDARD.decode(audio).ok())
        .filter(|bytes| !bytes.is_empty())
        .ok_or_else(|| {
            tracing::warn!("greetings: the speech route answered without audio");
            refuse(StatusCode::BAD_GATEWAY, NOT_MADE)
        })
}

/// Write the set to a fresh folder beside `dir`, then put it in place.
fn store(dir: &Path, manifest: &Manifest, clips: &[Vec<u8>]) -> anyhow::Result<()> {
    let parent = dir.parent().ok_or_else(|| anyhow::anyhow!("no parent folder"))?;
    std::fs::create_dir_all(parent)?;
    let fresh = parent.join(format!(".{}-{}", manifest.voice.to_ascii_lowercase(), manifest.version));
    if fresh.exists() {
        std::fs::remove_dir_all(&fresh)?;
    }
    std::fs::create_dir_all(&fresh)?;
    for (index, clip) in clips.iter().enumerate() {
        std::fs::write(fresh.join(clip_file(index)), clip)?;
    }
    std::fs::write(fresh.join("manifest.json"), serde_json::to_vec_pretty(manifest)?)?;
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    std::fs::rename(&fresh, dir)?;
    Ok(())
}

/// The lines for a set: written by the Lite model, or the fixed set when the
/// call fails or too few of its lines are usable.
async fn write_lines(pool: &PgPool, name: &str, notes: &str) -> Vec<String> {
    let answer = crate::virtues_api::completion::system_completion(
        pool,
        ModelSlot::Lite,
        "voice_greetings",
        "",
        &prompt(name, notes),
        crate::virtues_api::request::Thinking::Off,
        0.9,
    )
    .await;
    match answer {
        Ok(answer) => lines_or_fixed(&answer),
        Err(e) => {
            tracing::warn!("greetings: the Lite model did not write greetings, using the fixed set: {e:#}");
            fixed()
        }
    }
}

fn prompt(name: &str, notes: &str) -> String {
    let manner = match notes.trim() {
        "" => String::new(),
        notes => format!("\n\nThe owner describes how {name} should talk:\n{notes}"),
    };
    format!(
        "{name} is a personal assistant. When someone says its name, it answers out loud with one short \
         greeting that says it is listening and ready to help.\n\n\
         Write {COUNT} different greetings in {name}'s manner. Each is two to five words, a full spoken \
         line with its punctuation, like \"Go ahead.\" or \"What can I do?\". Say only that you are ready. \
         Do not mention time, the time of day, how long it has been, a streak, or anything the person did \
         or did not do. Do not use anyone's name.{manner}\n\n\
         Answer with the {COUNT} greetings only, one per line, with no numbers, bullets or quotes."
    )
}

fn fixed() -> Vec<String> {
    FIXED.iter().map(|line| line.to_string()).collect()
}

/// The usable lines of the model's answer, at most [`COUNT`], or the fixed set
/// when fewer than [`FEWEST_WRITTEN`] are usable.
fn lines_or_fixed(answer: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in answer.lines().filter_map(usable) {
        if lines.len() < COUNT && !lines.iter().any(|kept| kept.eq_ignore_ascii_case(&line)) {
            lines.push(line);
        }
    }
    if lines.len() < FEWEST_WRITTEN {
        tracing::warn!(usable = lines.len(), "greetings: too few usable lines, using the fixed set");
        return fixed();
    }
    lines
}

/// One line of the answer, cleaned of list marks and quotes, when it is a
/// short greeting with no digits and no word tying it to time or the past.
fn usable(raw: &str) -> Option<String> {
    let line = raw
        .trim()
        .trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '-' | '*' | '•' | '.' | ')' | ' '))
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '“' | '”' | '‘' | '’' | '`'))
        .trim();
    if line.is_empty() || line.chars().count() > MOST_CHARACTERS || line.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let words: Vec<String> = line
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_lowercase().replace('’', "'"))
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() || words.len() > MOST_WORDS || words.iter().any(|w| REFUSED_WORDS.contains(&w.as_str())) {
        return None;
    }
    Some(line.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_lines_are_cleaned_and_kept() {
        let answer = "1. \"Go ahead.\"\n- I'm here.\n\n* What can I do?\nYes?\nListening.\nHey, what's up?";
        assert_eq!(
            lines_or_fixed(answer),
            vec!["Go ahead.", "I'm here.", "What can I do?", "Yes?", "Listening.", "Hey, what's up?"]
        );
    }

    #[test]
    fn a_greeting_about_time_or_the_past_is_dropped() {
        for line in [
            "Welcome back!",
            "Good morning.",
            "Missed you yesterday.",
            "Nice streak going.",
            "It's been a while.",
            "Ready again?",
            "Day 3, let's go.",
            "Here and ready to help with whatever you need today.",
        ] {
            assert_eq!(usable(line), None, "{line}");
        }
        assert_eq!(usable("What can I do?").as_deref(), Some("What can I do?"));
    }

    #[test]
    fn too_few_usable_lines_means_the_fixed_set() {
        assert_eq!(lines_or_fixed("Good morning!\nWelcome back.\nYes?"), fixed());
        assert_eq!(lines_or_fixed(""), fixed());
        assert_eq!(fixed().len(), COUNT);
        assert!(FIXED.iter().all(|line| usable(line).as_deref() == Some(*line)), "every fixed line is usable");
    }

    #[test]
    fn at_most_ten_lines_and_no_repeats() {
        let answer = (0..15).map(|i| ["Yes?", "Go ahead.", "I'm here.", "yes?"][i % 4]).collect::<Vec<_>>().join("\n");
        assert_eq!(lines_or_fixed(&answer), fixed(), "three distinct lines are too few");
        let many: Vec<String> = ["Yes?", "Go ahead.", "I'm here.", "Listening.", "Ready.", "Tell me.", "Shoot.", "Hi there.", "Hey.", "Okay?", "Sure?", "Hm?"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(lines_or_fixed(&many.join("\n")), many[..COUNT].to_vec());
    }

    #[test]
    fn the_version_changes_with_name_notes_voice_and_model() {
        let base = version_for("example/tts", "Ara", "Virtues", "Warm and brief.");
        assert_eq!(base, version_for("example/tts", "ara", " Virtues ", "Warm and brief."), "case and spacing alone");
        assert_ne!(base, version_for("example/tts", "Rex", "Virtues", "Warm and brief."));
        assert_ne!(base, version_for("example/tts", "Ara", "Ada", "Warm and brief."));
        assert_ne!(base, version_for("example/tts", "Ara", "Virtues", "Dry and formal."));
        assert_ne!(base, version_for("example/other-tts", "Ara", "Virtues", "Warm and brief."));
        // The parts are kept apart, so moving text between them is a change.
        assert_ne!(version_for("m", "Ara", "ab", "c"), version_for("m", "Ara", "a", "bc"));
    }

    #[test]
    fn only_a_listed_voice_is_taken() {
        assert_eq!(voice_name(" Eve "), Some("Eve"));
        assert_eq!(voice_name("ara"), Some("Ara"));
        assert_eq!(voice_name(""), Some(crate::api::voice::VOICES[0]));
        for refused in ["../etc", "Ara/1", "Ara Rex", "Nope"] {
            assert_eq!(voice_name(refused), None, "{refused}");
        }
    }

    #[test]
    fn a_stored_set_is_current_only_when_whole_and_of_this_version() {
        let root = tempfile::tempdir().expect("a temp dir");
        let dir = root.path().join("ara");
        assert_eq!(current(&dir, "v1"), None, "nothing stored");

        let manifest = Manifest { version: "v1".into(), voice: "Ara".into(), lines: vec!["Yes?".into(), "Go ahead.".into()] };
        store(&dir, &manifest, &[b"one".to_vec(), b"two".to_vec()]).expect("stored");
        assert_eq!(current(&dir, "v1"), Some(manifest.clone()));
        assert_eq!(current(&dir, "v2"), None, "another version");

        let newer = Manifest { version: "v2".into(), voice: "Ara".into(), lines: vec!["I'm here.".into()] };
        store(&dir, &newer, &[b"three".to_vec()]).expect("replaced");
        assert_eq!(current(&dir, "v2"), Some(newer));
        assert!(!dir.join(clip_file(1)).exists(), "the old set's clips are gone");

        std::fs::remove_file(dir.join(clip_file(0))).expect("removed");
        assert_eq!(current(&dir, "v2"), None, "a missing clip");
    }

    #[test]
    fn the_listing_points_at_each_clip() {
        let manifest = Manifest { version: "abc".into(), voice: "Ara".into(), lines: vec!["Yes?".into()] };
        let listing = listing(&manifest);
        assert_eq!(listing["clips"][0]["url"], "/api/voice/greetings/Ara/0?v=abc");
        assert_eq!(listing["clips"][0]["text"], "Yes?");
        assert_eq!(listing["version"], "abc");
    }

    #[test]
    fn the_prompt_carries_the_name_and_notes_and_nothing_else() {
        let p = prompt("Ada", "Dry, a little wry.");
        assert!(p.contains("Ada") && p.contains("Dry, a little wry."));
        assert!(!prompt("Ada", "  ").contains("describes how"));
    }
}
