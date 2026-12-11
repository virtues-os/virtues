//! The observability vocabulary: one spelling of every field, one subscriber,
//! and the spans that put a key on every line underneath them.
//!
//! # Why this exists
//!
//! The box had five tracing setups and four unrelated ledgers, and 535 log
//! call sites between them without a single `#[instrument]`. Every piece was
//! honest and none could name another: a failed skill run could not find its
//! own journal lines, because nothing on those lines said which run they
//! belonged to. Grep by time and hope was the whole story.
//!
//! So the point here is not "structured logging" as a style. It is that a
//! **key** — a run, a request, a chat turn — is stamped once, at the entry
//! point, and every line underneath inherits it. Then one `jq` filter is a
//! complete answer instead of the beginning of a search.
//!
//! # The vocabulary
//!
//! Field names are spelled here and nowhere else. Tracing's macros need
//! literal identifiers, so these cannot be `const`s used at the call site —
//! they are enforced by the span constructors below, which are the only
//! sanctioned way to open one of the five entry-point spans. If you find
//! yourself writing `run_id = …` by hand, use [`run_span`] instead.
//!
//! | Field | Meaning |
//! |---|---|
//! | `kind` | what happened, dotted, noun first: `box.crashed`, `skill.run.failed` |
//! | `source` | which process or device produced it: `box`, `skill:<id>`, `device:<id>` |
//! | `request_id` | one HTTP request; also returned as the `x-request-id` header |
//! | `run_id` | one skill run (`app_skill_runs.id`) |
//! | `skill_id` | which skill the run belongs to |
//! | `chat_id` / `turn_id` | a chat and one turn within it |
//! | `device_id` | the paired device acting |
//!
//! `severity` is not a field: it is the tracing level, and a second scale
//! beside it would immediately disagree with the first.
//!
//! # Format
//!
//! Text when stderr is a terminal, JSON when it is not. That falls out right
//! in both places we care about: a developer running `make dev` reads prose,
//! and a box under systemd writes JSON into journald, where `journalctl -o
//! json` plus `jq` can filter on the keys above. `VIRTUES_LOG_FORMAT=text|json`
//! forces one when the guess is wrong (piping dev output through `tee`, say).
//!
//! One process opts out of the guess: a skill subprocess, whose stderr is a
//! pipe read by the runner rather than a journal, asks for `Format::Text` — see
//! [`init_with`]. Detection would say "not a terminal" and be right about the
//! terminal and wrong about the destination.
//!
//! The `json` feature has been compiled into every tracing-subscriber
//! dependency in this repo since long before anything switched it on.

use std::sync::atomic::{AtomicU64, Ordering};

use tracing::Span;

/// How a process formats its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Text on a terminal, JSON otherwise. What every top-level binary wants.
    Auto,
    /// Always text. For a process whose stderr is captured and re-emitted by
    /// another process that adds the keys — see `init_with`'s note.
    Text,
}

/// Initialize the process-wide subscriber. Call once, as early as possible.
///
/// `default_filter` applies only when `RUST_LOG` is unset — it is the caller's
/// judgment about its own noise floor (interactive CLI commands want `warn`,
/// daemons want `info`), not a global default this module can pick.
///
/// Safe to call when something else already initialized a subscriber: the
/// second call loses and is ignored rather than panicking. Tests and
/// `#[sqlx::test]` cases routinely bring their own.
pub fn init(default_filter: &str) {
    init_with(default_filter, Format::Auto)
}

