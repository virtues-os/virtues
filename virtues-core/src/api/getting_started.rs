//! Getting started: Setup's steps, derived from rows.
//!
//! Which steps are done and whether the box can call a model are DERIVED
//! here, from rows, on every read. Nothing stores progress. The only stored
//! state is the skips, in `app_user_profile.getting_started_dismissed`
//! (migration 0014), which this module writes. Setup reads the state through
//! `GET /api/getting-started` (`StepAi`, `setup.svelte.ts`).

use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::api::subscription::Payment;
use crate::error::{Error, Result};
use crate::middleware::auth::AuthUser;
use crate::server::webhook::AppState;

/// The getting-started chat that older servers created at boot. A server
/// whose interview began in it keeps the transcript there, so
/// [`interview_source`] and `ChatMode::resolve` still know the id; boot
/// deletes the chat where nobody wrote in it (`prod_seed`).
pub const GETTING_STARTED_CHAT_ID: &str = "chat_getting_started";

/// The steps, in walking order. Drawing the chapters (`timeline`) and the
/// interview are separate, separately skippable steps.
pub const STEP_IDS: [&str; 5] = [
    "connect_ai",
    "introductions",
    "connect_world",
    "timeline",
    "interview",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Done,
    Open,
    Skipped,
}

#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub id: &'static str,
    pub title: &'static str,
    pub status: StepStatus,
    /// How a done step got done, where it matters ("subscription" | "byo" |
    /// "chatgpt_plan"),
    /// or, on an open `connect_ai`, "linked": signed in, with no
    /// subscription behind the account, or "unchecked": signed in, and the
    /// Virtues account service couldn't be asked whether the account pays.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<&'static str>,
    /// Server-authored copy for the step's current state — render verbatim.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Started but not done (the interview has begun, no document yet).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub underway: bool,
    /// Integrations in place, for the step that counts them: the ask and
    /// the settled line read differently with two connected than with none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connected: Option<i64>,
    /// What is actually feeding the record, named. "The record is being
    /// written from Google and this Mac" is a payoff; "from what you
    /// connected" is a receipt for something anonymous.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<String>>,
    /// The person has moved past this step themselves (the dismissed list
    /// carries it). Read for a step that is done by rows before the walk
    /// reached it — integrations already in place — so Setup can still stop
    /// there once and offer more, rather than skip it silently.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub acknowledged: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct GettingStartedState {
    /// Setup's answer to "can this box call a model": a link atlas says is
    /// paid, or an active BYO route. A link atlas can't be asked about is not
    /// counted: the step stays open and says the server couldn't check. The
    /// dev skip (`VIRTUES_DEV_SKIP_SETUP`) counts, or every checkout would
    /// open locked.
    /// Stricter than `ai_connected()`, the per-turn gate, which counts any
    /// link: a free account's turns reach the gateway and are refused there
    /// with the wallet's own reason, while Setup keeps the step open.
    pub ai_connected: bool,

    pub steps: Vec<Step>,
    /// The first narrated day, once one exists — the promise line's payoff.
    pub first_day: Option<chrono::NaiveDate>,
    /// Every step done or skipped: the sidebar card goes, the mast collapses.
    pub graduated: bool,
    /// When an interview began in the getting-started chat, on a server old
    /// enough to have run one there. The drafter reads that chat's transcript
    /// from this instant on ([`interview_source`]).
    pub interview_started_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl GettingStartedState {
    pub fn step(&self, id: &str) -> Option<&Step> {
        self.steps.iter().find(|s| s.id == id)
    }

    /// An interview begun in the getting-started chat, with no document yet.
    pub fn interview_underway(&self) -> bool {
        self.interview_started_at.is_some()
            && self.step("interview").map(|s| s.status != StepStatus::Done).unwrap_or(false)
    }
}

/// Is this one of the steps.
pub fn is_step(id: &str) -> bool {
    STEP_IDS.contains(&id)
}

fn title(id: &str) -> &'static str {
    match id {
        "connect_ai" => "Connect AI",
        "introductions" => "Introductions",
        "connect_world" => "Integrations",
        "timeline" => "Timeline",
        "interview" => "Your story",
        _ => "",
    }
}

