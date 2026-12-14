//! Box-local per-call AI cost log (`app_ai_calls`).
//!
//! Nothing in here is reported anywhere. (This line used to open "Virtues
//! collects no central telemetry", which was a claim about the whole product
//! made from inside one module, and it was not true: a crash beacon posts an
//! exit status and a journal tail to atlas by default — see `cli/diag.rs`.
//! That is the only egress, it carries none of this table, and a module
//! header is the wrong place to characterize the product anyway.)
//!
//! The cloud wallet (virtues-api ledger)
//! is the authoritative money truth, but it has no per-call breakdown the user
//! can see on their own box. This module records one row per paid AI call with
//! the AUTHORITATIVE `usage.cost` the gateway returns — never re-estimated — so
//! the Usage tab can show "where did my money go" and the Telemetry tab can show
//! the AI-call log.
//!
//! METADATA ONLY: feature bucket, model, token counts, cost. Never prompt or
//! response content. No egress — this table lives only on the user's box.

use serde::Serialize;
use sqlx::PgPool;
use virtues_registry::models::ModelSlot;

/// One paid AI call to record. Cost is micros-USD from the gateway `usage.cost`.
#[derive(Debug, Clone, Default)]
pub struct AiCall {
    /// Coarse bucket: chat | deep_research | transcription |
    /// compaction | day_summary | … (the calling feature, or the client's
    /// purpose tag for callers that don't set one).
    pub feature: String,
    pub model: String,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub reasoning_tokens: i64,
    /// Micros-USD from the gateway's `usage.cost`. **Meaningful only when
    /// `route == "wallet"`.** No upstream but our own gateway reports a price,
    /// so a BYO row lands at 0, and 0 there means unknown — never free.
    pub cost_micros: i64,
    /// Which purse paid: `wallet`, `byo` or `chatgpt_plan`. See [`Route`].
    pub route: Route,
    /// The role the call was made for. The caller's own slot when it has
    /// one, else [`slot_of`] the model it asked for. `None` is unknown.
    pub slot: Option<ModelSlot>,
    /// The chat the call was made for. A request's cost is the sum over its
    /// work chat. `None` for a temporary chat, which leaves no trace.
    pub chat_id: Option<String>,
    pub skill_run_id: Option<String>,
}

/// Which purse paid for a call.
///
/// The distinction exists because cost is only knowable on one side of it.
/// Summing `cost_micros` across both would report BYO traffic as free spending
/// on the wallet, which is the specific lie this column prevents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    /// Through virtues-api. `usage.cost` is authoritative.
    #[default]
    Wallet,
    /// Direct to the user's own endpoint. Tokens are known; cost is not.
    Byo,
    /// To the person's ChatGPT plan (`api::chatgpt_plan`). Tokens are known;
    /// cost is not, since the plan reports none and bills its own limits.
    ChatgptPlan,
}

impl Route {
    pub fn as_str(self) -> &'static str {
        match self {
            Route::Wallet => "wallet",
            Route::Byo => "byo",
            Route::ChatgptPlan => "chatgpt_plan",
        }
    }
}

/// A summary row for the Usage tab — spend grouped by feature or model.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct AiSpendBucket {
    pub label: String,
    pub calls: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    /// Wallet spend only. BYO calls contribute tokens to this bucket but never
    /// money, because their price is unknown to us — see [`Route`].
    pub cost_micros: i64,
    /// How many of `calls` went out off the wallet: on the user's own key or
    /// their ChatGPT plan. When this equals `calls`, `cost_micros` is 0
    /// because we cannot know it, and the UI must say so rather than render
    /// "$0.00".
    pub byo_calls: i64,
}

