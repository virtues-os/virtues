//! User profile API
//!
//! This module provides functions for managing the user's biographical profile.
//! The profile is a singleton table containing non-ephemeral metadata about the user.

use crate::error::{Error, Result};
use crate::storage::models::{SidebarDoors, UserProfile};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

/// Request to update user profile
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UpdateProfileRequest {
    // Identity
    pub full_name: Option<String>,
    pub preferred_name: Option<String>,
    /// Parsed by serde from `"YYYY-MM-DD"` (what an HTML date input submits);
    /// bound as a real DATE — a String bind fails Postgres's type check.
    /// Doubly optional: absent leaves it, `null` clears it.
    #[serde(default, deserialize_with = "crate::api::assistant_profile::double_option")]
    pub birth_date: Option<Option<chrono::NaiveDate>>,
    // Physical/Biometric
    pub height_cm: Option<f64>,
    pub weight_kg: Option<f64>,
    pub ethnicity: Option<String>,
    // Work/Occupation
    pub occupation: Option<String>,
    pub employer: Option<String>,
    // Home
    pub home_place_id: Option<String>,
    /// The city they named as home (Setup's "Where's home?").
    pub home_city: Option<String>,
    /// "This person is me" — points at a `wiki_people` row (0080).
    pub self_person_id: Option<String>,
    // Onboarding - single status field
    pub onboarding_status: Option<String>,
    // Preferences
    pub theme: Option<String>,
    /// Timezone of the box's physical home location (IANA). See agents/record/timezone-model.md.
    pub home_timezone: Option<String>,
    /// 'us' or 'metric'. Anything else is refused.
    pub units: Option<String>,
    /// Days to keep audio recordings (30, 90, 365), or `null` for forever.
    #[serde(default, deserialize_with = "crate::api::assistant_profile::double_option")]
    pub keep_recordings_days: Option<Option<i32>>,
    /// What brings them to Virtues: one of `StartWith`'s ids, or `null` to clear it.
    #[serde(default, deserialize_with = "crate::api::assistant_profile::double_option")]
    pub start_with: Option<Option<String>>,
    /// Getting-started sections dismissed from Home. The full array each time —
    /// the client owns the merge, the box just remembers it.
    pub getting_started_dismissed: Option<Vec<String>>,
    /// The sidebar's door order and hidden doors. The whole value each time.
    pub sidebar_doors: Option<SidebarDoors>,
}

/// A door id is a short slug, and there are a handful of doors; anything
/// else is not an arrangement of them.
const MAX_DOORS: usize = 32;

fn check_sidebar_doors(doors: &SidebarDoors) -> Result<()> {
    let ok = |ids: &[String]| {
        ids.len() <= MAX_DOORS
            && ids.iter().all(|id| {
                !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_lowercase() || c == '-')
            })
    };
    if ok(&doors.order) && ok(&doors.hidden) {
        Ok(())
    } else {
        Err(Error::InvalidInput("sidebar_doors holds door ids: short lowercase slugs".into()))
    }
}

/// Get the user's profile (singleton row)
///
/// This will always return a profile, as the migration creates an empty row by default.
pub async fn get_profile(db: &PgPool) -> Result<UserProfile> {
    let profile = sqlx::query_as::<_, UserProfile>(
        r#"
        SELECT *
        FROM app_user_profile
        LIMIT 1
        "#,
    )
    .fetch_one(db)
    .await
    .map_err(|e| Error::Database(format!("Failed to fetch user profile: {}", e)))?;

    Ok(profile)
}

/// The units the owner reads in, set in Settings · Profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Units {
    Us,
    Metric,
}

impl Units {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "us" => Some(Self::Us),
            "metric" => Some(Self::Metric),
            _ => None,
        }
    }

    /// The sentence that tells a writing model which units to use.
    pub fn instruction(self) -> &'static str {
        match self {
            Self::Us => "Write measurements in US units: miles and feet, pounds, and degrees Fahrenheit.",
            Self::Metric => "Write measurements in metric units: kilometres and metres, kilograms, and degrees Celsius.",
        }
    }
}