/// What the open `connect_ai` step says when the server couldn't ask the
/// Virtues account service whether the account pays.
pub const UNCHECKED_DETAIL: &str = "Your server couldn't check your subscription with Virtues. Check your server's internet connection. This step updates once your server can check.";

/// How `connect_ai` reads: whether AI is connected, how, and what the step
/// says. `linked` is the account step being done, `payment` what atlas says
/// stands behind it (`None` when nothing was asked).
struct ConnectAi {
    connected: bool,
    via: Option<&'static str>,
    detail: Option<String>,
}

fn connect_ai_reading(linked: bool, skip: bool, payment: Option<Payment>, byo: bool) -> ConnectAi {
    let account = linked && (skip || payment == Some(Payment::Paid));
    let via = if account {
        Some("subscription")
    } else if byo {
        Some("byo")
    } else {
        match payment {
            // Signed in, nothing paid: the step says so instead of offering a
            // sign-in they already did.
            Some(Payment::Free) => Some("linked"),
            Some(Payment::Unknown) => Some("unchecked"),
            // A dead key gets no `via`, so the step offers signing in again.
            _ => None,
        }
    };
    ConnectAi {
        connected: account || byo,
        detail: (via == Some("unchecked")).then(|| UNCHECKED_DETAIL.to_string()),
        via,
    }
}

/// Can the box call a model right now. The light predicate for the chat
/// turn: the subscription key, an active BYO row or a signed-in ChatGPT
/// plan, plus the dev skip. It
/// counts a free account's link on purpose: asking atlas on every turn
/// would slow each one, and the wallet refuses an unpaid call with a better
/// reason than this could. Setup's stricter reading is
/// `GettingStartedState::ai_connected`.
pub async fn ai_connected(pool: &PgPool) -> bool {
    if dev_skip() {
        return true;
    }
    // absent-ok: no readable key is no key (see `box_status::compute_status`).
    let linked = crate::virtues_api::renew::has_api_key(pool)
        .await
        .unwrap_or(false);
    linked
        || crate::api::settings_byo::byo_is_active(pool).await
        || crate::api::chatgpt_plan::is_signed_in(pool).await
}

fn dev_skip() -> bool {
    std::env::var("VIRTUES_DEV_SKIP_SETUP")
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false)
}