/// Insert one call row. Best-effort: a logging failure must never break the
/// user-facing request, so callers log-and-continue on error.
pub async fn record_ai_call(pool: &PgPool, call: &AiCall) -> Result<(), sqlx::Error> {
    let id = format!("aic_{}", uuid::Uuid::new_v4());
    sqlx::query(
        r#"
        INSERT INTO app_ai_calls
            (id, feature, model, prompt_tokens, completion_tokens,
             reasoning_tokens, cost_micros, route, chat_id, skill_run_id,
             model_slot)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
        "#,
    )
    .bind(id)
    .bind(&call.feature)
    .bind(&call.model)
    .bind(call.prompt_tokens)
    .bind(call.completion_tokens)
    .bind(call.reasoning_tokens)
    .bind(call.cost_micros)
    .bind(call.route.as_str())
    .bind(&call.chat_id)
    .bind(&call.skill_run_id)
    .bind(call.slot.map(|slot| slot.as_str()))
    .execute(pool)
    .await?;

    // The same call, on the log side. The row is the ledger a person reads
    // back in the Usage tab; this line is what lets the *other* half of a
    // question be answered — a chat turn that spent oddly, or a skill run
    // that burned its budget, is now one filter away from the lines that
    // produced it, because the enclosing span already carries `run_id` or
    // `chat_id`/`turn_id`.
    //
    // At `debug`: a busy box makes many of these, and the row is already the
    // durable record. This is here to be turned on while chasing something.
    tracing::debug!(
        kind = "ai.call",
        feature = %call.feature,
        model = %call.model,
        prompt_tokens = call.prompt_tokens,
        completion_tokens = call.completion_tokens,
        reasoning_tokens = call.reasoning_tokens,
        cost_micros = call.cost_micros,
        route = call.route.as_str(),
        "ai call recorded"
    );
    Ok(())
}

/// The role a call asking for `model` was made for: the slot whose model in
/// use (the owner's pin, else the default) is `model`.
///
/// `None` when no slot uses the model, when more than one does, or when the
/// owner's pins cannot be read. One model can fill several slots, and then
/// the model does not say which one asked. A caller that knows its slot
/// passes it and does not ask here.
pub async fn slot_of(pool: &PgPool, model: &str) -> Option<ModelSlot> {
    let profile = match crate::api::assistant_profile::get_assistant_profile(pool).await {
        Ok(profile) => profile,
        Err(e) => {
            tracing::warn!(error = %e, "could not read the model pins; recording this call with no role");
            return None;
        }
    };
    let in_use = |slot: ModelSlot| {
        let pin = match slot {
            ModelSlot::Lite => profile.lite_model_id.as_deref(),
            ModelSlot::Standard => profile.standard_model_id.as_deref(),
            ModelSlot::Deep => profile.deep_model_id.as_deref(),
            ModelSlot::Image => profile.image_model_id.as_deref(),
            _ => None,
        };
        match pin.filter(|id| !id.trim().is_empty()) {
            Some(id) => id == model,
            None => crate::api::model_catalog::model_for_slot(slot) == model,
        }
    };
    let mut using = ModelSlot::all().into_iter().filter(|slot| in_use(*slot));
    match (using.next(), using.next()) {
        (Some(slot), None) => Some(slot),
        _ => None,
    }
}

/// Spend grouped by feature since `month_start` (a SQL timestamp boundary),
/// highest cost first. Drives the Usage tab breakdown.
///
/// Every `SUM` here (and in the readers below) is cast `::bigint`. Postgres
/// widens `SUM(bigint)` to `NUMERIC`, and sqlx refuses to decode `NUMERIC` as
/// `i64` — so without the cast the query parses, runs, and then fails at the
/// first row, which is what put "mismatched types … INT8 is not compatible
/// with SQL type NUMERIC" on the Billing page. `COUNT(*)` is already bigint.
/// An empty table does not dodge it: the aggregate's type is fixed at plan
/// time, so `COALESCE(SUM(…), 0)` over zero rows is still `NUMERIC`.
pub async fn spend_by_feature(
    pool: &PgPool,
    since: chrono::DateTime<chrono::Utc>,
) -> Result<Vec<AiSpendBucket>, sqlx::Error> {
    sqlx::query_as::<_, AiSpendBucket>(
        r#"
        SELECT COALESCE(feature, 'other') AS label,
               COUNT(*)                    AS calls,
               COALESCE(SUM(prompt_tokens), 0)::bigint     AS prompt_tokens,
               COALESCE(SUM(completion_tokens), 0)::bigint AS completion_tokens,
               -- Wallet rows only. Summing BYO cost would report someone
               -- else's bill as Virtues spend, at a value we invented.
               COALESCE(SUM(cost_micros) FILTER (WHERE route = 'wallet'), 0)::bigint AS cost_micros,
               COUNT(*) FILTER (WHERE route <> 'wallet')                     AS byo_calls
        FROM app_ai_calls
        WHERE created_at >= $1
        GROUP BY COALESCE(feature, 'other')
        ORDER BY cost_micros DESC
        "#,
    )
    .bind(since)
    .fetch_all(pool)
    .await
}