/// What brings the owner to Virtues: Setup's Welcome question, "What brings
/// you here?". They pick one of five answers there and can change or clear it
/// in Settings · Profile. The app also uses it to order Meet yourself.
///
/// It is not in the assistant's prompt. It is one answer from Setup, and a
/// sentence in every prompt would steer replies long after it stopped being
/// true, and send the answer with every request. For the same reason it is not in `settings_draft::FIELDS` or
/// `settings_changes::PROFILE_FIELDS`: the Settings search agent sends the
/// Lite model every listed value and the last four weeks of changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartWith {
    Insights,
    Days,
    Projects,
    Numbers,
    Ownership,
}

impl StartWith {
    pub const ALL: [Self; 5] = [Self::Insights, Self::Days, Self::Projects, Self::Numbers, Self::Ownership];

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.as_str() == s)
    }

    /// An answer as an app sends it: `Some(answer)` to store, where `None`
    /// clears it, or `None` when it is no answer at all. Apps built before
    /// the Welcome question (the Mac app's own copy up to mac-v1.0.33) still
    /// send the old five ids, with the names on the You step, so refusing
    /// one would refuse the names too. Each maps the way migration 0107
    /// mapped stored answers.
    pub fn from_sent(s: &str) -> Option<Option<Self>> {
        match s {
            "patterns" => Some(Some(Self::Numbers)),
            "memory" | "habit" => Some(None),
            _ => Self::parse(s).map(Some),
        }
    }

    /// The id stored in `app_user_profile.start_with` and sent to the
    /// account service.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Insights => "insights",
            Self::Days => "days",
            Self::Projects => "threads",
            Self::Numbers => "numbers",
            Self::Ownership => "ownership",
        }
    }
}

/// The owner's units. A value the column's check would refuse reads as US.
pub async fn get_units(db: &PgPool) -> Result<Units> {
    let profile = get_profile(db).await?;
    // absent-ok: the column is NOT NULL with a check, so only 'us' or 'metric' arrive.
    Ok(Units::parse(&profile.units).unwrap_or(Units::Us))
}

/// A text value to store: trimmed, and NULL when nothing is left.
fn cleared(v: &str) -> Option<&str> {
    let v = v.trim();
    (!v.is_empty()).then_some(v)
}

/// Update the user's profile
///
/// Only updates fields that are present in the request (not None). The text
/// fields Settings edits (names, work, employer, time zone) take an empty
/// string as "clear it" and store NULL, the way `home_city` does; birth date
/// takes `null`. Returns the updated profile.

