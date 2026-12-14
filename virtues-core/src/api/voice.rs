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
//!
//! `POST /api/voice/ask` is `ask_virtues`: it runs an ordinary chat turn in
//! the session's chat (`chat::start_turn`) and waits up to [`ASK_WAIT`] for
//! the reply. A turn that takes longer keeps running, and the answer is
//! "still working". While the session is open the device holds
//! `POST /api/voice/wait`, which returns the reply when the turn ends, and
//! the model says it. When nobody is waiting as the turn ends, the reply
//! becomes an `answer` notice (`api::notices`), which your phone shows.
//!
//! A voice turn counts as watched until it ends, so the unattended cap that
//! stops an abandoned chat turn (`live_turn::UNATTENDED_CAP`) does not stop
//! "find out and let me know". The turn is still bounded by the chat agent's
//! own step and spending limits.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::{extract::State, http::StatusCode, response::IntoResponse, response::Response, Json};
use chrono::{DateTime, Utc};
use futures::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use virtues_registry::models::ModelSlot;

use crate::api::chat::{ChatCancellationState, ChatRequest, UIMessage, UIPart, VoiceLine};
use crate::api::chat_permissions::GhostPermissions;
use crate::api::live_turn::{self, LiveTurn, LiveTurns};
use crate::middleware::auth::AuthUser;
use crate::server::yjs::YjsState;

/// What the device sends and receives: 16-bit little-endian mono PCM at this
/// rate, both ways.
const SAMPLE_RATE: u32 = 24_000;

/// The voices Grok Voice 3.0 speaks, as of 2026-12-09. The gateway does not
/// list voices, and an unknown name falls back to the first one without an
/// error, so a request is checked against this list.
pub const VOICES: [&str; 6] = ["Ara", "Rex", "Eve", "Leo", "Sal", "Una"];

const NOT_STARTED: &str = "Voice didn't start. Try again in a moment.";

/// How long `ask_virtues` waits for the chat turn before it answers "still
/// working". The model has said "On it" or "Let me look" before calling, so
/// this much silence reads as the assistant looking something up.
const ASK_WAIT: Duration = Duration::from_secs(20);

/// How long one `POST /api/voice/wait` is held before it answers "working"
/// and the device asks again.
const WAIT_HOLD: Duration = Duration::from_secs(25);

/// How long a turn is followed after `ask_virtues` has answered "still
/// working". A turn still running after this sends no notice.
const FOLLOW_LIMIT: Duration = Duration::from_secs(60 * 60);

/// After a turn ends with nobody waiting, how long a wait may still arrive
/// and collect the reply before it becomes a notice. Covers the moment
/// between one wait answering "working" and the next one arriving. A test
/// waits a tenth of a second, since no device is asking again.
const NOTICE_GRACE: Duration = if cfg!(test) { Duration::from_millis(100) } else { Duration::from_secs(5) };

/// How long an answer stays on the notice list, like a reminder.
const ANSWER_FRESH: chrono::Duration = chrono::Duration::hours(24);

/// The longest request taken: a spoken request is a few sentences.
const MAX_REQUEST_CHARS: usize = 2_000;

/// The longest reply handed back to the voice model, which gives the gist and
/// points to the chat for the rest.
const MAX_REPLY_CHARS: usize = 4_000;

/// What `ask_virtues` returns while the turn keeps running. The model says it
/// is still working and that it will say when it lands (measured 2026-12-09).
const STILL_WORKING: &str = "Still working on it. The answer will be in the chat.";

const NO_REPLY: &str = "Your server did not finish an answer to this. It may be in the chat.";
const ALREADY_WORKING: &str = "Your server is still working on the last request in this chat.";
const NOT_ASKED: &str = "Your server could not start on this. Try asking in the chat.";
const NO_AI: &str = "Your server has no AI connected. Connect a subscription or your own models in Settings.";

#[derive(Debug, Default, Deserialize)]
pub struct SessionRequest {
    /// One of [`VOICES`]. Absent: the one chosen in Settings, else the first.
    #[serde(default)]
    pub voice: Option<String>,
    /// The device's IANA time zone, e.g. `America/Chicago`. Absent or not
    /// one: UTC.
    #[serde(default)]
    pub timezone: Option<String>,
    /// The chat to talk in: the open chat, for a session started from its
    /// composer. Absent: a new chat, as after the wake word.
    #[serde(default)]
    pub chat_id: Option<String>,
}