/// One day of wallet spend, for the Billing chart. Days with no calls are
/// absent — the caller fills the run so the chart has a bar slot per day.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct DaySpend {
    pub day: chrono::NaiveDate,
    pub calls: i64,
    pub cost_micros: i64,
}

/// Wallet spend per UTC day since `since`. BYO calls count toward `calls`
/// and never toward `cost_micros`, for the reason `AiSpendBucket` gives.
pub async fn spend_by_day(
    pool: &PgPool,
    since: chrono::DateTime<chrono::Utc>,
) -> Result<Vec<DaySpend>, sqlx::Error> {
    sqlx::query_as::<_, DaySpend>(
        r#"
        SELECT (created_at AT TIME ZONE 'UTC')::date AS day,
               COUNT(*) AS calls,
               COALESCE(SUM(cost_micros) FILTER (WHERE route = 'wallet'), 0)::bigint AS cost_micros
        FROM app_ai_calls
        WHERE created_at >= $1
        GROUP BY 1
        ORDER BY 1
        "#,
    )
    .bind(since)
    .fetch_all(pool)
    .await
}

/// Wallet spend in a half-open window — used for "this month against last
/// month by the same date", which is the only comparison that is fair on
/// the 4th.
pub async fn wallet_spend_between(
    pool: &PgPool,
    from: chrono::DateTime<chrono::Utc>,
    to: chrono::DateTime<chrono::Utc>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar::<_, i64>(
        "SELECT COALESCE(SUM(cost_micros) FILTER (WHERE route = 'wallet'), 0)::bigint
           FROM app_ai_calls WHERE created_at >= $1 AND created_at < $2",
    )
    .bind(from)
    .bind(to)
    .fetch_one(pool)
    .await
}

/// Spend grouped by model since `since`, highest cost first.
pub async fn spend_by_model(
    pool: &PgPool,
    since: chrono::DateTime<chrono::Utc>,
) -> Result<Vec<AiSpendBucket>, sqlx::Error> {
    sqlx::query_as::<_, AiSpendBucket>(
        r#"
        SELECT COALESCE(model, 'unknown') AS label,
               COUNT(*)                    AS calls,
               COALESCE(SUM(prompt_tokens), 0)::bigint     AS prompt_tokens,
               COALESCE(SUM(completion_tokens), 0)::bigint AS completion_tokens,
               -- Wallet rows only. Summing BYO cost would report someone
               -- else's bill as Virtues spend, at a value we invented.
               COALESCE(SUM(cost_micros) FILTER (WHERE route = 'wallet'), 0)::bigint AS cost_micros,
               COUNT(*) FILTER (WHERE route <> 'wallet')                     AS byo_calls
        FROM app_ai_calls
        WHERE created_at >= $1
        GROUP BY COALESCE(model, 'unknown')
        ORDER BY cost_micros DESC
        "#,
    )
    .bind(since)
    .fetch_all(pool)
    .await
}

/// How many calls one model answered for one role.
#[derive(Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct RoleCalls {
    pub model: String,
    /// A [`ModelSlot`] name. `None` for calls recorded with no role.
    pub slot: Option<String>,
    pub calls: i64,
}

/// Calls since `since`, counted per model and role. The Data dashboard sums
/// these by role for a role's count, and by model where two roles share one.
pub async fn calls_by_role(
    pool: &PgPool,
    since: chrono::DateTime<chrono::Utc>,
) -> Result<Vec<RoleCalls>, sqlx::Error> {
    sqlx::query_as::<_, RoleCalls>(
        r#"
        SELECT COALESCE(model, 'unknown') AS model,
               model_slot                 AS slot,
               COUNT(*)                   AS calls
        FROM app_ai_calls
        WHERE created_at >= $1
        GROUP BY 1, 2
        ORDER BY 1, 2
        "#,
    )
    .bind(since)
    .fetch_all(pool)
    .await
}