pub async fn update_profile(db: &PgPool, request: UpdateProfileRequest) -> Result<UserProfile> {
    // Build dynamic UPDATE with positional pg placeholders ($1, $2, …).
    let mut set_clauses: Vec<String> = Vec::new();
    let mut next = 1usize;
    let push = |col: &str, set_clauses: &mut Vec<String>, next: &mut usize| {
        set_clauses.push(format!("{} = ${}", col, *next));
        *next += 1;
    };

    if request.full_name.is_some()             { push("full_name", &mut set_clauses, &mut next); }
    if request.preferred_name.is_some()        { push("preferred_name", &mut set_clauses, &mut next); }
    if request.birth_date.is_some()            { push("birth_date", &mut set_clauses, &mut next); }
    if request.height_cm.is_some()             { push("height_cm", &mut set_clauses, &mut next); }
    if request.weight_kg.is_some()             { push("weight_kg", &mut set_clauses, &mut next); }
    if request.ethnicity.is_some()             { push("ethnicity", &mut set_clauses, &mut next); }
    if request.occupation.is_some()            { push("occupation", &mut set_clauses, &mut next); }
    if request.employer.is_some()              { push("employer", &mut set_clauses, &mut next); }
    if request.home_place_id.is_some()         { push("home_place_id", &mut set_clauses, &mut next); }
    if request.home_city.is_some()             { push("home_city", &mut set_clauses, &mut next); }
    if request.self_person_id.is_some()        { push("self_person_id", &mut set_clauses, &mut next); }
    if request.onboarding_status.is_some()     { push("onboarding_status", &mut set_clauses, &mut next); }
    if request.theme.is_some()                 { push("theme", &mut set_clauses, &mut next); }
    if request.home_timezone.is_some()         { push("home_timezone", &mut set_clauses, &mut next); }
    if let Some(ref units) = request.units {
        if Units::parse(units).is_none() {
            return Err(Error::InvalidInput("Units are 'us' or 'metric'.".into()));
        }
        push("units", &mut set_clauses, &mut next);
    }
    if let Some(days) = request.keep_recordings_days {
        if days.is_some_and(|d| !crate::api::recordings::CHOICES.contains(&d)) {
            return Err(Error::InvalidInput("Recordings are kept forever, or for 30, 90 or 365 days.".into()));
        }
        push("keep_recordings_days", &mut set_clauses, &mut next);
    }
    let start_with: Option<Option<&'static str>> = match request.start_with.as_ref() {
        None => None,
        Some(None) => Some(None),
        Some(Some(sent)) => match StartWith::from_sent(sent) {
            Some(answer) => Some(answer.map(StartWith::as_str)),
            None => {
                let ids: Vec<&str> = StartWith::ALL.iter().map(|v| v.as_str()).collect();
                return Err(Error::InvalidInput(format!("What brings you here is one of: {}.", ids.join(", "))));
            }
        },
    };
    if start_with.is_some() {
        push("start_with", &mut set_clauses, &mut next);
    }
    if request.getting_started_dismissed.is_some() { push("getting_started_dismissed", &mut set_clauses, &mut next); }
    if let Some(ref doors) = request.sidebar_doors {
        check_sidebar_doors(doors)?;
        push("sidebar_doors", &mut set_clauses, &mut next);
    }

    if set_clauses.is_empty() {
        // No updates requested, just return current profile
        return get_profile(db).await;
    }

    // Always update updated_at
    set_clauses.push("updated_at = now()".to_string());

    let query = format!(
        "UPDATE app_user_profile SET {} WHERE id = '00000000-0000-0000-0000-000000000001'",
        set_clauses.join(", ")
    );

    // Build the query with bindings
    let mut query_builder = sqlx::query(&query);

    // Bind in the same order as set_clauses
    if let Some(ref v) = request.full_name {
        query_builder = query_builder.bind(cleared(v));
    }
    if let Some(ref v) = request.preferred_name {
        query_builder = query_builder.bind(cleared(v));
    }
    if let Some(v) = request.birth_date {
        query_builder = query_builder.bind(v);
    }
    if let Some(v) = request.height_cm {
        query_builder = query_builder.bind(v);
    }
    if let Some(v) = request.weight_kg {
        query_builder = query_builder.bind(v);
    }
    if let Some(ref v) = request.ethnicity {
        query_builder = query_builder.bind(v);
    }
    if let Some(ref v) = request.occupation {
        query_builder = query_builder.bind(cleared(v));
    }
    if let Some(ref v) = request.employer {
        query_builder = query_builder.bind(cleared(v));
    }
    if let Some(ref v) = request.home_place_id {
        query_builder = query_builder.bind(v);
    }
    if let Some(ref v) = request.home_city {
        // An empty city clears it: NULL, not "".
        let v = v.trim();
        query_builder = query_builder.bind((!v.is_empty()).then_some(v));
    }
    if let Some(ref v) = request.self_person_id {
        query_builder = query_builder.bind(v);
    }
    if let Some(ref v) = request.onboarding_status {
        query_builder = query_builder.bind(v);
    }
    if let Some(ref v) = request.theme {
        query_builder = query_builder.bind(v);
    }
    if let Some(ref v) = request.home_timezone {
        query_builder = query_builder.bind(cleared(v));
    }
    if let Some(ref v) = request.units {
        query_builder = query_builder.bind(v);
    }
    if let Some(v) = request.keep_recordings_days {
        query_builder = query_builder.bind(v);
    }
    if let Some(v) = start_with {
        query_builder = query_builder.bind(v);
    }
    if let Some(ref v) = request.getting_started_dismissed {
        query_builder = query_builder.bind(v);
    }
    if let Some(ref v) = request.sidebar_doors {
        query_builder = query_builder.bind(sqlx::types::Json(v.clone()));
    }

    query_builder
        .execute(db)
        .await
        .map_err(|e| Error::Database(format!("Failed to update user profile: {}", e)))?;

    // The account service keeps a copy of this one answer while the server
    // is linked to an account. Every save goes through here (Settings, a
    // drafted change, an undo), so this is the one place that passes it on.
    if request.start_with.is_some() {
        tokio::spawn(crate::virtues_api::start_with::send_if_linked(db.clone()));
    }

    // Return updated profile
    get_profile(db).await
}