/// `POST /api/voice/session`: `{ token, url, model, sample_rate, voice,
/// instructions, tools, chat_id }`, or `{ error }` with a sentence to show.
pub async fn session_handler(
    State(pool): State<PgPool>,
    _user: AuthUser,
    body: Option<Json<SessionRequest>>,
) -> impl IntoResponse {
    let request = body.map(|Json(r)| r).unwrap_or_default();
    if request.chat_id.as_deref().is_some_and(|id| !is_chat_id(id)) {
        return crate::api::stream_token::refuse(StatusCode::BAD_REQUEST, "That is not a chat.");
    }
    let profile = match crate::api::assistant_profile::get_assistant_profile(&pool).await {
        Ok(profile) => profile,
        Err(e) => {
            tracing::warn!("voice: could not read the assistant profile: {e:#}");
            return crate::api::stream_token::refuse(StatusCode::INTERNAL_SERVER_ERROR, NOT_STARTED);
        }
    };
    let voice = match pick_voice(request.voice.as_deref().or(profile.voice.as_deref())) {
        Ok(voice) => voice,
        Err(sentence) => return crate::api::stream_token::refuse(StatusCode::BAD_REQUEST, &sentence),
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
        &voice_skill(),
        now,
        request.timezone.as_deref(),
    );
    let chat_id = request
        .chat_id
        .unwrap_or_else(|| crate::ids::generate_id(crate::ids::CHAT_PREFIX, &["voice", &now.to_rfc3339(), &token.token]));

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

#[derive(Debug, Deserialize)]
pub struct AskRequest {
    /// The chat id `POST /api/voice/session` returned.
    pub chat_id: String,
    /// The voice model's `ask_virtues` argument: the whole request.
    pub request: String,
    /// The device's IANA time zone, as for the session.
    #[serde(default)]
    pub timezone: Option<String>,
    /// The page open in the app, if any: the turn reads it and may edit it,
    /// as a typed chat turn does with its bound page.
    #[serde(default)]
    pub page: Option<AskPage>,
    /// What the owner said, as the voice model transcribed it: the chat row's
    /// text. Absent, the row shows `request`.
    #[serde(default)]
    pub words: Option<String>,
    /// The spoken lines since the session's previous request, kept on the
    /// owner's row and shown collapsed.
    #[serde(default)]
    pub lines: Vec<VoiceLine>,
}

/// `POST /api/voice/transcript`, sent when a session ends.
#[derive(Debug, Deserialize)]
pub struct TranscriptRequest {
    pub chat_id: String,
    /// What was said after the session's last request, or in the whole
    /// session when it made none.
    pub lines: Vec<VoiceLine>,
    /// The reply row of the session's last request (`message_id` from
    /// `/api/voice/ask`), which the lines go under.
    #[serde(default)]
    pub after: Option<String>,
}

/// At most this many lines are kept from one request or one transcript, and
/// each line is cut to [`MAX_LINE_CHARS`].
const MAX_LINES: usize = 200;
const MAX_LINE_CHARS: usize = 2_000;

/// The lines worth keeping: a known speaker, with words, cut to size.
fn clean_lines(lines: Vec<VoiceLine>) -> Vec<VoiceLine> {
    lines
        .into_iter()
        .filter(|line| line.who == "you" || line.who == "assistant")
        .filter_map(|line| {
            let text: String = line.text.trim().chars().take(MAX_LINE_CHARS).collect();
            (!text.is_empty()).then_some(VoiceLine { who: line.who, text })
        })
        .take(MAX_LINES)
        .collect()
}

#[derive(Debug, Deserialize)]
pub struct AskPage {
    pub page_id: String,
    #[serde(default)]
    pub page_title: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct WaitRequest {
    pub chat_id: String,
}

/// What `ask_virtues` hands the voice model: `status` is `done`, `working` or
/// `failed`, and `reply` is what to say.
fn answer(status: &str, reply: &str) -> Response {
    (StatusCode::OK, Json(json!({ "status": status, "reply": reply }))).into_response()
}

/// An answer that names the reply row, so the device can put the end of the
/// session's transcript under it.
fn answer_about(status: &str, reply: &str, message_id: &str) -> Response {
    (StatusCode::OK, Json(json!({ "status": status, "reply": reply, "message_id": message_id }))).into_response()
}

/// A finished turn's answer as the voice model gets it.
#[derive(Debug, PartialEq)]
struct Spoken {
    /// The words to say. Empty when the spoken version could not be written;
    /// the voice model then says what matters in `notes`.
    reply: String,
    /// The written answer, for follow-up questions. `None` when `reply` is
    /// the whole of it.
    notes: Option<String>,
}

impl Spoken {
    /// The line for a notice or a late answer: the spoken version, or the
    /// written answer when there is none.
    fn line(&self) -> &str {
        if self.reply.is_empty() { self.notes.as_deref().unwrap_or_default() } else { &self.reply }
    }
}

fn answer_spoken(spoken: &Spoken, message_id: &str) -> Response {
    let mut body = json!({ "status": "done", "reply": spoken.reply, "message_id": message_id });
    if let Some(notes) = &spoken.notes {
        body["notes"] = json!(notes);
    }
    (StatusCode::OK, Json(body)).into_response()
}

/// A written answer this short, on one line, is said as it is.
const SAY_AS_IS_CHARS: usize = 200;
/// The spoken version is cut here if the model wrote more than asked.
const MAX_SAY_CHARS: usize = 400;
/// How long the spoken version may take before the answer goes back without it.
const SAY_TIMEOUT: Duration = Duration::from_secs(8);

/// What the model writing the spoken version is told, above the `voice`
/// skill's text.
const SAY_TASK: &str = "You write what a voice assistant says out loud. You are given what the person asked and the written answer their assistant produced, which was written to be read. Write the spoken version: one or two short sentences, about 30 words, that give the one thing that answers the question, and the next useful step if there is one. Say \"you\" to the person. If the answer made a change, say it is done. If it has more that is worth their time, end by saying the rest is in the chat. Use the language of the question. Add nothing the written answer does not say. Output only the words to say, with no quotes, lists, links or markdown.\n\nHow this assistant talks:\n";

/// The spoken version of a written answer to `asked`.
///
/// A second, small model call writes it, because the voice model reads out
/// what a tool hands it. A short plain answer is said as it is, with no call.
async fn spoken(pool: &PgPool, asked: &str, written: &str) -> Spoken {
    let notes = clip_reply(written);
    if notes.chars().count() <= SAY_AS_IS_CHARS && !notes.contains('\n') {
        return Spoken { reply: notes, notes: None };
    }
    let (_, style) = persona_and_style(&voice_skill());
    let system = format!("{SAY_TASK}{style}");
    let user = format!("They asked:\n{asked}\n\nThe written answer:\n{notes}");
    let call = crate::virtues_api::completion::system_completion(
        pool,
        ModelSlot::Lite,
        "voice_say",
        &system,
        &user,
        crate::virtues_api::request::Thinking::Off,
        0.3,
    );
    let reply = match tokio::time::timeout(SAY_TIMEOUT, call).await {
        Ok(Ok(text)) => say_line(&text),
        Ok(Err(e)) => {
            tracing::warn!("voice: could not write the spoken version: {e:#}");
            String::new()
        }
        Err(_) => {
            tracing::warn!("voice: the spoken version took longer than {}s", SAY_TIMEOUT.as_secs());
            String::new()
        }
    };
    Spoken { reply, notes: Some(notes) }
}

/// The model's spoken version, as one line without wrapping quotes, cut at
/// [`MAX_SAY_CHARS`].
fn say_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = line.trim_matches(|c| c == '"' || c == '\u{201c}' || c == '\u{201d}').trim();
    line.chars().take(MAX_SAY_CHARS).collect()
}

/// `POST /api/voice/ask`: run the request as a chat turn and answer within
/// [`ASK_WAIT`].
pub async fn ask_handler(
    State(pool): State<PgPool>,
    State(yjs): State<YjsState>,
    State(cancel): State<ChatCancellationState>,
    State(live_turns): State<LiveTurns>,
    State(ghost): State<GhostPermissions>,
    _user: AuthUser,
    Json(mut ask): Json<AskRequest>,
) -> Response {
    let request = ask.request.trim();
    if request.is_empty() {
        return answer("failed", "The request was empty. Say what you need again.");
    }
    if request.chars().count() > MAX_REQUEST_CHARS {
        return answer("failed", "That request is too long to pass on. Say it more briefly.");
    }
    if !is_chat_id(&ask.chat_id) {
        return crate::api::stream_token::refuse(StatusCode::BAD_REQUEST, "That is not a voice session's chat.");
    }

    let user_message_id = format!("{}_{}", crate::ids::MESSAGE_PREFIX, uuid::Uuid::new_v4().simple());
    // The reply is read by this id, so a later turn in the chat is never
    // taken for this request's answer.
    let assistant_message_id = format!("{}_{}", crate::ids::MESSAGE_PREFIX, uuid::Uuid::new_v4().simple());
    let lines = clean_lines(std::mem::take(&mut ask.lines));
    let mut chat_request =
        turn_request(&ask.chat_id, &user_message_id, request, ask.words.as_deref(), lines, ask.timezone);
    chat_request.message_id = Some(assistant_message_id.clone());
    chat_request.reply_id = Some(assistant_message_id.clone());
    chat_request.active_page = ask.page.map(|page| crate::api::chat::ActivePageContext {
        page_id: Some(page.page_id),
        page_title: page.page_title,
        content: None,
    });
    // A realtime model can call the tool twice at once. `start_turn`'s own
    // one-turn check runs long before the turn is registered, so two asks
    // could both pass it; the second is refused here instead.
    let Some(_starting) = Starting::claim(&ask.chat_id) else {
        return answer("failed", ALREADY_WORKING);
    };
    if live_turns.get(&ask.chat_id).is_some_and(|turn| !turn.is_done()) {
        return answer("failed", ALREADY_WORKING);
    }
    let turn = match crate::api::chat::start_turn(pool.clone(), yjs, cancel, live_turns.clone(), ghost, chat_request).await {
        Ok(turn) => turn,
        // The two 409s `start_turn` gives: a turn already running in the
        // chat (`turn_in_progress`), or no AI to answer with.
        Err(refusal) if refusal.status() == StatusCode::CONFLICT => {
            let body = axum::body::to_bytes(refusal.into_body(), 16 * 1024).await.unwrap_or_default();
            let running = String::from_utf8_lossy(&body).contains("turn_in_progress");
            tracing::info!(chat_id = %ask.chat_id, running, "voice: the chat turn was refused");
            return answer("failed", if running { ALREADY_WORKING } else { NO_AI });
        }
        Err(refusal) => {
            tracing::warn!(chat_id = %ask.chat_id, status = %refusal.status(), "voice: the chat turn did not start");
            return answer("failed", NOT_ASKED);
        }
    };

    attend(turn.clone());
    let following = follow(&ask.chat_id, &user_message_id, &assistant_message_id, request, turn.clone());
    // Spawned before the wait: if this request is dropped mid-wait (a reload,
    // the app closing), the reply still becomes a notice.
    tokio::spawn(notice_if_unclaimed(pool.clone(), ask.chat_id.clone(), following.clone()));
    turn.ended(ASK_WAIT).await;
    if turn.is_done() {
        following.delivered.store(true, Ordering::SeqCst);
        return reply_or_failed(&pool, &ask.chat_id, &following).await;
    }
    answer_about("working", STILL_WORKING, &assistant_message_id)
}

/// `POST /api/voice/wait`: while the session is open, the device holds this
/// after `ask_virtues` answered "working". It returns `done` with the reply
/// when the turn ends, or `working` after [`WAIT_HOLD`].
pub async fn wait_handler(
    State(pool): State<PgPool>,
    _user: AuthUser,
    Json(wait): Json<WaitRequest>,
) -> Response {
    let Some(following) = following(&wait.chat_id) else {
        return answer("failed", NO_REPLY);
    };
    if !following.turn.is_done() {
        following.waiters.fetch_add(1, Ordering::SeqCst);
        let _waiting = Waiting(following.clone());
        following.turn.ended(WAIT_HOLD).await;
        if !following.turn.is_done() {
            return answer("working", STILL_WORKING);
        }
    }
    following.delivered.store(true, Ordering::SeqCst);
    reply_or_failed(&pool, &wait.chat_id, &following).await
}

/// The chat turn for one voice request: the request as the owner's message,
/// in the ordinary chat mode, so the reply is what a typed message would get.
///
/// The row's text is the owner's own words when the device sent them, with
/// the voice model's request beside them in a voice part; without them it is
/// the request.
fn turn_request(
    chat_id: &str,
    user_message_id: &str,
    request: &str,
    words: Option<&str>,
    lines: Vec<VoiceLine>,
    timezone: Option<String>,
) -> ChatRequest {
    let words = words.map(str::trim).filter(|w| !w.is_empty());
    let text: String = words.unwrap_or(request).chars().take(MAX_REQUEST_CHARS).collect();
    let mut parts = vec![UIPart::Text { text }];
    if words.is_some() || !lines.is_empty() {
        parts.push(UIPart::Voice { request: words.map(|_| request.to_string()), lines });
    }
    ChatRequest {
        messages: vec![UIMessage {
            id: Some(user_message_id.to_string()),
            role: "user".to_string(),
            parts: Some(parts),
            content: None,
        }],
        chat_id: chat_id.to_string(),
        model: None,
        agent_id: "auto".to_string(),
        message_id: None,
        reply_id: None,
        project_id: None,
        active_page: None,
        trigger: None,
        timezone,
        agent_mode: "chat".to_string(),
        chat_mode: "open".to_string(),
        temporary: false,
        spoken: true,
    }
}

fn is_chat_id(id: &str) -> bool {
    id.strip_prefix(crate::ids::CHAT_PREFIX)
        .and_then(|rest| rest.strip_prefix('_'))
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Watch `turn` until it ends, so it counts as attended
/// (`LiveTurn::unattended_past`) for as long as it runs.
fn attend(turn: Arc<LiveTurn>) {
    tokio::spawn(async move {
        let mut events = Box::pin(live_turn::watch(turn));
        while events.next().await.is_some() {}
    });
}

/// One voice request whose reply someone may still collect.
struct Following {
    /// The request's row: the notice's key.
    user_message_id: String,
    /// The reply's row, named before the turn started.
    assistant_message_id: String,
    /// What was asked, for the spoken version of the reply.
    asked: String,
    /// The turn answering it, whichever turn runs in the chat later.
    turn: Arc<LiveTurn>,
    /// `POST /api/voice/wait` calls holding now.
    waiters: AtomicUsize,
    /// The reply went back to the voice model. Set before the notice check,
    /// so a reply that was said is not also a notice.
    delivered: AtomicBool,
    started: Instant,
}

/// The latest voice request in each chat. One per chat: a chat runs one
/// turn at a time.
static FOLLOWING: LazyLock<Mutex<HashMap<String, Arc<Following>>>> = LazyLock::new(Default::default);

fn follow(
    chat_id: &str,
    user_message_id: &str,
    assistant_message_id: &str,
    asked: &str,
    turn: Arc<LiveTurn>,
) -> Arc<Following> {
    let following = Arc::new(Following {
        user_message_id: user_message_id.to_string(),
        assistant_message_id: assistant_message_id.to_string(),
        asked: asked.to_string(),
        turn,
        waiters: AtomicUsize::new(0),
        delivered: AtomicBool::new(false),
        started: Instant::now(),
    });
    let mut map = FOLLOWING.lock().unwrap_or_else(|e| e.into_inner());
    map.retain(|_, f| f.started.elapsed() < FOLLOW_LIMIT * 2);
    map.insert(chat_id.to_string(), following.clone());
    following
}

fn following(chat_id: &str) -> Option<Arc<Following>> {
    FOLLOWING.lock().unwrap_or_else(|e| e.into_inner()).get(chat_id).cloned()
}

/// Chats with an ask between its checks and its turn's start.
static STARTING: LazyLock<Mutex<std::collections::HashSet<String>>> = LazyLock::new(Default::default);

/// Holds a chat in [`STARTING`] until dropped.
struct Starting(String);

impl Starting {
    /// `None` when another ask in the chat is starting its turn.
    fn claim(chat_id: &str) -> Option<Self> {
        let mut starting = STARTING.lock().unwrap_or_else(|e| e.into_inner());
        starting.insert(chat_id.to_string()).then(|| Starting(chat_id.to_string()))
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        STARTING.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
    }
}

/// Counts one held wait for as long as it lives.
struct Waiting(Arc<Following>);

impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.waiters.fetch_sub(1, Ordering::SeqCst);
    }
}

