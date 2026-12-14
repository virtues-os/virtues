//! What the wiki maintainer is handed to write an entity's FIRST article: a
//! person, place or organization page with no article yet.
//!
//! A first article is written only because someone asked: the Write button
//! on the subject's page records a request (`wiki_maintainer::
//! request_first_article`) and starts the `wiki-maintainer` skill. The
//! skill's subprocess takes the request and hands the agent phase this
//! dossier, and the agent writes the article through `revise_article`, the
//! same door every revision goes through, with the same link checks. Which
//! subjects get a first article without anyone asking is a later step of
//! `agents/plan/wiki-maintainer-plan.md` (section 4).
//!
//! It is an *article*, not a summary: it summarizes nothing, because the thing
//! it would summarize (the records) is rendered directly beneath it on the
//! page. It is the prose the page is written in.
//!
//! The dossier holds the subject's own fields, the span and rhythm of its
//! record, the subjects and days it may link, and the record sampled across
//! the whole span. A first article comes with maintenance on (`auto`): an
//! article worth writing is worth keeping true, and the colophon on the
//! article says so, with the switch that turns it off.

use sqlx::PgPool;

use crate::error::{Error, Result};

/// Most recent records shown to the model.
const DOSSIER_RECORDS: usize = 40;

/// Dossier size, in characters. The records fill whatever the rest leaves.
const MAX_TOTAL_CHARS: usize = 14000;

/// The leading lines whose total, newlines included, fits in `room` characters.
fn lines_that_fit(lines: &[String], room: usize) -> Vec<String> {
    let mut used = 0;
    lines
        .iter()
        .take_while(|l| {
            used += l.chars().count() + 1;
            used <= room
        })
        .cloned()
        .collect()
}
/// One entity: its id and which table it lives in.
#[derive(Debug, Clone)]
struct DueEntity {
    id: String,
    kind: String, // 'person' | 'place' | 'organization'
}

/// The dossier for one entity's first article, as the skill hands it over.
pub async fn dossier(pool: &PgPool, subject_type: &str, subject_id: &str) -> Result<String> {
    if !matches!(subject_type, "person" | "place" | "organization") {
        return Err(Error::InvalidInput(format!("Not an entity: {subject_type}")));
    }
    let entity = DueEntity { id: subject_id.to_string(), kind: subject_type.to_string() };
    build_dossier(pool, &entity).await
}