/// Helper to get the user's display name for system prompts
///
/// Returns preferred_name if set, otherwise full_name, otherwise "the user"
pub async fn get_display_name(db: &PgPool) -> Result<String> {
    let profile = get_profile(db).await?;

    Ok(profile
        .preferred_name
        .or(profile.full_name)
        .unwrap_or_else(|| "the user".to_string()))
}

/// Get the box's home timezone (IANA), if set. Pure read — no side effects.
///
/// `home_timezone` is the timezone of the box's physical location — a stable
/// anchor + fallback floor, NOT the owner's current location. The per-day
/// "where the owner was" timezone lives on `wiki_days.start_timezone`.
/// See agents/record/timezone-model.md.
///
/// Returns `None` until [`ensure_home_timezone`] has seeded it (run once at
/// startup); callers fall back to UTC at the boundary in the meantime.
pub async fn get_timezone(db: &PgPool) -> Result<Option<String>> {
    let profile = get_profile(db).await?;
    Ok(profile.home_timezone)
}

/// "Wednesday, September 17, 2025 at 6:31 PM PDT" — now, where the person is.
///
/// The interactive chat prompt has always used the person's timezone; the
/// skill and worker prompts each formatted `Utc::now()` and appended "UTC",
/// so a worker asked about "yesterday" after 5pm Pacific computed tomorrow's
/// date. One helper, so the three cannot drift again.
pub async fn local_datetime_line(db: &PgPool) -> String {
    let now = chrono::Utc::now();
    match get_timezone(db).await.ok().flatten().and_then(|tz| tz.parse::<chrono_tz::Tz>().ok()) {
        Some(tz) => now.with_timezone(&tz).format("%A, %B %-d, %Y at %-I:%M %p %Z").to_string(),
        None => now.format("%A, %B %-d, %Y at %-I:%M %p UTC").to_string(),
    }
}