/// After `ask_virtues` answered "still working": when the turn ends, and no
/// wait has collected the reply within [`NOTICE_GRACE`], put the reply on the
/// notice list.
async fn notice_if_unclaimed(pool: PgPool, chat_id: String, following: Arc<Following>) {
    following.turn.ended(FOLLOW_LIMIT).await;
    if !following.turn.is_done() {
        tracing::info!(chat_id = %chat_id, "voice: the turn outran the follow limit; no notice");
        return;
    }
    tokio::time::sleep(NOTICE_GRACE).await;
    while following.waiters.load(Ordering::SeqCst) > 0 && !following.delivered.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    if following.delivered.swap(true, Ordering::SeqCst) {
        return;
    }
    match reply_to(&pool, &chat_id, &following.assistant_message_id).await {
        Ok(Some(reply)) => {
            let spoken = spoken(&pool, &following.asked, &reply).await;
            remember_answer(&following.user_message_id, &chat_id, spoken.line(), Utc::now())
        }
        Ok(None) => tracing::info!(chat_id = %chat_id, "voice: the turn ended without a reply; no notice"),
        Err(e) => tracing::warn!(chat_id = %chat_id, "voice: could not read the reply for a notice: {e:#}"),
    }
}

async fn reply_or_failed(pool: &PgPool, chat_id: &str, following: &Following) -> Response {
    match reply_to(pool, chat_id, &following.assistant_message_id).await {
        Ok(Some(reply)) => answer_spoken(&spoken(pool, &following.asked, &reply).await, &following.assistant_message_id),
        Ok(None) => answer("failed", NO_REPLY),
        Err(e) => {
            tracing::warn!(chat_id = %chat_id, "voice: could not read the reply: {e:#}");
            answer("failed", NO_REPLY)
        }
    }
}