/// The whole derived state. Reads the setup state the wizard and the CLI
/// already agree on, then the few rows the four steps key on.
pub async fn compute(pool: &PgPool) -> Result<GettingStartedState> {
    let setup = crate::api::box_status::compute_setup_state(pool)
        .await
        .map_err(|e| Error::Database(format!("setup state: {e}")))?;
    let done = |id: &str| -> bool {
        setup
            .setup
            .iter()
            .chain(setup.onboarding.iter())
            .find(|s| s.id == id)
            .map(|s| s.done)
            .unwrap_or(false)
    };

    let byo = crate::api::settings_byo::byo_is_active(pool).await;
    let chatgpt_plan = crate::api::chatgpt_plan::is_signed_in(pool).await;
    // `account` is the link, or the dev skip marking every setup step done —
    // which is exactly the dev arm this needs. A link is identity, not
    // billing: Setup signs in before pairing, so a free account links too,
    // and counting that as AI passed the person over Subscription onto an
    // empty wallet. So a link counts only when atlas says it pays.
    //
    // When atlas can't be asked and nothing is cached (`Payment::Unknown`),
    // the link does not count either. The account may be free, and moving it
    // past the step would leave every wallet call refused with
    // `no_subscription`. The step stays open and says the server couldn't
    // check. `pays` keeps the last answer it had, so this happens only when
    // the server has had no answer since it started.
    let payment = if done("account") && !dev_skip() {
        Some(crate::api::subscription::pays(pool).await)
    } else {
        None
    };
    let ai = connect_ai_reading(done("account"), dev_skip(), payment, byo);
    // A signed-in ChatGPT plan answers every text turn, whatever else is set.
    let ai_connected = ai.connected || chatgpt_plan;

    type ProfileRow = (
        Option<String>,
        Vec<String>,
        Option<chrono::DateTime<chrono::Utc>>,
    );
    let profile = sqlx::query_as::<_, ProfileRow>(
        "SELECT preferred_name, getting_started_dismissed, interview_started_at \
           FROM app_user_profile LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("read profile for getting started: {e}")))?;
    // absent-ok: no profile row yet IS the fresh box — nothing named, nothing skipped.
    let (preferred_name, dismissed, interview_started_at) =
        profile.unwrap_or((None, Vec::new(), None));
    /* Introductions are made when the person has said what to call them.
     *
     * `preferred_name` ONLY, never `full_name`: signing in to a subscription
     * fills `full_name` from the account, which once silently settled this
     * step without anyone being asked. The preferred name is asked in exactly
     * one place — the naming step of Getting started — so it is the honest
     * gate.
     *
     * The birth date USED to be the other half of this gate (the lifeline is
     * drawn against it). Since 2026-09-23 it is asked on the timeline itself,
     * the last step, as the timeline's left edge — so gating the second step
     * on it held introductions open until the very end.
     */
    let introduced = preferred_name
        .as_deref()
        .is_some_and(|n| !n.trim().is_empty());
    let skipped = |id: &str| dismissed.iter().any(|d| d == id);

    let status = |id: &str, is_done: bool| {
        if is_done {
            StepStatus::Done
        } else if skipped(id) {
            StepStatus::Skipped
        } else {
            StepStatus::Open
        }
    };

    // Connect your world: something flowing, by the rule the old page used —
    // a source row, or a device that has landed data. A collector running
    // with a denied permission is said, not hidden behind the check.
    /* Integrations close when the PERSON says so, not when the first row
     * lands, so the walk never moves on mid-thought.
     *
     *   done     something is flowing AND they pressed Continue
     *   skipped  nothing is flowing and they pressed Not now
     *   open     anything else, including "I have three and I am still going"
     */
    let flowing = done("first_source") || done("device_collecting");
    // What is already in place, said in the ask when the walk reaches this
    // step with rows already there: "3 integrations connected".
    // Names come from the source catalog: the credentials hold only ids. (A
    // join on a `sources` table, which doesn't exist, left this empty on
    // every box.) Devices that have sent data are named too, as the person's
    // own ("your iPhone"), since they are most of what feeds a new record.
    let non_sources = crate::api::box_status::non_source_ids();
    let connected_ids: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT key FROM credentials \
          WHERE kind = 'source' AND status = 'active' AND key <> ALL($1)",
    )
    .bind(&non_sources)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("list connected sources: {e}")))?;
    let sending_devices: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT d.source_id FROM app_device d \
           JOIN app_skills a ON a.device_id = d.id \
           JOIN app_skill_runs r ON r.skill_id = a.id \
          WHERE d.revoked_at IS NULL AND d.source_id IS NOT NULL \
            AND r.status = 'success'",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("list sending devices: {e}")))?;
    let name_of = |id: &str| {
        crate::skill_templates::lookup_source(id)
            .map(|s| s.display_name)
            // absent-ok: a source no longer in the catalog is still named, by its id
            .unwrap_or_else(|| id.to_string())
    };
    let mut source_names: Vec<String> = connected_ids.iter().map(|id| name_of(id)).collect();
    source_names.sort();
    source_names.extend(sending_devices.iter().map(|id| format!("your {}", name_of(id))));
    let integrations = connected_ids.len() as i64;
    // `detail` is the one thing still to see to, if any — a collector
    // running with a permission denied. The count has its own field.
    let world_detail = if setup.degraded.is_empty() {
        None
    } else {
        let names: Vec<String> = setup
            .degraded
            .iter()
            .map(|d| {
                format!(
                    "{} is running without {}",
                    d.label.clone().unwrap_or_else(|| "a device".to_string()),
                    d.denied.join(", ")
                )
            })
            .collect();
        Some(names.join("; "))
    };

    /* The timeline is done when any chapter exists, an unnamed stretch
     * included: someone who drew their life and left a stretch unnamed has
     * still drawn it. The interview's close also writes chapters, so an
     * interview finished first settles this too, which is true.
     *
     * The interview is done only by its document. For one day (2026-09-23)
     * chapters settled it as well, when the two were one step; now they are
     * two, and a drawn timeline says nothing about whether anyone was
     * interviewed.
     */
    let has_chapters: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM wiki_chapters)")
        .fetch_one(pool)
        .await
        .map_err(|e| Error::Database(format!("check chapters for getting started: {e}")))?;
    let interview_done = done("narrative_identity_ready");
    let interview_started = interview_started_at.is_some();

    let mut steps = vec![
        Step {
            id: "connect_ai",
            title: title("connect_ai"),
            status: status("connect_ai", ai_connected),
            via: if chatgpt_plan { Some("chatgpt_plan") } else { ai.via },
            detail: if chatgpt_plan { None } else { ai.detail },
            connected: None,
            sources: None,
            underway: false,
            acknowledged: skipped("connect_ai"),
        },
        Step {
            id: "introductions",
            title: title("introductions"),
            status: status("introductions", introduced),
            via: None,
            detail: None,
            connected: None,
            sources: None,
            underway: false,
            acknowledged: skipped("introductions"),
        },
        Step {
            id: "connect_world",
            title: title("connect_world"),
            status: if flowing && skipped("connect_world") {
                StepStatus::Done
            } else if !flowing && skipped("connect_world") {
                StepStatus::Skipped
            } else {
                StepStatus::Open
            },
            via: None,
            detail: world_detail,
            connected: Some(integrations),
            sources: Some(source_names.clone()),
            underway: false,
            acknowledged: skipped("connect_world"),
        },
        Step {
            id: "timeline",
            title: title("timeline"),
            status: status("timeline", has_chapters),
            via: None,
            detail: None,
            connected: None,
            sources: None,
            underway: false,
            acknowledged: skipped("timeline"),
        },
        Step {
            id: "interview",
            title: title("interview"),
            status: status("interview", interview_done),
            via: None,
            detail: None,
            connected: None,
            sources: None,
            underway: interview_started && !interview_done,
            acknowledged: skipped("interview"),
        },
    ];

    // A dev checkout (`make dev`) opens as a box that finished Setup, so the
    // rail has no Setup tile. Clear the flag to walk the real steps.
    if dev_skip() {
        for step in &mut steps {
            step.status = StepStatus::Done;
        }
    }

    let graduated = steps.iter().all(|s| s.status != StepStatus::Open);
    let first_day = crate::api::census::first_narrated_day(pool).await;

    Ok(GettingStartedState {
        ai_connected,
        steps,
        first_day,
        graduated,
        interview_started_at,
    })
}