/// Assemble everything the writer reads: header facts, the record sampled
/// across its span, and the subjects and narrated days it may link.
///
/// It deliberately reads NO never-written column. `seen_count`, `first_seen`,
/// `last_seen`, `article` and `wiki_people.notes` have no writer anywhere, so
/// every one of them either fed the model a zero or fed it nothing — and
/// "Interactions on record: 0" was reaching the prompt for entities with
/// thousands of refs. The span comes from `wiki_refs` itself (`arc`).
async fn build_dossier(pool: &PgPool, entity: &DueEntity) -> Result<String> {
    use sqlx::Row;

    let mut p = String::new();

    // ── Header facts + previous edition, per kind ──
    let (name, facts): (String, String) = match entity.kind.as_str() {
        "person" => {
            let row = sqlx::query(
                "SELECT name, relationship_category, bond, is_animal \
                 FROM wiki_people WHERE id = $1",
            )
            .bind(&entity.id)
            .fetch_one(pool)
            .await
            .map_err(|e| Error::Database(format!("Failed to load person: {}", e)))?;
            let name: String = row.get("name");
            let mut f = String::new();
            // Marked on the person's page; the brief says how an animal's
            // article differs.
            if row.get::<bool, _>("is_animal") {
                f.push_str("- An animal, not a person\n");
            }
            if let Some(v) = row.get::<Option<String>, _>("relationship_category") {
                f.push_str(&format!("- Relationship: {}\n", v));
            }
            // The owner's own sentence about what this person is to them. It
            // outranks everything the records suggest, so it leads.
            if let Some(v) = row.get::<Option<String>, _>("bond") {
                f.push_str(&format!("- In your own words: \"{}\"\n", v.trim()));
            }
            (name, f)
        }
        "place" => {
            let row = sqlx::query(
                "SELECT name, category, address FROM wiki_places WHERE id = $1",
            )
            .bind(&entity.id)
            .fetch_one(pool)
            .await
            .map_err(|e| Error::Database(format!("Failed to load place: {}", e)))?;
            let name: String = row.get("name");
            let mut f = String::new();
            if let Ok(Some(v)) = row.try_get::<Option<String>, _>("category") {
                f.push_str(&format!("- Category: {}\n", v));
            }
            if let Ok(Some(v)) = row.try_get::<Option<String>, _>("address") {
                f.push_str(&format!("- Address: {}\n", v));
            }
            (name, f)
        }
        _ => {
            let row = sqlx::query(
                "SELECT name, organization_type, relationship_type, role_title \
                 FROM wiki_orgs WHERE id = $1",
            )
            .bind(&entity.id)
            .fetch_one(pool)
            .await
            .map_err(|e| Error::Database(format!("Failed to load org: {}", e)))?;
            let name: String = row.get("name");
            let mut f = String::new();
            if let Ok(Some(v)) = row.try_get::<Option<String>, _>("organization_type") {
                f.push_str(&format!("- Type: {}\n", v));
            }
            if let Ok(Some(v)) = row.try_get::<Option<String>, _>("relationship_type") {
                f.push_str(&format!("- Relationship: {}\n", v));
            }
            if let Ok(Some(v)) = row.try_get::<Option<String>, _>("role_title") {
                f.push_str(&format!("- Owner's role: {}\n", v));
            }
            (name, f)
        }
    };

    // No count of records here or anywhere in the dossier. Handed one, the
    // model led nearly every person article on a real box with it ("your most
    // constant correspondent, N records"): volume is not who someone is,
    // and the span and rhythm below carry the shape without a total to quote.
    p.push_str(&format!("The article is about: {} ({})\n", name, entity.kind));
    if !facts.is_empty() {
        p.push_str(&format!("\n## Structured facts\n{}", facts));
    }
    p.push_str(&arc(pool, &entity.id).await?);

    // ── Link allowlist: co-occurring entities + narrated days ──
    let mut links: Vec<String> = Vec::new();
    let co: Vec<(String, String)> = sqlx::query_as(
        r#"
        SELECT DISTINCT er2.entity_type, er2.entity_id
        FROM wiki_refs er1
        JOIN wiki_refs er2
          ON er1.source_table = er2.source_table AND er1.source_id = er2.source_id
        WHERE er1.entity_id = $1 AND er2.entity_id <> $1
          AND er1.role IS DISTINCT FROM 'about' AND er2.role IS DISTINCT FROM 'about'
        LIMIT 12
        "#,
    )
    .bind(&entity.id)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to read co-occurring subjects: {e}")))?;
    for (etype, eid) in &co {
        let (route, name_sql) = match etype.as_str() {
            "person" => ("person", "SELECT name FROM wiki_people WHERE id = $1"),
            "place" => ("place", "SELECT name FROM wiki_places WHERE id = $1"),
            "organization" => ("org", "SELECT name FROM wiki_orgs WHERE id = $1"),
            _ => continue,
        };
        let name = sqlx::query_scalar::<_, String>(name_sql)
            .bind(eid)
            .fetch_optional(pool)
            .await
            .map_err(|e| Error::Database(format!("Failed to read a linked subject's name: {e}")))?;
        if let Some(n) = name {
            links.push(format!("- [{}](/{}/{})", n, route, eid));
        }
    }
    // The day's LEDE, not its `epigraph`: that column is NULL on every row of
    // every box, because the narrate prompt forbids the model to write one.
    // Six narrated days were being offered to the editor as bare dates.
    let days: Vec<(chrono::NaiveDate, Option<String>)> = sqlx::query_as(&format!(
        r#"
        SELECT DISTINCT d.date, {lede} AS lede
        FROM wiki_days d
        JOIN wiki_day_prose dp ON dp.day_id = d.id AND dp.prose IS NOT NULL
        JOIN wiki_refs er ON date(er.occurred_at) = d.date
        WHERE er.entity_id = $1 AND er.role IS DISTINCT FROM 'about'
        ORDER BY d.date DESC
        LIMIT 6
        "#,
        lede = crate::api::wiki_maintainer::lede_sql("dp.prose")
    ))
    .bind(&entity.id)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to read the subject's days: {e}")))?;
    for (date, lede) in &days {
        let label = date.format("%B %-d, %Y");
        match lede {
            Some(e) => links.push(format!(
                "- [{}](/day/day_{}) — narrated day: \"{}\"",
                label,
                date.format("%Y-%m-%d"),
                cap(e, 200)
            )),
            None => links.push(format!("- [{}](/day/day_{})", label, date.format("%Y-%m-%d"))),
        }
    }
    if !links.is_empty() {
        p.push_str(&format!(
            "\n## Entities you may link (copy the exact markdown link)\n{}\n",
            links.join("\n")
        ));
    }

    // ── The record, sampled across the whole span ──
    // Not the most recent N. For someone who was central and then wasn't, the
    // newest records are the last two days of it, and an article drawn from
    // those described a relationship that ended long ago as ongoing. So: how
    // it began, evenly spaced moments through the middle, and how it stands.
    let total = super::wiki::get_entity_records_page(pool, &entity.id, 0, 1, "", &[], true)
        .await?
        .total;
    if total > 0 {
        // Records come last and take what room is left, split across the three
        // parts in whole lines, so the facts and the link list are never what
        // gets cut.
        let room = MAX_TOTAL_CHARS.saturating_sub(p.chars().count() + 300);
        let mut section = String::from("\n## The record, sampled across the span\n");
        for (heading, sample) in sample_offsets(total, DOSSIER_RECORDS as i64) {
            let mut lines = Vec::new();
            for (offset, limit) in sample {
                let page = super::wiki::get_entity_records_page(pool, &entity.id, offset, limit, "", &[], false)
                .await?;
                lines.extend(page.items.iter().map(record_line));
            }
            let lines = lines_that_fit(&lines, room / 3);
            if !lines.is_empty() {
                section.push_str(&format!("\n### {heading}\n{}\n", lines.join("\n")));
            }
        }
        p.push_str(&section);
    }

    Ok(p)
}

