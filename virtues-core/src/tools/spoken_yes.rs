//! A request made out loud is read back before it sends or deletes.
//!
//! A typed chat turn is the owner at their own keyboard, and `send_imessage`
//! runs for it without asking. A turn that came from a live voice session
//! (`ToolContext::spoken`) is different in two ways: the words reached the
//! chat through speech recognition, which mishears names and wording, and
//! the session may have been opened by the wake phrase with the phone locked,
//! where anyone in the room can speak and nobody sees the chat's undo card.
//!
//! So in a spoken turn, a call that messages another person, or that deletes
//! or overwrites in a connected service, runs only when an earlier turn of
//! the same chat asked for the same thing. The first call is refused with a
//! sentence telling the model to say what it would do and ask for a yes. The
//! owner's answer arrives as a new turn, and the same call then runs. The
//! model cannot skip the question: no argument stands in for the earlier
//! turn.
//!
//! What waits is kept in memory. A restart forgets it, and the model asks
//! again.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

/// A yes counts for this long after the question.
const WAIT: Duration = Duration::from_secs(10 * 60);

/// What one chat was last asked about.
struct Waiting {
    tool: &'static str,
    /// What the call would do, as [`subject`] wrote it.
    what: String,
    /// The turn that asked. The call that runs is in a later one.
    turn: String,
    asked: Instant,
}

static WAITING: LazyLock<Mutex<HashMap<String, Waiting>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// One spoken call, as this module reads it.
struct Call {
    tool: &'static str,
    /// What the yes is for. The call after the yes must name the same thing.
    what: String,
    /// Whether this call acts. A `connection` call without `confirmed` only
    /// reports what would change, which is the question being asked.
    acts: bool,
    /// What the model is told when the call has to wait.
    ask: &'static str,
}

const ASK_MESSAGE: &str = "Not sent. A message asked for out loud is read back first. Say who it goes to and the words, and ask whether to send it. After a yes, call send_imessage again with the same `to`, `text`, `attachments` and `at`.";

const ASK_CHANGE: &str = "Not done. A change asked for out loud is described first. Say what it would delete or overwrite, and ask for a yes. After a yes, call connection again with `confirmed: true`.";

/// Lowercase, with runs of whitespace as one space, so a call repeated after
/// the yes matches when only its spacing or capitals moved.
fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn text_of(arguments: &Value, key: &str) -> String {
    plain(arguments.get(key).and_then(Value::as_str).unwrap_or_default())
}

/// The spoken calls that wait for a yes: a message to another person, and a
/// connected service's deleting or overwriting tools.
fn subject(tool: &str, arguments: &Value) -> Option<Call> {
    match tool {
        super::send_imessage::TOOL => {
            let attachments = arguments.get("attachments").cloned().unwrap_or(Value::Null);
            Some(Call {
                tool: super::send_imessage::TOOL,
                what: serde_json::json!([
                    text_of(arguments, "to"),
                    text_of(arguments, "text"),
                    attachments,
                    text_of(arguments, "at"),
                ])
                .to_string(),
                acts: true,
                ask: ASK_MESSAGE,
            })
        }
        super::connection::TOOL => Some(Call {
            tool: super::connection::TOOL,
            what: text_of(arguments, "name"),
            acts: arguments.get("confirmed").and_then(Value::as_bool) == Some(true),
            ask: ASK_CHANGE,
        }),
        _ => None,
    }
}

/// Whether a spoken turn's call may run now. `Some` is the refusal for the
/// model: nothing ran, and it has a question to ask.
pub fn check(chat_id: &str, turn: &str, tool: &str, arguments: &Value) -> Option<&'static str> {
    let call = subject(tool, arguments)?;
    let mut waiting = WAITING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    waiting.retain(|_, w| w.asked.elapsed() < WAIT);
    let asked_earlier = waiting
        .get(chat_id)
        .is_some_and(|w| w.tool == call.tool && w.what == call.what && w.turn != turn);
    if call.acts && asked_earlier {
        waiting.remove(chat_id);
        return None;
    }
    // A second call in the turn that asked keeps that turn's question.
    let same_question = waiting
        .get(chat_id)
        .is_some_and(|w| w.tool == call.tool && w.what == call.what);
    if !same_question {
        waiting.insert(
            chat_id.to_string(),
            Waiting { tool: call.tool, what: call.what, turn: turn.to_string(), asked: Instant::now() },
        );
    }
    call.acts.then_some(call.ask)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn message(to: &str, text: &str) -> Value {
        json!({ "to": to, "text": text })
    }

    #[test]
    fn a_message_waits_for_a_later_turn() {
        let chat = "chat_spoken_yes_message";
        let args = message("David Okafor", "Running ten minutes late");
        assert_eq!(check(chat, "turn-1", "send_imessage", &args), Some(ASK_MESSAGE));
        // The model trying again in the turn that asked changes nothing.
        assert_eq!(check(chat, "turn-1", "send_imessage", &args), Some(ASK_MESSAGE));
        // The owner answered: a new turn, the same call.
        assert_eq!(check(chat, "turn-2", "send_imessage", &message("david okafor", "Running  ten minutes late")), None);
        // One yes sends one message.
        assert_eq!(check(chat, "turn-3", "send_imessage", &args), Some(ASK_MESSAGE));
    }

    #[test]
    fn a_yes_covers_only_what_was_read_back() {
        let chat = "chat_spoken_yes_changed";
        assert!(check(chat, "turn-1", "send_imessage", &message("Nick", "On my way")).is_some());
        // Different words are a different message, and are read back again.
        assert!(check(chat, "turn-2", "send_imessage", &message("Nick", "On my way, save me a seat")).is_some());
        assert_eq!(check(chat, "turn-3", "send_imessage", &message("Nick", "On my way, save me a seat")), None);
    }

    #[test]
    fn a_connection_change_runs_after_the_turn_that_described_it() {
        let chat = "chat_spoken_yes_connection";
        let ask = json!({ "name": "linear", "task": "Delete the issue about the invoice" });
        let confirmed = json!({ "name": "Linear", "task": "Delete the issue about the invoice", "confirmed": true });
        // The first call acts on nothing: it reports what would change.
        assert_eq!(check(chat, "turn-1", "connection", &ask), None);
        // Confirming in the same turn skips the owner.
        assert_eq!(check(chat, "turn-1", "connection", &confirmed), Some(ASK_CHANGE));
        assert_eq!(check(chat, "turn-2", "connection", &confirmed), None);
        // Another service was never asked about.
        let other = json!({ "name": "notion", "task": "Delete the page", "confirmed": true });
        assert_eq!(check(chat, "turn-3", "connection", &other), Some(ASK_CHANGE));
    }

    #[test]
    fn other_tools_are_not_held() {
        assert_eq!(check("chat_spoken_yes_other", "turn-1", "create_task", &json!({ "title": "Call the vet" })), None);
    }
}