/// Where the interview's transcript lives and where it starts: the
/// getting-started chat from `interview_started_at` on, on a server whose
/// interview began there, or else the interview's own chat whole.
pub async fn interview_source(
    pool: &PgPool,
) -> Result<(&'static str, Option<chrono::DateTime<chrono::Utc>>)> {
    let since: Option<Option<chrono::DateTime<chrono::Utc>>> =
        sqlx::query_scalar("SELECT interview_started_at FROM app_user_profile LIMIT 1")
            .fetch_optional(pool)
            .await
            .map_err(|e| Error::Database(format!("read interview start: {e}")))?;
    Ok(match since.flatten() {
        Some(ts) => (GETTING_STARTED_CHAT_ID, Some(ts)),
        None => (crate::api::narrative_draft::INTERVIEW_CHAT_ID, None),
    })
}

/// Skip (or un-skip) a step: the one stored fact about getting started.
/// `skipped = false` removes the id and the step goes back to being derived
/// from rows.
pub async fn set_skipped(pool: &PgPool, step: &str, skipped: bool) -> Result<()> {
    if !is_step(step) {
        return Err(Error::InvalidInput(format!("unknown getting-started step: {step}")));
    }
    let sql = if skipped {
        "UPDATE app_user_profile SET getting_started_dismissed = \
         array_append(array_remove(getting_started_dismissed, $1), $1)"
    } else {
        "UPDATE app_user_profile SET getting_started_dismissed = \
         array_remove(getting_started_dismissed, $1)"
    };
    sqlx::query(sql)
        .bind(step)
        .execute(pool)
        .await
        .map_err(|e| Error::Database(format!("skip getting-started step: {e}")))?;
    Ok(())
}