/// `GET /api/voice/voices`: `{ voices: [...] }`, the names a session and the
/// voice setting accept, the first being the default.
pub async fn voices_handler(_user: AuthUser) -> Response {
    Json(json!({ "voices": VOICES })).into_response()
}

/// `POST /api/voice/steps` with `{ chat_id }`: the tool calls of the turn
/// running in that chat, so live mode can light one ring per real step.
/// Answers `{ steps: [{ id, tool, input, state }], done }`, where `state` is
/// `running`, `done` or `failed`; the page words each step with the chat's
/// own tool labels. No turn running: `{ steps: [], done: true }`.
pub async fn steps_handler(
    State(live_turns): State<crate::api::live_turn::LiveTurns>,
    _user: AuthUser,
    Json(request): Json<WaitRequest>,
) -> Response {
    if !is_chat_id(&request.chat_id) {
        return crate::api::stream_token::refuse(StatusCode::BAD_REQUEST, "That is not a chat.");
    }
    let Some(turn) = live_turns.get(&request.chat_id) else {
        return Json(json!({ "steps": [], "done": true })).into_response();
    };
    Json(json!({ "steps": steps_in(&turn.lines()), "done": turn.is_done() })).into_response()
}

/// The tool calls in a turn's stream lines, in the order they started.
fn steps_in(lines: &[String]) -> Vec<Value> {
    let mut steps: Vec<Value> = Vec::new();
    for line in lines {
        // absent-ok: `[DONE]` and other non-JSON lines carry no step.
        let Ok(event) = serde_json::from_str::<Value>(line) else { continue };
        let id = event.get("toolCallId").and_then(Value::as_str).unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        let kind = event.get("type").and_then(Value::as_str).unwrap_or_default();
        let found = steps.iter().position(|s| s["id"] == id);
        match (kind, found) {
            ("tool-input-start" | "tool-input-available", None) => steps.push(json!({
                "id": id,
                "tool": event.get("toolName").cloned().unwrap_or(Value::Null),
                "input": event.get("input").cloned().unwrap_or(Value::Null),
                "state": "running",
            })),
            ("tool-input-available", Some(i)) => {
                steps[i]["input"] = event.get("input").cloned().unwrap_or(Value::Null);
            }
            ("tool-output-available", Some(i)) => steps[i]["state"] = json!("done"),
            ("tool-output-error", Some(i)) => steps[i]["state"] = json!("failed"),
            _ => {}
        }
    }
    steps
}

/// `POST /api/voice/transcript`: when a session ends, the device sends what
/// was said after its last request. The lines go under that request's reply
/// row; a session that made no request gets a row of its own, and its chat
/// is created if it has none. Answers 204.
pub async fn transcript_handler(
    State(pool): State<PgPool>,
    State(live_turns): State<LiveTurns>,
    _user: AuthUser,
    Json(body): Json<TranscriptRequest>,
) -> Response {
    if !is_chat_id(&body.chat_id) {
        return crate::api::stream_token::refuse(StatusCode::BAD_REQUEST, "That is not a voice session's chat.");
    }
    let lines = clean_lines(body.lines);
    if lines.is_empty() {
        return StatusCode::NO_CONTENT.into_response();
    }
    let chat_id = body.chat_id;
    match body.after {
        // The reply may still be written by its turn, which would overwrite
        // the row's parts, so the lines wait for the turn to end.
        Some(after) => {
            let running = live_turns.get(&chat_id).filter(|turn| !turn.is_done());
            tokio::spawn(async move {
                if let Some(turn) = running {
                    turn.ended(FOLLOW_LIMIT).await;
                }
                if let Err(e) = keep_transcript(&pool, &chat_id, Some(&after), lines).await {
                    tracing::warn!(chat_id = %chat_id, "voice: could not keep the transcript: {e:#}");
                }
            });
        }
        None => {
            if let Err(e) = keep_transcript(&pool, &chat_id, None, lines).await {
                tracing::warn!(chat_id = %chat_id, "voice: could not keep the transcript: {e:#}");
                return crate::api::stream_token::refuse(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Your server couldn't keep what was said.",
                );
            }
        }
    }
    StatusCode::NO_CONTENT.into_response()
}

/// Put `lines` under the reply row `after`, or in a row of their own when
/// there is none to go under: no request in the session, a turn that wrote no
/// reply, or a row stored before parts were kept.
async fn keep_transcript(
    pool: &PgPool,
    chat_id: &str,
    after: Option<&str>,
    lines: Vec<VoiceLine>,
) -> crate::error::Result<()> {
    let part = UIPart::Voice { request: None, lines };
    if let Some(after) = after {
        let appended = sqlx::query(
            "UPDATE app_chat_messages SET parts = parts || $3::jsonb
             WHERE chat_id = $1 AND id = $2 AND role = 'assistant'
               AND jsonb_typeof(parts) = 'array' AND jsonb_array_length(parts) > 0",
        )
        .bind(chat_id)
        .bind(after)
        .bind(crate::api::chat::parts_to_jsonb(std::slice::from_ref(&part)))
        .execute(pool)
        .await?;
        if appended.rows_affected() > 0 {
            return Ok(());
        }
    }
    let UIPart::Voice { lines, .. } = &part else { unreachable!("built above") };
    sqlx::query("INSERT INTO app_chats (id, title, message_count) VALUES ($1, $2, 0) ON CONFLICT (id) DO NOTHING")
        .bind(chat_id)
        .bind(transcript_title(lines))
        .execute(pool)
        .await?;
    let message = crate::api::chats::ChatMessage {
        id: None,
        role: "assistant".to_string(),
        // Empty, so the chat model never reads the row: only the thread shows it.
        content: String::new(),
        timestamp: crate::types::Timestamp::now(),
        model: None,
        provider: None,
        agent_id: None,
        parts: Some(vec![part]),
        tool_calls: None,
        reasoning: None,
        intent: None,
        subject: None,
        reasoning_details: None,
    };
    crate::api::chats::append_message(pool, chat_id.to_string(), message).await?;
    Ok(())
}