/// Recent individual calls (for the Usage page's AI-call log).
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct AiCallRow {
    /// Stable row id, so the grid can key on it. Two calls in the same
    /// millisecond to the same model are distinct rows, and keying a paged
    /// grid on a timestamp makes them collide.
    pub id: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub feature: Option<String>,
    pub model: Option<String>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub reasoning_tokens: i64,
    pub cost_micros: i64,
    /// `wallet` | `byo` | `chatgpt_plan`. Off the wallet `cost_micros` is
    /// 0-as-unknown, and the grid shows the token counts instead of a price.
    pub route: String,
}

/// Query for one page of the call log.
#[derive(Debug, serde::Deserialize)]
pub struct AiCallsQuery {
    #[serde(default)]
    pub offset: i64,
    #[serde(default = "default_calls_limit")]
    pub limit: i64,
    /// Matched against feature and model.
    #[serde(default)]
    pub search: Option<String>,
    /// `asc` sorts oldest-first; anything else is newest-first.
    #[serde(default)]
    pub dir: Option<String>,
}

fn default_calls_limit() -> i64 {
    50
}

/// One page of the call log, plus the total the query matches.
#[derive(Debug, Serialize)]
pub struct AiCallPage {
    pub items: Vec<AiCallRow>,
    pub total: i64,
}