/// Seed `home_timezone` from the box's own system clock if it has never been set.
/// Idempotent — a no-op once a value exists. Call once at server startup, before
/// the scheduler resolves cron timezones.
///
/// For a self-hosted appliance configured at home, the system clock IS the home
/// tz. (Cloud/datacenter boxes read "UTC", the honest fallback until the owner
/// sets it explicitly during onboarding / device pairing.)
pub async fn ensure_home_timezone(db: &PgPool) -> Result<()> {
    if get_profile(db).await?.home_timezone.is_some() {
        return Ok(());
    }
    if let Some(sys_tz) = crate::timezone::system_timezone() {
        update_profile(
            db,
            UpdateProfileRequest {
                home_timezone: Some(sys_tz),
                ..Default::default()
            },
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn units_default_to_us_take_metric_and_refuse_anything_else(pool: PgPool) {
        assert_eq!(get_units(&pool).await.unwrap(), Units::Us);
        update_profile(&pool, UpdateProfileRequest { units: Some("metric".into()), ..Default::default() }).await.unwrap();
        assert_eq!(get_units(&pool).await.unwrap(), Units::Metric);
        let refused = update_profile(&pool, UpdateProfileRequest { units: Some("imperial".into()), ..Default::default() }).await;
        assert!(refused.is_err());
        assert_eq!(get_units(&pool).await.unwrap(), Units::Metric);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_cleared_text_field_is_stored_as_nothing(pool: PgPool) {
        update_profile(&pool, UpdateProfileRequest { employer: Some("Northwind".into()), ..Default::default() }).await.unwrap();
        let p = update_profile(&pool, UpdateProfileRequest { employer: Some("  ".into()), ..Default::default() }).await.unwrap();
        assert_eq!(p.employer, None);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_sidebar_doors_round_trip_and_junk_is_refused(pool: PgPool) {
        assert_eq!(get_profile(&pool).await.unwrap().sidebar_doors, None, "shipped arrangement");
        let doors = SidebarDoors {
            order: vec!["wiki".into(), "new-chat".into(), "pages".into()],
            hidden: vec!["sites".into()],
        };
        let updated = update_profile(
            &pool,
            UpdateProfileRequest { sidebar_doors: Some(doors.clone()), ..Default::default() },
        )
        .await
        .expect("update the doors");
        assert_eq!(updated.sidebar_doors.map(|d| d.0), Some(doors));

        let junk = SidebarDoors { order: vec!["<script>".into()], hidden: vec![] };
        let refused = update_profile(&pool, UpdateProfileRequest { sidebar_doors: Some(junk), ..Default::default() }).await;
        assert!(matches!(refused, Err(Error::InvalidInput(_))), "{refused:?}");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn birth_date_round_trips_as_a_real_date(pool: PgPool) {
        // The column is a Postgres `date`. As Option<String> this round-trip
        // failed on BOTH legs — the bind was rejected at prepare (text vs date)
        // and, had a value ever landed, `SELECT *` failed to decode it, 500ing
        // every GET /profile on the box. NaiveDate is the type the column is.
        let d = chrono::NaiveDate::from_ymd_opt(1990, 1, 15).unwrap();
        let updated = update_profile(
            &pool,
            UpdateProfileRequest { birth_date: Some(Some(d)), ..Default::default() },
        )
        .await
        .expect("update with a birth date");
        assert_eq!(updated.birth_date, Some(d));

        let fetched = get_profile(&pool).await.expect("get after set");
        assert_eq!(fetched.birth_date, Some(d));
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn home_city_is_kept_and_tells_the_assistant_where_home_is(pool: PgPool) {
        // Setup always sent the city; with no field for it the update
        // dropped it silently and the assistant's home line stayed empty.
        let updated = update_profile(
            &pool,
            UpdateProfileRequest {
                home_city: Some(" Lisbon ".into()),
                ..Default::default()
            },
        )
        .await
        .expect("update with a home city");
        assert_eq!(updated.home_city.as_deref(), Some("Lisbon"));

        let block = crate::api::circumstances::build_circumstances(&pool, None, chrono::Utc::now())
            .await
            .expect("circumstances render");
        assert!(block.contains("They are: home is Lisbon."), "{block}");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn what_brings_them_is_kept_cleared_and_kept_out_of_the_prompt(pool: PgPool) {
        assert_eq!(get_profile(&pool).await.unwrap().start_with, None, "nothing said yet");
        let circumstances = || async {
            crate::api::circumstances::build_circumstances(&pool, None, chrono::Utc::now())
                .await
                .expect("circumstances render")
        };
        let set = |v: Option<&str>| UpdateProfileRequest {
            start_with: Some(v.map(str::to_string)),
            ..Default::default()
        };
        let updated = update_profile(&pool, set(Some("numbers"))).await.expect("choose numbers");
        assert_eq!(updated.start_with.as_deref(), Some("numbers"));
        assert!(!circumstances().await.contains("numbers"), "the answer stays out of the prompt");

        // An answer outside the five is refused and the stored one stays.
        let refused = update_profile(&pool, set(Some("streaks"))).await;
        assert!(matches!(refused, Err(Error::InvalidInput(_))), "{refused:?}");
        assert_eq!(get_profile(&pool).await.unwrap().start_with.as_deref(), Some("numbers"));

        // An older app's answers map the way the migration mapped stored ones.
        let mapped = update_profile(&pool, set(Some("patterns"))).await.expect("an old id is taken");
        assert_eq!(mapped.start_with.as_deref(), Some("numbers"));
        let gone = update_profile(&pool, set(Some("habit"))).await.expect("an old id with no match is taken");
        assert_eq!(gone.start_with, None);

        // `null` clears it.
        let cleared = update_profile(&pool, set(None)).await.expect("clear it");
        assert_eq!(cleared.start_with, None);

        // An update that leaves the field out does not touch it.
        update_profile(&pool, set(Some("days"))).await.expect("choose days");
        let other = UpdateProfileRequest { home_city: Some("Lisbon".into()), ..Default::default() };
        assert_eq!(update_profile(&pool, other).await.unwrap().start_with.as_deref(), Some("days"));
    }

    #[test]
    fn every_start_with_id_is_one_the_column_accepts() {
        // The migration's CHECK lists the same five ids.
        let ids: Vec<&str> = StartWith::ALL.iter().map(|v| v.as_str()).collect();
        assert_eq!(ids, ["insights", "days", "threads", "numbers", "ownership"]);
        for v in StartWith::ALL {
            assert_eq!(StartWith::parse(v.as_str()), Some(v));
        }
    }
}