/// A chat made by a session with no request takes its title from the first
/// thing you said, as a typed chat does from its first message.
fn transcript_title(lines: &[VoiceLine]) -> String {
    let first = lines.iter().find(|line| line.who == "you").map(|line| line.text.as_str());
    let Some(first) = first else { return "Voice conversation".to_string() };
    if first.chars().count() > 50 {
        format!("{}...", first.chars().take(47).collect::<String>())
    } else {
        first.to_string()
    }
}

/// The final answer in the assistant row `assistant_message_id`, the id the
/// voice request gave its turn. `None` when the turn wrote no row, such as a
/// turn that was stopped or failed before it said anything.
async fn reply_to(pool: &PgPool, chat_id: &str, assistant_message_id: &str) -> crate::error::Result<Option<String>> {
    let row: Option<(String, String, Option<Value>)> = sqlx::query_as(
        "SELECT id, content, parts FROM app_chat_messages
         WHERE chat_id = $1 AND id = $2 AND role = 'assistant'",
    )
    .bind(chat_id)
    .bind(assistant_message_id)
    .fetch_optional(pool)
    .await?;
    let Some((id, content, parts)) = row else { return Ok(None) };
    let parts = parts.and_then(|raw| crate::api::chat::parts_from_jsonb(raw, &id));
    // absent-ok: a row without parts, or no text after its last tool call, reads as its whole content.
    let reply = parts.as_deref().and_then(final_answer).unwrap_or(content);
    Ok(Some(reply).filter(|r| !r.trim().is_empty()))
}

/// The text after the turn's last tool call: its answer, without the lines it
/// wrote while it worked ("Let me pull the rest"). `None` when no text
/// follows the last tool call, and the caller falls back to the whole turn.
fn final_answer(parts: &[UIPart]) -> Option<String> {
    let mut answer: Vec<&str> = Vec::new();
    for part in parts {
        match part {
            UIPart::Text { text } => answer.push(text),
            UIPart::ToolInvocation { .. } => answer.clear(),
            _ => {}
        }
    }
    let answer = answer.join("\n").trim().to_string();
    (!answer.is_empty()).then_some(answer)
}

/// A reply as the voice model gets it: each markdown link reduced to its
/// text, because the model would otherwise read out addresses and the chat's
/// internal tool links, then cut at [`MAX_REPLY_CHARS`].
fn clip_reply(reply: &str) -> String {
    let unlinked = unlink(reply);
    let reply = unlinked.trim();
    if reply.chars().count() <= MAX_REPLY_CHARS {
        return reply.to_string();
    }
    let cut: String = reply.chars().take(MAX_REPLY_CHARS).collect();
    format!("{} ... The rest is in the chat.", cut.trim_end())
}

/// `[text](target)` becomes `text`. Anything else is left as written.
fn unlink(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let link = after.find("](").and_then(|close| {
            let target = &after[close + 2..];
            target.find(')').filter(|end| !target[..*end].contains(char::is_whitespace)).map(|end| (close, close + 2 + end + 1))
        });
        match link {
            Some((close, consumed)) if !after[..close].contains(['[', ']', '\n']) => {
                out.push_str(&rest[..open]);
                out.push_str(&after[..close]);
                rest = &after[consumed..];
            }
            _ => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A reply to something asked out loud that finished after the session
/// ended, kept for the notice list. In memory: a restart also ends the turn
/// that would have made one.
#[derive(Debug, Clone, PartialEq)]
pub struct Answered {
    /// The owner's message it answers, which keys the notice.
    pub user_message_id: String,
    pub chat_id: String,
    pub reply: String,
    pub at: DateTime<Utc>,
}

static ANSWERED: LazyLock<Mutex<Vec<Answered>>> = LazyLock::new(Default::default);

fn remember_answer(user_message_id: &str, chat_id: &str, reply: &str, at: DateTime<Utc>) {
    let mut list = ANSWERED.lock().unwrap_or_else(|e| e.into_inner());
    list.retain(|a| at - a.at < ANSWER_FRESH && a.user_message_id != user_message_id);
    list.push(Answered {
        user_message_id: user_message_id.to_string(),
        chat_id: chat_id.to_string(),
        reply: reply.to_string(),
        at,
    });
}

/// The answers still worth a notice at `now`, newest first.
pub fn answers_at(now: DateTime<Utc>) -> Vec<Answered> {
    let list = ANSWERED.lock().unwrap_or_else(|e| e.into_inner());
    let mut fresh: Vec<Answered> = list.iter().filter(|a| now - a.at < ANSWER_FRESH && a.at <= now).cloned().collect();
    fresh.sort_by(|a, b| b.at.cmp(&a.at));
    fresh
}

/// The voice for the session, or the sentence saying why the name is not one.
pub(crate) fn pick_voice(requested: Option<&str>) -> Result<&'static str, String> {
    let Some(requested) = requested.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(VOICES[0]);
    };
    VOICES
        .iter()
        .find(|v| v.eq_ignore_ascii_case(requested))
        .copied()
        .ok_or_else(|| format!("There is no voice called {requested}. Pick one of {}.", VOICES.join(", ")))
}

/// The shipped skill that says who the assistant is when it speaks and how
/// it talks (`skills/voice/SKILL.md`). The owner changes it like any shipped
/// skill, and the change is kept in its override.
const VOICE_SKILL: &str = "voice";

/// The skill as it ships, for a server whose catalog does not hold it.
const SHIPPED_VOICE_SKILL: &str = include_str!("../../../skills/voice/SKILL.md");

/// The voice skill's text on this server: what ships, with the owner's
/// changes.
fn voice_skill() -> String {
    crate::skill_templates::usable_skill_named(VOICE_SKILL)
        .map(|skill| skill.body.trim().to_string())
        .filter(|body| !body.is_empty())
        .or_else(|| crate::skill_templates::prompt_of(SHIPPED_VOICE_SKILL).map(str::to_string))
        .unwrap_or_default()
}

/// The skill's text as the two parts the instructions place apart: who the
/// assistant is, and how it talks, which begins at the `## Voice` heading.
/// A text the owner rewrote without that heading is all the first part. The
/// skill's own headings are dropped; the instructions carry theirs.
fn persona_and_style(skill: &str) -> (String, String) {
    let is_heading = |line: &str| line.trim_start().starts_with("## ");
    let style_at = skill.lines().position(|line| {
        is_heading(line) && line.trim_start()[3..].trim().to_ascii_lowercase().starts_with("voice")
    });
    let body = |lines: &mut dyn Iterator<Item = &str>| {
        lines.filter(|line| !is_heading(line)).collect::<Vec<_>>().join("\n").trim().to_string()
    };
    match style_at {
        Some(at) => (body(&mut skill.lines().take(at)), body(&mut skill.lines().skip(at))),
        None => (body(&mut skill.lines()), String::new()),
    }
}