/// As [`init`], but with the format stated rather than guessed.
///
/// `Format::Text` exists for one case: a process whose stderr is a **pipe read
/// by another process of ours**, not a journal. A skill subprocess is the
/// example. Under `Auto` it sees a pipe, correctly concludes "not a terminal",
/// and emits JSON — which the runner then re-emits line by line inside the
/// `message` field of its own JSON line. The result is double-encoded: a
/// reader who filters to a run and asks for `.message` gets back a string of
/// JSON they have to parse a second time.
///
/// The runner already supplies `run_id` and `skill_id`, so the subprocess's
/// own structure adds nothing and costs legibility. It writes prose; the
/// wrapper makes it structured.
pub fn init_with(default_filter: &str, format: Format) {
    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(default_filter));

    if format == Format::Auto && want_json() {
        let _ = tracing_subscriber::fmt()
            .json()
            // Event fields at the top level, the enclosing span's fields under
            // `span`. This is the shape the runbooks assume:
            //   journalctl -u virtues -o json --output-fields=MESSAGE \
            //     | jq -r 'select(.MESSAGE|test("run_id")) | .MESSAGE | fromjson | .span.run_id'
            .flatten_event(true)
            .with_current_span(true)
            // The full ancestor list is the same keys again, one level in, and
            // triples the size of every line. The current span carries what a
            // reader filters on.
            .with_span_list(false)
            // `filename` and `line_number`: where a record was logged. A crash
            // report sends these in place of the message (see `crash_cut`).
            .with_file(true)
            .with_line_number(true)
            .with_env_filter(env_filter)
            .with_writer(std::io::stderr)
            .try_init();
    } else {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(env_filter)
            // Color only for a human at a terminal. The formatter's default is
            // ANSI-always, which is wrong for every text-mode consumer we have:
            // a skill's stderr is a pipe read by the runner, so the escape
            // codes ended up INSIDE the runner's JSON `message` field, where
            // they break grep and read as line noise. Seen on a real box.
            .with_ansi(console::Term::stderr().is_term())
            .with_writer(std::io::stderr)
            .try_init();
    }
}

/// JSON unless stderr is a terminal. `VIRTUES_LOG_FORMAT` overrides.
fn want_json() -> bool {
    match std::env::var("VIRTUES_LOG_FORMAT") {
        Ok(v) if v.trim().eq_ignore_ascii_case("json") => return true,
        Ok(v) if v.trim().eq_ignore_ascii_case("text") => return false,
        _ => {}
    }
    !console::Term::stderr().is_term()
}

/// One HTTP request. Opened by the `request_id` middleware; every handler,
/// query and downstream log line runs inside it.
pub fn request_span(request_id: &str, method: &str, path: &str) -> Span {
    tracing::info_span!("request", request_id, method, path)
}

/// One skill run. `run_id` is `app_skill_runs.id`, so a row in the run log
/// and the lines that produced it share a key.
pub fn run_span(run_id: &str, skill_id: &str) -> Span {
    tracing::info_span!("skill_run", run_id, skill_id)
}

/// One chat turn. `turn_id` is minted per request because nothing persists it
/// — two turns in the same chat are otherwise indistinguishable in the log,
/// which is precisely the case you are reading the log to tell apart.
pub fn turn_span(chat_id: &str, turn_id: &str) -> Span {
    tracing::info_span!("chat_turn", chat_id, turn_id)
}

/// A fresh turn id: `t_<process-unique counter>_<millis>`.
///
/// Not a UUID, deliberately — this is read by a person scanning a log, it
/// never leaves the process, and it only has to be unique among the turns a
/// reader is looking at. Short enough to eyeball in a filter.
pub fn new_turn_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let ms = chrono::Utc::now().timestamp_millis();
    format!("t{n}_{ms}")
}

/// A fresh request id, same reasoning as [`new_turn_id`].
pub fn new_request_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let ms = chrono::Utc::now().timestamp_millis();
    format!("r{n}_{ms}")
}

/// The keys of a log record that may leave the server in a crash report:
/// when and where it was logged, at what level. The message, the event's
/// fields and the span are left out, because any of them can quote the
/// owner's record (an event's title, a model's text, a device's name).
const CRASH_KEYS: [&str; 5] = ["timestamp", "level", "target", "filename", "line_number"];

/// Cut a crash log down to what may leave the server: where things failed,
/// never what the server was working on.
///
/// - One of our JSON records keeps only [`CRASH_KEYS`].
/// - A panic keeps its "panicked at" line, reduced to the thread and the
///   source location. The panic's message is printed on the next line (or,
///   from older Rust, inside this one) and is dropped.
/// - A backtrace keeps its "stack backtrace:" header and its frames, which
///   name our own functions and source files.
/// - Every other line is dropped, including other JSON and plain text.
///
/// The server applies this before it sends a crash report, and atlas applies
/// it again on receipt, because servers already installed send whole lines.
pub fn crash_cut(log: &str) -> String {
    let mut kept = Vec::new();
    let mut in_backtrace = false;
    for line in log.lines() {
        let trimmed = line.trim();
        if in_backtrace && is_frame(line) {
            kept.push(line.trim_end().to_string());
            continue;
        }
        in_backtrace = false;
        if trimmed == "stack backtrace:" {
            in_backtrace = true;
            kept.push(trimmed.to_string());
        } else if let Some(panic) = panic_location(trimmed) {
            kept.push(panic);
        } else if let Some(record) = record_location(trimmed) {
            kept.push(record);
        }
    }
    kept.join("\n")
}