fn answer(r: Result<GettingStartedState>) -> axum::response::Response {
    match r {
        Ok(s) => (StatusCode::OK, Json(s)).into_response(),
        Err(e) => {
            tracing::warn!(error = %e, "getting-started state failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    }
}

/// `GET /api/getting-started`
pub async fn state_handler(State(state): State<AppState>, _user: AuthUser) -> impl IntoResponse {
    match compute(state.db.pool()).await {
        Ok(s) => (StatusCode::OK, Json(s)).into_response(),
        Err(e) => {
            tracing::warn!(error = %e, "getting-started state failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct SkipRequest {
    pub step: String,
    #[serde(default = "default_true")]
    pub skipped: bool,
}

fn default_true() -> bool {
    true
}

/// `POST /api/getting-started/skip` — `{step, skipped?}`; answers with the
/// new state so the client has nothing to re-fetch.
pub async fn skip_handler(
    State(state): State<AppState>,
    _user: AuthUser,
    Json(req): Json<SkipRequest>,
) -> impl IntoResponse {
    let pool = state.db.pool();
    if let Err(e) = set_skipped(pool, &req.step, req.skipped).await {
        let code = match e {
            Error::InvalidInput(_) => StatusCode::BAD_REQUEST,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        return (code, Json(serde_json::json!({ "error": e.to_string() }))).into_response();
    }
    answer(compute(pool).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four statuses (connect_ai, introductions, connect_world, interview);
    /// `timeline` takes the interview's status.
    fn state(statuses: [StepStatus; 4], ai: bool, _door_used: bool) -> GettingStartedState {
        let [ai_s, intro, world, interview] = statuses;
        let steps = STEP_IDS
            .iter()
            .zip([ai_s, intro, world, interview, interview])
            .map(|(id, status)| Step {
                id,
                title: title(id),
                status,
                via: None,
                detail: None,
                connected: None,
                sources: None,
                underway: false,
                acknowledged: false,
            })
            .collect::<Vec<_>>();
        GettingStartedState {
            ai_connected: ai,
            graduated: steps.iter().all(|s| s.status != StepStatus::Open),
            steps,
            first_day: None,
            interview_started_at: None,
        }
    }

    #[test]
    fn graduation_counts_skips_as_settled() {
        use StepStatus::*;
        assert!(state([Done, Skipped, Done, Skipped], true, false).graduated);
        assert!(!state([Done, Open, Done, Skipped], true, false).graduated);
    }

    /// A name can arrive without anyone being asked — signing in to a
    /// subscription fills `full_name` from the account — so the account's
    /// name must not settle introductions. Only the name the person gave to be
    /// called by does, and the birth date is no longer part of it (it moved to
    /// the timeline step).
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn only_the_preferred_name_settles_introductions(pool: PgPool) -> sqlx::Result<()> {
        std::env::remove_var("VIRTUES_DEV_SKIP_SETUP");
        sqlx::query("INSERT INTO app_user_profile DEFAULT VALUES")
            .execute(&pool)
            .await
            // absent-ok: the migrations may already seed the one profile row.
            .ok();

        // As a sign-in leaves it: a name from the account, nothing else.
        sqlx::query("UPDATE app_user_profile SET full_name = 'Nick Ari'")
            .execute(&pool)
            .await?;
        let s = compute(&pool).await.unwrap();
        assert_eq!(
            s.step("introductions").unwrap().status,
            StepStatus::Open,
            "a name from the account is not an introduction"
        );

        // A birth date does not settle it either; it belongs to the timeline.
        sqlx::query("UPDATE app_user_profile SET birth_date = DATE '1990-01-01'")
            .execute(&pool)
            .await?;
        let s = compute(&pool).await.unwrap();
        assert_eq!(s.step("introductions").unwrap().status, StepStatus::Open);

        sqlx::query("UPDATE app_user_profile SET preferred_name = 'Nick'")
            .execute(&pool)
            .await?;
        let s = compute(&pool).await.unwrap();
        assert_eq!(s.step("introductions").unwrap().status, StepStatus::Done);
        Ok(())
    }

    /// One credential used to close the step on its own, so someone who
    /// meant to add three had the walk move on after the first. The person
    /// says when they are finished; the button is what says it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn integrations_close_when_the_person_says_so(pool: PgPool) -> sqlx::Result<()> {
        std::env::remove_var("VIRTUES_DEV_SKIP_SETUP");
        sqlx::query("INSERT INTO app_user_profile DEFAULT VALUES")
            .execute(&pool)
            .await
            // absent-ok: the migrations may already seed the one profile row.
            .ok();

        // Nothing connected, nothing said: open.
        let s = compute(&pool).await.unwrap();
        assert_eq!(s.step("connect_world").unwrap().status, StepStatus::Open);

        // Something flowing, still adding: STILL OPEN. This is the case the
        // old rule got wrong.
        sqlx::query(
            // `secrets_ciphertext` is NOT NULL — a credential without secrets
            // is not one. The bytes are nonsense; nothing on this path reads them.
            "INSERT INTO credentials (id, key, name, status, secrets_ciphertext) \
             VALUES ('cred_test_one', 'google', 'Google account', 'active', 'x')",
        )
        .execute(&pool)
        .await?;
        let s = compute(&pool).await.unwrap();
        assert_eq!(
            s.step("connect_world").unwrap().status,
            StepStatus::Open,
            "one integration is not a decision to stop"
        );
        assert_eq!(s.step("connect_world").unwrap().connected, Some(1));

        // Continue pressed: done.
        set_skipped(&pool, "connect_world", true).await.unwrap();
        let s = compute(&pool).await.unwrap();
        assert_eq!(s.step("connect_world").unwrap().status, StepStatus::Done);
        Ok(())
    }

    /// Drawing chapters settles the timeline and leaves the interview open:
    /// they are two steps, and only the document settles the interview.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn drawn_chapters_settle_the_timeline_not_the_interview(
        pool: PgPool,
    ) -> sqlx::Result<()> {
        std::env::remove_var("VIRTUES_DEV_SKIP_SETUP");
        sqlx::query("INSERT INTO app_user_profile DEFAULT VALUES")
            .execute(&pool)
            .await
            // absent-ok: the migrations may already seed the one profile row.
            .ok();

        let s = compute(&pool).await.unwrap();
        assert_eq!(s.step("timeline").unwrap().status, StepStatus::Open);
        assert_eq!(s.step("interview").unwrap().status, StepStatus::Open);

        sqlx::query(
            "INSERT INTO wiki_chapters (id, title, started_at) \
             VALUES ('chapter_test', 'Childhood', '1990-01-01')",
        )
        .execute(&pool)
        .await?;
        let s = compute(&pool).await.unwrap();
        assert_eq!(s.step("timeline").unwrap().status, StepStatus::Done);
        assert_eq!(s.step("interview").unwrap().status, StepStatus::Open);
        assert!(!s.interview_underway(), "a drawn timeline is not an interview in progress");
        Ok(())
    }

    /// An account service that can't be asked is not a paid account. Counted
    /// as one, a free account moved past Setup's AI step during an outage and
    /// every wallet call after it was refused.
    #[test]
    fn an_unchecked_account_is_not_connected() {
        let r = connect_ai_reading(true, false, Some(Payment::Unknown), false);
        assert!(!r.connected);
        assert_eq!(r.via, Some("unchecked"));
        assert_eq!(r.detail.as_deref(), Some(UNCHECKED_DETAIL));

        let paid = connect_ai_reading(true, false, Some(Payment::Paid), false);
        assert!(paid.connected);
        assert_eq!((paid.via, paid.detail), (Some("subscription"), None));

        let free = connect_ai_reading(true, false, Some(Payment::Free), false);
        assert!(!free.connected);
        assert_eq!(free.via, Some("linked"));

        // Their own AI answers whatever atlas says.
        let byo = connect_ai_reading(true, false, Some(Payment::Unknown), true);
        assert!(byo.connected);
        assert_eq!((byo.via, byo.detail), (Some("byo"), None));

        // The dev skip counts the link without asking.
        assert!(connect_ai_reading(true, true, None, false).connected);
        assert!(!connect_ai_reading(false, false, None, false).connected);
        assert_eq!(connect_ai_reading(true, false, Some(Payment::DeadKey), false).via, None);
    }

    #[test]
    fn step_ids_are_the_five() {
        assert!(is_step("connect_ai"));
        assert!(is_step("timeline"));
        assert!(is_step("interview"));
        assert!(!is_step("further"));
        assert!(!is_step("first_day"));
    }

    /// A fresh box: no key, no BYO, no name, nothing flowing, no document.
    /// Everything open, and nothing locked.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn fresh_box_has_everything_open(pool: PgPool) -> sqlx::Result<()> {
        // The dev skip would mark the account done and defeat the test.
        std::env::remove_var("VIRTUES_DEV_SKIP_SETUP");
        sqlx::query("INSERT INTO app_user_profile DEFAULT VALUES")
            .execute(&pool)
            .await
            // absent-ok: the migrations may already seed the one profile row.
            .ok();
        let s = compute(&pool).await.expect("compute on a fresh box");
        assert!(!s.ai_connected);
        assert!(!s.graduated);
        assert!(s.steps.iter().all(|st| st.status == StepStatus::Open));
        assert_eq!(s.steps.iter().map(|st| st.id).collect::<Vec<_>>(), STEP_IDS);

        set_skipped(&pool, "connect_ai", true).await.unwrap();
        let s = compute(&pool).await.unwrap();
        assert!(!s.ai_connected, "skipping does not connect anything");
        assert_eq!(s.step("connect_ai").unwrap().status, StepStatus::Skipped);
        Ok(())
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn skip_is_the_only_stored_state(pool: PgPool) -> sqlx::Result<()> {
        sqlx::query("INSERT INTO app_user_profile DEFAULT VALUES")
            .execute(&pool)
            .await
            // absent-ok: the migrations may already seed the one profile row.
            .ok();
        set_skipped(&pool, "introductions", true).await.unwrap();
        set_skipped(&pool, "introductions", true).await.unwrap();
        let d: Vec<String> =
            sqlx::query_scalar("SELECT getting_started_dismissed FROM app_user_profile LIMIT 1")
                .fetch_one(&pool)
                .await?;
        assert_eq!(d, vec!["introductions".to_string()], "idempotent, no duplicates");
        set_skipped(&pool, "introductions", false).await.unwrap();
        let d: Vec<String> =
            sqlx::query_scalar("SELECT getting_started_dismissed FROM app_user_profile LIMIT 1")
                .fetch_one(&pool)
                .await?;
        assert!(d.is_empty());
        assert!(set_skipped(&pool, "further", true).await.is_err(), "dead ids are refused");
        Ok(())
    }

    /// A person who connects only their devices (a Mac, an iPhone) and
    /// presses Continue is done, and the settled line names the devices. The
    /// devices step used to read a `credentials.device_id` that never existed
    /// and a `sources` table that doesn't either, so this read "skipped" and
    /// named nothing on every box.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn devices_alone_close_the_step_and_are_named(pool: PgPool) -> sqlx::Result<()> {
        std::env::remove_var("VIRTUES_DEV_SKIP_SETUP");
        sqlx::query("INSERT INTO app_user_profile DEFAULT VALUES")
            .execute(&pool)
            .await
            // absent-ok: the migrations may already seed the one profile row.
            .ok();
        sqlx::query(
            "INSERT INTO app_device (id, user_id, kind, label, source_id) \
             VALUES ('dev_phone', $1, 'mobile_app', 'Nick''s iPhone', 'ios')",
        )
        .bind(crate::middleware::http::OWNER_USER_ID)
        .execute(&pool)
        .await?;
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, agent, device_id) \
             VALUES ('phone', 'phone', 'user', 'x', 'dev_phone')",
        )
        .execute(&pool)
        .await?;
        let run = crate::scheduler::skills::create_run(&pool, Some("phone"), "webhook")
            .await
            .unwrap();
        // As ingest completes: success, the count only in the summary.
        crate::scheduler::skills::complete_run(&pool, &run.id, "success", 0, None, Some("locations: 12/12"))
            .await
            .unwrap();

        set_skipped(&pool, "connect_world", true).await.unwrap();
        let s = compute(&pool).await.unwrap();
        let step = s.step("connect_world").unwrap();
        assert_eq!(step.status, StepStatus::Done, "devices sending + Continue is done");
        assert_eq!(step.sources.as_deref(), Some(&["your iPhone".to_string()][..]));
        Ok(())
    }
}