/// The voice model's instructions for one session.
///
/// In the order the voice model's vendor asks for: who it is, what it is
/// for, how a conversation goes, what it may not do, and how it talks. Who it
/// is and how it talks come from the `voice` skill; the owner's style notes
/// follow the first. The rest is here, because the session depends on it.
/// The instructions carry no records, people, places or summaries: the voice
/// model learns about the owner's life only from what `ask_virtues` returns.
fn instructions(
    assistant_name: &str,
    user_name: &str,
    style_notes: Option<&str>,
    skill: &str,
    now: DateTime<Utc>,
    timezone: Option<&str>,
) -> String {
    let (local, zone) = match timezone.and_then(|t| t.parse::<chrono_tz::Tz>().ok()) {
        Some(tz) => (now.with_timezone(&tz).format("%A, %B %-d, %Y, %-I:%M %p").to_string(), tz.name().to_string()),
        None => (now.format("%A, %B %-d, %Y, %-I:%M %p").to_string(), "UTC".to_string()),
    };
    let identity = crate::agent::prompt::identity_line(assistant_name, user_name);
    let notes = crate::agent::prompt::style_notes_block(style_notes, user_name);
    let (persona, style) = persona_and_style(skill);
    let style = if style.is_empty() { String::new() } else { format!("\n\n## Voice & Communication Style\n\n{style}") };
    format!(
        r#"## Role & Persona

{identity} {user_name} is talking to you out loud, and you answer in speech.

{persona}{notes}

It is {local} ({zone}).

## Objective

Help {user_name} by talking with them. ask_virtues is how you look something up or get something done: it reads their records, searches the web, and makes changes such as tasks and reminders. Small talk and your own clarifying questions you answer yourself.

## Conversation Flow

- For anything about {user_name}'s life, records, tasks, calendar, messages, health or places, for anything on the web, and for any change: say one short line, then call ask_virtues. "On it" and "Let me look" are examples of that line. Vary it.
- Send the whole request in one call, with what you have learned in this conversation. Do not split one request into several calls.
- Write the request in the first person, as {user_name} would type it: "Remind me to call the dentist at 9 AM tomorrow", never "Remind {user_name} to call the dentist". A name in a request is read as someone else.
- A line starting "Looking at:" at the end of these instructions says what {user_name} has open in the app. When a request is about it ("this task", "this page", "what am I looking at"), name it in the request, such as "Move my task Order the cake to Friday".
- ask_virtues returns `reply`, the words to say, and sometimes `notes`, your fuller notes on the same answer, written for the page. Say `reply`, as it is or shorter. Use `notes` only when {user_name} asks a follow-up, and then say only the part they asked about. With no `reply`, say the one thing in `notes` that answers the question.
- When it says the work is still going, say you'll let them know, and stop.
- Before a message is sent or something is deleted, `reply` asks {user_name} to confirm. Ask it as it is. Pass their answer on with ask_virtues, with what it is about: "Yes, send that message to Nick" or "No, don't send it".
- When a request is unclear, ask one short question.
- When {user_name} says goodbye, thanks you to finish, or says they're done, say a short goodbye and call end_session.

## Guardrails

- About {user_name}'s life, say only what ask_virtues returned. You know nothing about their life except what it tells you.
- When it found nothing, or did not answer, say so. Never fill the gap with a guess.
- Never read `notes` out, and never mention ask_virtues, notes or another assistant. What you looked up is what you know.{style}"#
    )
}