/// One page of calls, newest first by default.
///
/// Paged rather than a fixed `LIMIT 100`: the log is the only window onto a
/// runaway (a skill burning the wallet in a loop writes thousands of rows in
/// an hour), and a page that silently stops at 100 hides exactly the case it
/// exists to catch — while shipping every row to the browser would be worse.
pub async fn list_calls(pool: &PgPool, q: AiCallsQuery) -> Result<AiCallPage, sqlx::Error> {
    let limit = q.limit.clamp(1, 200);
    let offset = q.offset.max(0);
    // `%` and `_` are LIKE wildcards, not text — escape them so a search for
    // "gpt_4" doesn't match everything.
    let pattern = q
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            format!(
                "%{}%",
                crate::database::like_escaped(s)
            )
        });
    let ascending = q.dir.as_deref() == Some("asc");

    let where_sql = "WHERE ($1::text IS NULL
                            OR feature ILIKE $1 ESCAPE '\\'
                            OR model ILIKE $1 ESCAPE '\\')";

    let total: (i64,) =
        sqlx::query_as(&format!("SELECT COUNT(*) FROM app_ai_calls {where_sql}"))
            .bind(&pattern)
            .fetch_one(pool)
            .await?;

    let items = sqlx::query_as::<_, AiCallRow>(&format!(
        "SELECT id, created_at, feature, model, prompt_tokens, completion_tokens,
                reasoning_tokens, cost_micros, route
           FROM app_ai_calls
           {where_sql}
          ORDER BY created_at {}, id
          LIMIT $2 OFFSET $3",
        if ascending { "ASC" } else { "DESC" }
    ))
    .bind(&pattern)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    Ok(AiCallPage {
        items,
        total: total.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every reader decodes on an empty table and on a populated one.
    ///
    /// This is the test that would have caught the Billing page error:
    /// `SUM(bigint)` is `NUMERIC` in Postgres, sqlx will not decode that as
    /// `i64`, and the failure only shows at row-decode time — `cargo check`
    /// is blind to it because `sqlx::query_as` is untyped. The empty case is
    /// included on purpose: the aggregate's type is fixed at plan time, so a
    /// box with no calls yet fails in exactly the same way.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn spend_readers_decode_sums_as_i64(pool: PgPool) {
        let since = chrono::Utc::now() - chrono::Duration::days(30);

        assert!(spend_by_feature(&pool, since).await.unwrap().is_empty());
        assert!(spend_by_model(&pool, since).await.unwrap().is_empty());
        assert!(spend_by_day(&pool, since).await.unwrap().is_empty());
        assert_eq!(
            wallet_spend_between(&pool, since, chrono::Utc::now()).await.unwrap(),
            0
        );

        record_ai_call(
            &pool,
            &AiCall {
                feature: "chat".into(),
                model: "m1".into(),
                prompt_tokens: 1_000,
                completion_tokens: 200,
                reasoning_tokens: 0,
                cost_micros: 5_000,
                route: Route::Wallet,
                slot: Some(ModelSlot::Standard),
                chat_id: None,
                skill_run_id: None,
            },
        )
        .await
        .unwrap();
        record_ai_call(
            &pool,
            &AiCall {
                feature: "chat".into(),
                model: "m1".into(),
                prompt_tokens: 3_000,
                completion_tokens: 400,
                reasoning_tokens: 0,
                // A BYO row: its tokens count, its price does not.
                cost_micros: 0,
                route: Route::Byo,
                slot: None,
                chat_id: None,
                skill_run_id: None,
            },
        )
        .await
        .unwrap();

        let by_feature = spend_by_feature(&pool, since).await.unwrap();
        assert_eq!(by_feature.len(), 1);
        let b = &by_feature[0];
        assert_eq!((b.label.as_str(), b.calls, b.byo_calls), ("chat", 2, 1));
        assert_eq!((b.prompt_tokens, b.completion_tokens), (4_000, 600));
        assert_eq!(b.cost_micros, 5_000);

        let by_model = spend_by_model(&pool, since).await.unwrap();
        assert_eq!(by_model.len(), 1);
        assert_eq!(by_model[0].label, "m1");
        assert_eq!(by_model[0].prompt_tokens, 4_000);

        let by_day = spend_by_day(&pool, since).await.unwrap();
        assert_eq!(by_day.len(), 1);
        assert_eq!((by_day[0].calls, by_day[0].cost_micros), (2, 5_000));

        let to = chrono::Utc::now() + chrono::Duration::minutes(1);
        assert_eq!(wallet_spend_between(&pool, since, to).await.unwrap(), 5_000);
    }

    /// Calls are counted per model and role, with a row of their own for
    /// calls that carry no role, and nothing from before the window.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn calls_are_counted_per_model_and_role(pool: PgPool) {
        let since = chrono::Utc::now() - chrono::Duration::days(1);
        assert!(calls_by_role(&pool, since).await.unwrap().is_empty());

        let call = |model: &str, slot| AiCall { feature: "chat".into(), model: model.into(), slot, ..Default::default() };
        for c in [
            call("m1", Some(ModelSlot::Standard)),
            call("m1", Some(ModelSlot::Standard)),
            call("m1", Some(ModelSlot::Lite)),
            call("m1", None),
            call("plan-model", Some(ModelSlot::Standard)),
        ] {
            record_ai_call(&pool, &c).await.unwrap();
        }
        sqlx::query(
            "INSERT INTO app_ai_calls (id, feature, model, model_slot, created_at) \
             VALUES ('aic_old', 'chat', 'm1', 'standard', now() - interval '3 days')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let row = |model: &str, slot: Option<&str>, calls| RoleCalls {
            model: model.into(),
            slot: slot.map(str::to_string),
            calls,
        };
        assert_eq!(
            calls_by_role(&pool, since).await.unwrap(),
            vec![
                row("m1", Some("lite"), 1),
                row("m1", Some("standard"), 2),
                row("m1", None, 1),
                row("plan-model", Some("standard"), 1),
            ]
        );
    }

    /// A model's role is the one slot using it: the owner's pin when a slot
    /// has one, else the slot's default. A model two slots use, or none, has
    /// no role to name.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_models_role_is_the_one_slot_using_it(pool: PgPool) {
        use crate::api::model_catalog::model_for_slot;
        let standard = model_for_slot(ModelSlot::Standard);
        let lite = model_for_slot(ModelSlot::Lite);
        assert_eq!(slot_of(&pool, &standard).await, Some(ModelSlot::Standard));
        assert_eq!(slot_of(&pool, "example/in-no-slot").await, None);

        // Chat pinned to its own model: the pin has the role, and the
        // default it replaced has none.
        sqlx::query("UPDATE app_assistant_profile SET standard_model_id = 'example/pinned'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(slot_of(&pool, "example/pinned").await, Some(ModelSlot::Standard));
        assert_eq!(slot_of(&pool, &standard).await, None);

        // Chat pinned to the model the background role uses: two slots on
        // one model.
        sqlx::query("UPDATE app_assistant_profile SET standard_model_id = $1")
            .bind(&lite)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(slot_of(&pool, &lite).await, None);
    }
}