fn record_line(r: &super::wiki::EntityRecord) -> String {
    let role = r.role.as_deref().map(|x| format!(" [{}]", x)).unwrap_or_default();
    let preview = r
        .preview
        .as_deref()
        .map(|x| format!(" — {}", cap(x, 160)))
        .unwrap_or_default();
    format!(
        "- {} {}{}: {}{}",
        r.timestamp.format("%Y-%m-%d"),
        r.source_type,
        role,
        cap(&r.label, 120),
        preview
    )
}

/// Which records to show, oldest-first offsets as `(offset, limit)` runs,
/// grouped as the beginning, the middle and the latest. `n` is the budget.
/// A record set that fits whole is shown whole, under one heading.
fn sample_offsets(total: i64, n: i64) -> Vec<(&'static str, Vec<(i64, i64)>)> {
    if total <= n {
        return vec![("All of it, oldest first", vec![(0, total)])];
    }
    let edge = n / 4;
    let first = (0, edge);
    let last = (total - edge, edge);
    // Short runs, evenly spaced, so a moment keeps its neighbours: one line of
    // a conversation is rarely legible alone.
    let run = 3;
    let runs = (n - 2 * edge) / run;
    let span = total - 2 * edge;
    let middle = (0..runs)
        .map(|i| (edge + span * (2 * i + 1) / (2 * runs) - run / 2, run))
        .collect();
    vec![
        ("How it began", vec![first]),
        ("Through the middle", middle),
        ("The latest", vec![last]),
    ]
}