/// The tools the voice model may call, in the gateway's normalized shape.
fn tools() -> Value {
    json!([
        {
            "type": "function",
            "name": "ask_virtues",
            "description": "Look something up in the owner's records or on the web, or make a change such as a task or a reminder. Returns `reply`, the words to say, and sometimes `notes`, the fuller written answer.",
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
        let skill = shipped_skill();
        let text = instructions("Ari", "Nick", Some("Keep it brief."), &skill, at_noon(), Some("America/Chicago"));
        assert!(text.contains("You are Ari"));
        assert!(text.contains("Nick is talking to you out loud"));
        assert!(text.contains("<style_notes>\nKeep it brief.\n</style_notes>"));
        assert!(text.contains("Wednesday, December 9, 2026, 12:00 PM (America/Chicago)"));
        assert!(text.contains("say only what ask_virtues returned"));
        assert!(text.contains("never \"Remind Nick to call the dentist\""), "requests are written in the first person");
    }

    fn shipped_skill() -> String {
        crate::skill_templates::prompt_of(SHIPPED_VOICE_SKILL).expect("the shipped voice skill has a prompt").to_string()
    }

    /// Who the assistant is comes first and how it talks comes last, the
    /// order the voice model's vendor asks for, each under the instructions'
    /// own heading.
    #[test]
    fn the_skill_gives_the_persona_first_and_the_style_last() {
        let skill = shipped_skill();
        let (persona, style) = persona_and_style(&skill);
        assert!(persona.starts_with("You are the same assistant they type to"));
        assert!(style.starts_with("- One or two short sentences per turn, unless they ask for more."));
        assert!(!persona.contains("##") && !style.contains("##"), "the skill's headings are dropped");

        let text = instructions("Ari", "Nick", None, &skill, at_noon(), None);
        let at = |needle: &str| text.find(needle).unwrap_or_else(|| panic!("{needle:?} is missing"));
        assert!(at("## Role & Persona") < at(&persona));
        assert!(at(&persona) < at("## Objective"));
        assert!(at("## Objective") < at("## Conversation Flow"));
        assert!(at("## Conversation Flow") < at("## Guardrails"));
        assert!(at("## Guardrails") < at("## Voice & Communication Style"));
        assert!(text.ends_with(&style), "how it talks is the last thing read");
        assert_eq!(text.matches("## Voice & Communication Style").count(), 1);
    }

    /// An owner may rewrite the skill freely: with no `## Voice` heading it
    /// is all persona, and the instructions carry no empty style section.
    #[test]
    fn a_skill_without_the_voice_heading_is_all_persona() {
        let (persona, style) = persona_and_style("Talk like a ship's captain.\nKeep it to one sentence.");
        assert_eq!(persona, "Talk like a ship's captain.\nKeep it to one sentence.");
        assert_eq!(style, "");
        let text = instructions("Ari", "Nick", None, "Talk like a ship's captain.", at_noon(), None);
        assert!(text.contains("Talk like a ship's captain."));
        assert!(!text.contains("## Voice & Communication Style"));
    }

    /// A short plain answer is said as it is, with no second model call. This
    /// pool reaches no model, so a call would leave `reply` empty.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_short_answer_is_said_as_it_is(pool: PgPool) {
        let spoken = spoken(&pool, "Move my task Order the cake to Friday", "Moved [Order the cake](/task/t1) to Friday.").await;
        assert_eq!(spoken, Spoken { reply: "Moved Order the cake to Friday.".into(), notes: None });
        assert_eq!(spoken.line(), "Moved Order the cake to Friday.");
    }

    /// With no spoken version, the voice model gets the written answer as
    /// notes and an empty reply, and a notice shows the written answer.
    #[test]
    fn an_answer_without_a_spoken_version_falls_back_to_the_notes() {
        let spoken = Spoken { reply: String::new(), notes: Some("- Tuesday: 7h 10m\n- Wednesday: 6h 2m".into()) };
        assert_eq!(spoken.line(), "- Tuesday: 7h 10m\n- Wednesday: 6h 2m");
    }

    #[test]
    fn the_spoken_line_is_one_line_without_quotes() {
        assert_eq!(say_line("  \"You slept best on Tuesday.\n The rest is in the chat.\" "), "You slept best on Tuesday. The rest is in the chat.");
        assert_eq!(say_line(&"word ".repeat(200)).chars().count(), MAX_SAY_CHARS);
    }

    #[test]
    fn an_unknown_time_zone_reads_as_utc() {
        let text = instructions("Virtues", "Nick", None, &shipped_skill(), at_noon(), Some("Mars/Olympus"));
        assert!(text.contains("6:00 PM (UTC)"));
        assert!(!text.contains("<style_notes>"), "no notes, no empty tag");
    }

    #[test]
    fn only_a_chat_id_is_taken() {
        assert!(is_chat_id("chat_0a1b2c3d4e5f6789"));
        for bad in ["", "chat_", "chat", "task_0a1b", "chat_0a1b; drop", "chat_../x"] {
            assert!(!is_chat_id(bad), "{bad:?}");
        }
    }

    fn line(who: &str, text: &str) -> VoiceLine {
        VoiceLine { who: who.to_string(), text: text.to_string() }
    }

    #[test]
    fn the_owners_row_shows_their_words_and_keeps_the_request() {
        let lines = vec![line("assistant", "Hi Nick."), line("you", "move the cake thing to friday")];
        let request = turn_request(
            "chat_w1",
            "msg_u1",
            "Move my task Order the cake to Friday",
            Some(" move the cake thing to friday "),
            lines.clone(),
            None,
        );
        let parts = serde_json::to_value(request.messages[0].parts.clone().unwrap()).unwrap();
        assert_eq!(
            parts,
            json!([
                { "type": "text", "text": "move the cake thing to friday" },
                {
                    "type": "voice",
                    "request": "Move my task Order the cake to Friday",
                    "lines": [
                        { "who": "assistant", "text": "Hi Nick." },
                        { "who": "you", "text": "move the cake thing to friday" }
                    ]
                }
            ])
        );
        let _ = lines;

        // Without the words, the row shows the request, as before.
        let request = turn_request("chat_w1", "msg_u2", "What's on tomorrow?", None, vec![], None);
        let parts = serde_json::to_value(request.messages[0].parts.clone().unwrap()).unwrap();
        assert_eq!(parts, json!([{ "type": "text", "text": "What's on tomorrow?" }]));
    }

    #[test]
    fn lines_without_a_speaker_or_words_are_dropped() {
        let kept = clean_lines(vec![line("you", "  "), line("someone", "hello"), line("assistant", " Sure. ")]);
        assert_eq!(kept, vec![line("assistant", "Sure.")]);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_transcript_goes_under_its_reply_or_in_a_row_of_its_own(pool: PgPool) {
        use crate::api::chats::{append_message, ChatMessage};
        chat_with(&pool, "chat_t1", &[("msg_tq", "user", "What's on tomorrow?")]).await;
        let reply = ChatMessage {
            id: Some("msg_ta".into()),
            role: "assistant".into(),
            content: "Nothing before noon.".into(),
            timestamp: crate::types::Timestamp::now(),
            model: None,
            provider: None,
            agent_id: None,
            parts: Some(vec![UIPart::Text { text: "Nothing before noon.".into() }]),
            tool_calls: None,
            reasoning: None,
            intent: None,
            subject: None,
            reasoning_details: None,
        };
        append_message(&pool, "chat_t1".into(), reply).await.unwrap();

        keep_transcript(&pool, "chat_t1", Some("msg_ta"), vec![line("assistant", "Nothing before noon. Bye.")])
            .await
            .unwrap();
        let (raw,): (Value,) = sqlx::query_as("SELECT parts FROM app_chat_messages WHERE id = 'msg_ta'")
            .fetch_one(&pool)
            .await
            .unwrap();
        let parts = crate::api::chat::parts_from_jsonb(raw, "msg_ta").unwrap();
        assert_eq!(
            serde_json::to_value(&parts).unwrap(),
            json!([
                { "type": "text", "text": "Nothing before noon." },
                { "type": "voice", "lines": [{ "who": "assistant", "text": "Nothing before noon. Bye." }] }
            ])
        );
        // The reply the chat model reads is unchanged.
        assert_eq!(reply_to(&pool, "chat_t1", "msg_ta").await.unwrap().as_deref(), Some("Nothing before noon."));

        // A session with no request, in a chat that does not exist yet.
        keep_transcript(&pool, "chat_t2", None, vec![line("you", "Just thinking out loud"), line("assistant", "Take your time.")])
            .await
            .unwrap();
        let (title,): (String,) = sqlx::query_as("SELECT title FROM app_chats WHERE id = 'chat_t2'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(title, "Just thinking out loud");
        let (role, content): (String, String) =
            sqlx::query_as("SELECT role, content FROM app_chat_messages WHERE chat_id = 'chat_t2'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((role.as_str(), content.as_str()), ("assistant", ""));
    }

    #[test]
    fn only_one_ask_per_chat_starts_at_a_time() {
        let first = Starting::claim("chat_s1").expect("the first ask starts");
        assert!(Starting::claim("chat_s1").is_none(), "a second ask in the same chat is refused");
        assert!(Starting::claim("chat_s2").is_some(), "another chat is not held up");
        drop(first);
        assert!(Starting::claim("chat_s1").is_some(), "the chat is free once the turn started");
    }

    #[test]
    fn steps_follow_the_turns_tool_calls() {
        let lines: Vec<String> = [
            json!({ "type": "text-delta", "id": "t", "delta": "Looking." }).to_string(),
            json!({ "type": "tool-input-start", "toolCallId": "c1", "toolName": "sql_query" }).to_string(),
            json!({ "type": "tool-input-available", "toolCallId": "c1", "toolName": "sql_query", "input": { "q": "tasks" } }).to_string(),
            json!({ "type": "tool-output-available", "toolCallId": "c1", "output": {} }).to_string(),
            json!({ "type": "tool-input-start", "toolCallId": "c2", "toolName": "web_search" }).to_string(),
            json!({ "type": "tool-input-start", "toolCallId": "c3", "toolName": "web_search" }).to_string(),
            json!({ "type": "tool-output-error", "toolCallId": "c3", "errorText": "no" }).to_string(),
            "[DONE]".to_string(),
        ]
        .into();
        let steps = steps_in(&lines);
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0]["tool"], "sql_query");
        assert_eq!(steps[0]["input"]["q"], "tasks");
        assert_eq!(steps[0]["state"], "done");
        assert_eq!(steps[1]["state"], "running");
        assert_eq!(steps[2]["state"], "failed");
    }

    #[test]
    fn the_reply_is_the_text_after_the_last_tool_call() {
        let parts: Vec<UIPart> = serde_json::from_value(json!([
            { "type": "text", "text": "I'll pull the branch list first." },
            { "type": "tool-invocation", "toolCallId": "c1", "toolName": "web_search", "state": "output-available", "input": {} },
            { "type": "text", "text": "Let me pull the rest." },
            { "type": "tool-invocation", "toolCallId": "c2", "toolName": "web_search", "state": "output-available", "input": {} },
            { "type": "reasoning", "text": "Thinking." },
            { "type": "text", "text": "There are 20 branches." }
        ]))
        .expect("parts");
        assert_eq!(final_answer(&parts).as_deref(), Some("There are 20 branches."));

        let no_answer: Vec<UIPart> = serde_json::from_value(json!([
            { "type": "text", "text": "Looking." },
            { "type": "tool-invocation", "toolCallId": "c1", "toolName": "web_search", "state": "output-available", "input": {} }
        ]))
        .expect("parts");
        assert_eq!(final_answer(&no_answer), None);
    }

    #[test]
    fn links_are_read_as_their_text() {
        assert_eq!(
            clip_reply("Due tomorrow ([1 task](/chat/chat_a/tool/call_1)). See [Bennu Coffee](https://example.com/b)."),
            "Due tomorrow (1 task). See Bennu Coffee."
        );
        assert_eq!(clip_reply("A [bracket] alone, and a(paren)."), "A [bracket] alone, and a(paren).");
        assert_eq!(clip_reply("[not a link](has space)"), "[not a link](has space)");
    }

    #[test]
    fn a_long_reply_is_cut_and_points_to_the_chat() {
        assert_eq!(clip_reply("  Short.  "), "Short.");
        let long = "word ".repeat(2_000);
        let cut = clip_reply(&long);
        assert!(cut.ends_with("The rest is in the chat."));
        assert!(cut.chars().count() < MAX_REPLY_CHARS + 40);
    }

    /// A voice request is an ordinary chat turn: the owner's message, in the
    /// chat mode a typed message uses, stored like one.
    #[test]
    fn a_request_becomes_an_ordinary_turn() {
        let request = turn_request("chat_abc", "msg_1", "Add oat milk to the shopping list", None, vec![], Some("America/Chicago".into()));
        assert_eq!(request.chat_id, "chat_abc");
        assert_eq!(request.agent_mode, "chat");
        assert!(!request.temporary);
        assert_eq!(request.messages.len(), 1);
        assert_eq!(request.messages[0].id.as_deref(), Some("msg_1"));
        assert_eq!(request.messages[0].text(), "Add oat milk to the shopping list");
        assert_eq!(request.timezone.as_deref(), Some("America/Chicago"));
    }

    #[test]
    fn an_answer_stays_on_the_list_for_a_day() {
        let at = Utc.with_ymd_and_hms(2031, 3, 1, 9, 0, 0).unwrap();
        remember_answer("msg_fresh_test", "chat_a", "Three flights under your budget.", at);
        let listed = |now| answers_at(now).into_iter().filter(|a| a.user_message_id == "msg_fresh_test").count();
        assert_eq!(listed(at + chrono::Duration::hours(23)), 1);
        assert_eq!(listed(at + chrono::Duration::hours(25)), 0);
        assert_eq!(listed(at - chrono::Duration::hours(1)), 0, "not listed before it happened");
    }

    async fn chat_with(pool: &PgPool, chat_id: &str, rows: &[(&str, &str, &str)]) {
        use crate::api::chats::{append_message, ChatMessage};
        sqlx::query("INSERT INTO app_chats (id, title, message_count) VALUES ($1, 'Voice', 0)")
            .bind(chat_id)
            .execute(pool)
            .await
            .unwrap();
        for (id, role, content) in rows {
            let message = ChatMessage {
                id: Some(id.to_string()),
                role: role.to_string(),
                content: content.to_string(),
                timestamp: crate::types::Timestamp::now(),
                model: None,
                provider: None,
                agent_id: None,
                parts: None,
                tool_calls: None,
                reasoning: None,
                intent: None,
                subject: None,
                reasoning_details: None,
            };
            append_message(pool, chat_id.to_string(), message).await.unwrap();
        }
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_reply_is_the_row_the_request_named(pool: PgPool) {
        chat_with(
            &pool,
            "chat_v1",
            &[
                ("msg_q1", "user", "What's on tomorrow?"),
                ("msg_a1", "assistant", "Nothing before noon."),
                ("msg_q2", "user", "Add a task to call the dentist"),
            ],
        )
        .await;
        assert_eq!(reply_to(&pool, "chat_v1", "msg_a1").await.unwrap().as_deref(), Some("Nothing before noon."));
        // A user row is never a reply, and a turn that wrote nothing has none.
        assert_eq!(reply_to(&pool, "chat_v1", "msg_q2").await.unwrap(), None);
        assert_eq!(reply_to(&pool, "chat_v1", "msg_missing").await.unwrap(), None);
    }

    /// The turn ends after the session: with nobody waiting, the reply is a
    /// notice; once a wait has delivered it, it is not.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_unclaimed_reply_becomes_a_notice_and_a_delivered_one_does_not(pool: PgPool) {
        chat_with(
            &pool,
            "chat_v2",
            &[("msg_n1", "user", "Find flights to Austin"), ("msg_n1a", "assistant", "Three flights under your budget.")],
        )
        .await;
        let turns = LiveTurns::new();

        let turn = turns.start("chat_v2");
        let following = follow("chat_v2", "msg_n1", "msg_n1a", "Find flights to Austin", turn.clone());
        turns.finish("chat_v2", &turn);
        notice_if_unclaimed(pool.clone(), "chat_v2".into(), following).await;
        let listed = answers_at(Utc::now());
        let answer = listed.iter().find(|a| a.user_message_id == "msg_n1").expect("a notice");
        assert_eq!(answer.reply, "Three flights under your budget.");
        assert_eq!(answer.chat_id, "chat_v2");

        let turn = turns.start("chat_v2");
        let following = follow("chat_v2", "msg_n2", "msg_n1a", "Find flights to Austin", turn.clone());
        following.delivered.store(true, Ordering::SeqCst);
        turns.finish("chat_v2", &turn);
        notice_if_unclaimed(pool, "chat_v2".into(), following).await;
        assert!(answers_at(Utc::now()).iter().all(|a| a.user_message_id != "msg_n2"));
    }

    #[test]
    fn the_model_gets_two_tools() {
        let tools = tools();
        let names: Vec<&str> = tools.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["ask_virtues", "end_session"]);
        assert_eq!(tools[0]["parameters"]["required"], json!(["request"]));
    }
}