/// A frame of a Rust backtrace: `  12: some::function` or `      at src/x.rs:3:9`.
/// Both are indented, which a panic message on its own line is not.
fn is_frame(line: &str) -> bool {
    if !line.starts_with(' ') {
        return false;
    }
    let t = line.trim_start();
    if t.starts_with("at ") {
        return true;
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && t[digits..].starts_with(": ")
}

/// `thread 'name' panicked at src/x.rs:3:9`, with nothing after the location.
fn panic_location(line: &str) -> Option<String> {
    let (before, rest) = line.split_once("panicked at ")?;
    // Rust before 1.73 put the message first: `panicked at 'msg', src/x.rs:3:9`.
    let location = if rest.starts_with('\'') { rest.rsplit_once("', ")?.1 } else { rest };
    let location = location.trim().trim_end_matches(':');
    if !is_source_location(location) {
        return None;
    }
    let thread = before
        .strip_prefix("thread '")
        .and_then(|t| t.strip_suffix("' "))
        .filter(|name| !name.contains('\''));
    Some(match thread {
        Some(name) => format!("thread '{name}' panicked at {location}"),
        None => format!("panicked at {location}"),
    })
}

/// `path:line:column`, with no spaces in the path.
fn is_source_location(s: &str) -> bool {
    let mut parts = s.rsplitn(3, ':');
    let (Some(col), Some(line), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let numeric = |n: &str| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit());
    numeric(col) && numeric(line) && !path.is_empty() && !path.contains(char::is_whitespace)
}

/// One of our JSON records, reduced to [`CRASH_KEYS`]. `None` for anything else.
fn record_location(line: &str) -> Option<String> {
    let serde_json::Value::Object(record) = serde_json::from_str::<serde_json::Value>(line).ok()? else {
        return None;
    };
    record.get("level")?;
    let kept: serde_json::Map<String, serde_json::Value> = CRASH_KEYS
        .iter()
        .filter_map(|k| record.get(*k).map(|v| (k.to_string(), v.clone())))
        .collect();
    serde_json::to_string(&kept).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A crash log with every shape that has carried the owner's record:
    /// a model's text, an event's title, a device's name, an upstream error
    /// and a panic message, in both of Rust's panic formats.
    const CONTENT_LOG: &str = concat!(
        r#"{"timestamp":"2026-12-07T10:00:00Z","level":"ERROR","message":"could not parse any events","date":"2026-12-06","response":"Lunch with David Okafor at the clinic","target":"virtues::api::day_summary","filename":"src/api/day_summary.rs","line_number":565,"span":{"run_id":"run_1"}}"#, "\n",
        r#"{"timestamp":"2026-12-07T10:00:01Z","level":"ERROR","message":"could not store an event","label":"Therapy session","error":"duplicate key","target":"virtues::api::day_summary"}"#, "\n",
        r#"{"timestamp":"2026-12-07T10:00:02Z","level":"ERROR","message":"upload failed","device":"Nick's iPhone","source":"device:dev_1","kind":"ios.upload"}"#, "\n",
        "thread 'tokio-runtime-worker' panicked at src/api/events.rs:88:9:\n",
        "called `Result::unwrap()` on an `Err` value: \"divorce lawyer\"\n",
        "thread 'main' panicked at 'no row for Nick', src/main.rs:2:5\n",
        "stack backtrace:\n",
        "   0: rust_begin_unwind\n",
        "             at /rustc/abc/library/std/src/panicking.rs:665:5\n",
        "   1: virtues::api::events::store\n",
        "note: run with `RUST_BACKTRACE=1` to display a backtrace\n",
        "search: divorce lawyer\n",
        r#"{"records":[{"name":"Nick"}]}"#, "\n",
    );

    #[test]
    fn a_crash_cut_keeps_where_things_failed() {
        let cut = crash_cut(CONTENT_LOG);
        let lines: Vec<&str> = cut.lines().collect();
        assert_eq!(
            lines,
            [
                r#"{"filename":"src/api/day_summary.rs","level":"ERROR","line_number":565,"target":"virtues::api::day_summary","timestamp":"2026-12-07T10:00:00Z"}"#,
                r#"{"level":"ERROR","target":"virtues::api::day_summary","timestamp":"2026-12-07T10:00:01Z"}"#,
                r#"{"level":"ERROR","timestamp":"2026-12-07T10:00:02Z"}"#,
                "thread 'tokio-runtime-worker' panicked at src/api/events.rs:88:9",
                "thread 'main' panicked at src/main.rs:2:5",
                "stack backtrace:",
                "   0: rust_begin_unwind",
                "             at /rustc/abc/library/std/src/panicking.rs:665:5",
                "   1: virtues::api::events::store",
            ]
        );
    }

    #[test]
    fn a_crash_cut_leaves_out_the_owners_record() {
        let cut = crash_cut(CONTENT_LOG);
        for content in ["David", "clinic", "Therapy", "duplicate key", "Nick", "divorce", "run_1", "device:", "ios.upload"] {
            assert!(!cut.contains(content), "{content:?} left in the cut:\n{cut}");
        }
    }

    #[test]
    fn a_crash_cut_of_a_cut_is_the_same() {
        // Atlas cuts what an up-to-date server already cut.
        let once = crash_cut(CONTENT_LOG);
        assert_eq!(crash_cut(&once), once);
    }

    #[test]
    fn a_panic_line_without_a_source_location_is_dropped() {
        assert_eq!(crash_cut("thread 'main' panicked at the thought of Nick"), "");
        assert_eq!(crash_cut("thread 'a b' panicked at src/x.rs:1:2:"), "thread 'a b' panicked at src/x.rs:1:2");
    }

    #[test]
    fn ids_are_unique_and_short() {
        let a = new_turn_id();
        let b = new_turn_id();
        assert_ne!(a, b);
        // A reader has to be able to hold one of these in their eye while
        // typing a filter. If this ever grows past ~20 chars, the format
        // changed into something that wants to be a UUID and should just be
        // one.
        assert!(a.len() < 24, "turn id got long: {a}");
        assert!(new_request_id().starts_with('r'));
    }

    /// The shape the runbooks and `docs/operate/recovery.md` depend on:
    /// `.span.run_id` on a line emitted inside a run span, event fields at the
    /// top level. This is the contract, not an implementation detail — if
    /// `flatten_event`/`with_current_span` ever change, every saved `jq`
    /// filter silently returns null, which reads as "no such run" rather than
    /// as a broken query. That failure mode is why this is a test.
    #[test]
    fn a_line_inside_a_run_span_carries_the_run_id() {
        use std::io::Write;
        use std::sync::{Arc, Mutex};

        #[derive(Clone, Default)]
        struct Buf(Arc<Mutex<Vec<u8>>>);
        impl Write for Buf {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Buf {
            type Writer = Buf;
            fn make_writer(&'a self) -> Self::Writer {
                self.clone()
            }
        }

        let buf = Buf::default();
        // Mirrors the JSON arm of `init`. Kept explicit rather than factored
        // out: the point is to assert the shape a reader actually gets, so a
        // test that shared a builder with the code under test could pass while
        // the real output was wrong.
        let subscriber = tracing_subscriber::fmt()
            .json()
            .flatten_event(true)
            .with_current_span(true)
            .with_span_list(false)
            .with_file(true)
            .with_line_number(true)
            .with_writer(buf.clone())
            .finish();

        tracing::subscriber::with_default(subscriber, || {
            let span = run_span("run_123", "day_summary");
            let _g = span.enter();
            tracing::warn!(kind = "skill.stderr", "skill stderr: boom");
        });

        let out = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        let line: serde_json::Value =
            serde_json::from_str(out.lines().next().expect("a line")).expect("valid JSON");

        assert_eq!(line["span"]["run_id"], "run_123");
        assert_eq!(line["span"]["skill_id"], "day_summary");
        // Event fields flattened to the top level, not nested under "fields".
        assert_eq!(line["kind"], "skill.stderr");
        assert_eq!(line["level"], "WARN");
        // Where it was logged, which is what a crash report keeps.
        assert_eq!(line["filename"], file!());
        assert!(line["line_number"].as_u64().is_some());
    }

    #[test]
    fn log_format_env_overrides_the_tty_guess() {
        // Serial-unsafe by nature (process env), but these two are the only
        // readers and neither runs concurrently with the other.
        std::env::set_var("VIRTUES_LOG_FORMAT", "json");
        assert!(want_json());
        std::env::set_var("VIRTUES_LOG_FORMAT", "TEXT");
        assert!(!want_json());
        std::env::remove_var("VIRTUES_LOG_FORMAT");
    }
}