/// The subject's arc in dates: first and last appearance, how long ago the
/// last one was, the rhythm by month or year, and the longest silence.
///
/// These are facts about the subject, not about the evidence: "you first
/// wrote to each other in November 2024 and stopped in April 2025" is the
/// spine of an article about a person, and without it the model cannot tell
/// a relationship that ended from one that is going on now.
///
/// The span, the silence and the rhythm count records with the subject, so
/// a conversation your server linked as being about them is left out.
async fn arc(pool: &PgPool, entity_id: &str) -> Result<String> {
    let (first, last): (Option<chrono::NaiveDate>, Option<chrono::NaiveDate>) = sqlx::query_as(
        "SELECT min(occurred_at)::date, max(occurred_at)::date \
         FROM wiki_refs WHERE entity_id = $1 AND role IS DISTINCT FROM 'about'",
    )
    .bind(entity_id)
    .fetch_one(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to read the subject's span: {e}")))?;
    // No dated refs: nothing to say about an arc, and saying nothing is right.
    let (Some(first), Some(last)) = (first, last) else {
        return Ok(String::new());
    };
    let today = chrono::Utc::now().date_naive();
    let mut s = format!(
        "\n## The span\n- First on record: {}\n- Last on record: {} ({} days before today, {})\n",
        first.format("%B %-d, %Y"),
        last.format("%B %-d, %Y"),
        (today - last).num_days(),
        today.format("%B %-d, %Y"),
    );

    // A silence is counted in days the record has anything else on it, so a
    // stretch when nothing was being recorded at all (a lost phone, an import
    // that starts late) is not read as a silence with every person at once.
    let gap: Option<(chrono::NaiveDate, chrono::NaiveDate, i64)> = sqlx::query_as(
        "WITH a AS (SELECT d, row_number() OVER (ORDER BY d) AS n \
                    FROM (SELECT DISTINCT occurred_at::date AS d FROM wiki_refs \
                          WHERE occurred_at IS NOT NULL) x), \
              p AS (SELECT DISTINCT occurred_at::date AS d FROM wiki_refs \
                    WHERE entity_id = $1 AND occurred_at IS NOT NULL AND role IS DISTINCT FROM 'about'), \
              g AS (SELECT p.d, lead(p.d) OVER (ORDER BY p.d) AS nd, \
                           lead(a.n) OVER (ORDER BY p.d) - a.n - 1 AS quiet \
                    FROM p JOIN a USING (d)) \
         SELECT d, nd, quiet FROM g WHERE nd IS NOT NULL ORDER BY quiet DESC LIMIT 1",
    )
    .bind(entity_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to read the subject's longest silence: {e}")))?;
    if let Some((a, b, quiet)) = gap {
        if quiet > 30 {
            s.push_str(&format!(
                "- Longest silence: {} to {}, {} days on which the record has other activity\n",
                a.format("%B %-d, %Y"),
                b.format("%B %-d, %Y"),
                quiet
            ));
        }
    }

    // By month across three years or less, by year beyond: the rhythm has to
    // fit on a line or two to be read at all.
    let unit = if (last - first).num_days() <= 3 * 366 { "month" } else { "year" };
    let fmt = if unit == "month" { "YYYY-MM" } else { "YYYY" };
    let rhythm: Vec<(String, i64)> = sqlx::query_as(&format!(
        "SELECT to_char(date_trunc('{unit}', occurred_at), '{fmt}'), count(*) \
         FROM wiki_refs WHERE entity_id = $1 AND occurred_at IS NOT NULL AND role IS DISTINCT FROM 'about' \
         GROUP BY 1 ORDER BY 1"
    ))
    .bind(entity_id)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to read the subject's rhythm: {e}")))?;
    if rhythm.len() > 1 {
        let cells: Vec<String> = rhythm.iter().map(|(k, n)| format!("{k}: {n}")).collect();
        s.push_str(&format!("- Records by {unit}: {}\n", cells.join(", ")));
    }
    Ok(s)
}

fn cap(s: &str, n: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= n {
        return t.to_string();
    }
    let mut out: String = t.chars().take(n).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {

    #[test]
    fn records_fit_by_whole_lines_whatever_their_characters() {
        let lines: Vec<String> = (0..50)
            .map(|i| format!("- 2026-03-0{} message — “déjà vu” at the café ☕ {i}", i % 9))
            .collect();
        let kept = super::lines_that_fit(&lines, 300);
        let used: usize = kept.iter().map(|l| l.chars().count() + 1).sum();
        assert!(!kept.is_empty() && used <= 300, "{used}");
        assert_eq!(kept[..], lines[..kept.len()], "newest first, in order, unbroken");
        assert!(super::lines_that_fit(&lines, 0).is_empty());
    }
    use super::*;

    #[test]
    fn a_long_record_is_sampled_from_both_ends_and_between() {
        let parts = sample_offsets(7710, 40);
        let heads: Vec<_> = parts.iter().map(|(h, _)| *h).collect();
        assert_eq!(heads, ["How it began", "Through the middle", "The latest"]);
        assert_eq!(parts[0].1, [(0, 10)], "the first records");
        assert_eq!(parts[2].1, [(7700, 10)], "the last records");
        let middle = &parts[1].1;
        assert_eq!(middle.len(), 6);
        for w in middle.windows(2) {
            assert!(w[0].0 + w[0].1 <= w[1].0, "runs overlap: {middle:?}");
        }
        assert!(middle.iter().all(|(o, l)| *o >= 10 && o + l <= 7700), "{middle:?}");
    }

    #[test]
    fn a_short_record_is_shown_whole() {
        assert_eq!(sample_offsets(12, 40), [("All of it, oldest first", vec![(0, 12)])]);
    }

    #[test]
    fn cap_appends_ellipsis() {
        assert_eq!(cap("abcdef", 3), "abc…");
        assert_eq!(cap("abc", 3), "abc");
    }

    /// THE TEST THAT WOULD HAVE CAUGHT THIS. The header queries here are raw
    /// `sqlx::query`, so a renamed column breaks at runtime, not build time —
    /// which is how a phantom `ref_count` (renamed to `seen_count` in 0002)
    /// silently killed person and place article generation while org survived.
    /// This runs all three header paths against the real migration-built
    /// schema; a future rename fails here instead of on a fielded box.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn dossier_header_sql_matches_schema(pool: sqlx::PgPool) {
        // Something else on record Jan 7 to Mar 31 (85 days); nothing at all
        // from April to June, which must not count as silence.
        sqlx::query(
            "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, occurred_at) \
             SELECT 'filler_' || d::date, 'person', 'person_filler', 'data_test', 'f' || d::date, d \
             FROM generate_series('2024-01-07'::date, '2024-03-31'::date, '1 day') d",
        )
        .execute(&pool)
        .await
        .unwrap();
        for (table, id, kind) in [
            ("wiki_people", "person_t1", "person"),
            ("wiki_places", "place_t1", "place"),
            ("wiki_orgs", "org_t1", "organization"),
        ] {
            sqlx::query(&format!(
                "INSERT INTO {table} (id, name) VALUES ($1, 'Dossier Subject')"
            ))
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
            for (n, at) in [(1, "2024-01-05"), (2, "2024-01-06"), (3, "2024-06-30")] {
                sqlx::query(
                    "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, occurred_at) \
                     VALUES ($1, $2, $3, 'data_test', $1, $4::date)",
                )
                .bind(format!("{id}_ref{n}"))
                .bind(kind)
                .bind(id)
                .bind(at)
                .execute(&pool)
                .await
                .unwrap();
            }

            let entity = DueEntity { id: id.to_string(), kind: kind.to_string() };
            let dossier = build_dossier(&pool, &entity)
                .await
                .unwrap_or_else(|e| panic!("{kind} dossier failed against live schema: {e}"));
            assert!(dossier.contains("Dossier Subject"), "{kind} dossier missing subject name");
            assert!(dossier.contains("First on record: January 5, 2024"), "{kind} span: {dossier}");
            assert!(dossier.contains("85 days on which the record has other activity"), "{kind} gap: {dossier}");
            assert!(dossier.contains("2024-01: 2, 2024-06: 1"), "{kind} rhythm: {dossier}");
        }
    }
}
