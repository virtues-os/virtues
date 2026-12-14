//! `add_note`: keep something the owner asked to have noted.
//!
//! **With no project named**, the note goes into the day's notes, the ones
//! "Write a note" on the day page writes (`wiki_notes` on the day). It is the
//! owner's note, in their words: a skill run heard them ask for it, so it is
//! stored as theirs and names the record it was said in.
//!
//! **With a project named**, it goes into that project's folder, on a page
//! called Notes. A project page has no list of notes (the project owner,
//! 2026-11-27: "no notes. just folder & chats"), so the notes are a page in
//! the folder like any other, one dated line per note with a link to the
//! record it was said in. The page is found by its name among the project's
//! pages and made on the first note; a page the owner renamed is theirs, and
//! the next note makes a new Notes page.
//!
//! The day is the one the words were said on: the source record's day in the
//! owner's zone, or today when there is no source.
//!
//! System-only: a skill that listens for spoken requests is given it
//! (`skills/spoken-requests`). Chat is not, so a typed "note that…" is
//! unchanged.

use serde_json::{json, Value};
use sqlx::PgPool;

use super::{PageEditorTool, ToolContext, ToolResult};
use crate::api::pages::{self, PageFormat};

pub const ADD_TOOL: &str = "add_note";

/// The name of the page in a project's folder that spoken notes are kept on.
const NOTES_PAGE: &str = "Notes";

/// The longest note taken. A spoken note is a sentence or two.
const MAX_CHARS: usize = 1_000;

pub async fn add(pool: &PgPool, editor: &PageEditorTool, args: &Value, context: &ToolContext) -> ToolResult {
    let Some(body) = args.get("body").and_then(Value::as_str).map(str::trim).filter(|b| !b.is_empty()) else {
        return ToolResult::error("Pass `body`: the note, in their words.");
    };
    if body.chars().count() > MAX_CHARS {
        return ToolResult::error(format!("A note is at most {MAX_CHARS} characters. Keep what they asked to have noted."));
    }
    let source = match args.get("source").and_then(Value::as_str) {
        Some(route) => match super::tasks::record_source(pool, route).await.and_then(|r| context.from_this_run(&r).map(|_| r)) {
            Ok(route) => Some(route),
            Err(e) => return ToolResult::error(e),
        },
        None => None,
    };

    let zone = match context.timezone.clone() {
        Some(zone) => zone,
        None => crate::timezone::home_timezone_or_utc(pool, chrono::Utc::now().date_naive()).await,
    };
    let said_at = match &source {
        Some(route) => match said_at(pool, route).await {
            Ok(at) => at,
            Err(e) => return ToolResult::error(e.to_string()),
        },
        None => None,
    };
    let zone: chrono_tz::Tz = zone.parse().unwrap_or(chrono_tz::UTC);
    let day = said_at.unwrap_or_else(chrono::Utc::now).with_timezone(&zone).date_naive();

    if let Some(project) = args.get("thread").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()) {
        let project_id = match open_project(pool, project).await {
            Ok(id) => id,
            Err(e) => return ToolResult::error(e),
        };
        return match project_note(pool, editor, context, &project_id, body, day, source.as_deref()).await {
            Ok(page_id) => ToolResult::success(json!({
                "note": { "thread": format!("/project/{project_id}"), "page": format!("/page/{page_id}"), "body": body }
            })),
            Err(e) => ToolResult::error(e),
        };
    }

    let made = async {
        let day_row = crate::api::wiki_days::get_or_create_day(pool, day).await?;
        // A run that failed after keeping this note is tried again, and the
        // second try reads the same record. The note it already kept stands.
        if let Some(route) = source.as_deref() {
            let kept: Vec<(i64, String)> = sqlx::query_as(
                "SELECT id, body FROM wiki_notes WHERE subject_type = 'day' AND subject_id = $1 AND source_refs ? $2",
            )
            .bind(&day_row.id)
            .bind(route)
            .fetch_all(pool)
            .await?;
            let folded = crate::api::suggestions::fold(body);
            if let Some((id, body)) = kept.into_iter().find(|(_, b)| crate::api::suggestions::fold(b) == folded) {
                return Ok(json!({ "note": { "id": id, "day": day.to_string(), "body": body }, "already_kept": true }));
            }
        }
        let note = crate::api::wiki_notes::create_note_from(pool, "day", &day_row.id, body, source.as_deref()).await?;
        Ok::<_, crate::error::Error>(json!({ "note": { "id": note.id, "day": day.to_string(), "body": note.body } }))
    };
    match made.await {
        Ok(result) => ToolResult::success(result),
        Err(e) => ToolResult::error(e.to_string()),
    }
}

/// The id of the open project a `/project/<id>` ref names.
async fn open_project(pool: &PgPool, project: &str) -> Result<String, String> {
    let bad = || format!("`{project}` is not a project. Pass `thread` as /project/<id>, from app_projects.");
    let id = match crate::api::refs::split_ref(project) {
        Some(("project", id)) => id.to_string(),
        _ => return Err(bad()),
    };
    let open: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM app_projects WHERE id = $1 AND deleted_at IS NULL)")
        .bind(&id)
        .fetch_one(pool)
        .await
        .map_err(|e| e.to_string())?;
    if open {
        Ok(id)
    } else {
        Err(format!("There is no project at `{project}`."))
    }
}

/// Add one dated line to the project's Notes page, making the page on the
/// project's first note. Returns the page's id.
async fn project_note(
    pool: &PgPool,
    editor: &PageEditorTool,
    context: &ToolContext,
    project_id: &str,
    body: &str,
    day: chrono::NaiveDate,
    source: Option<&str>,
) -> Result<String, String> {
    let date = day.format("%b %-d, %Y").to_string();
    let existing: Option<String> = sqlx::query_scalar(
        "SELECT p.id FROM app_project_items i JOIN app_pages p ON i.url = '/page/' || p.id \
          WHERE i.project_id = $1 AND p.deleted_at IS NULL AND lower(btrim(p.title)) = lower($2) \
          ORDER BY i.added_at LIMIT 1",
    )
    .bind(project_id)
    .bind(NOTES_PAGE)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?;

    let line = match source {
        Some(route) => format!("{date}: {body} ([recording]({route}))"),
        None => format!("{date}: {body}"),
    };
    let Some(page_id) = existing else {
        let made = pages::create_page(
            pool,
            pages::CreatePageRequest {
                title: NOTES_PAGE.into(),
                content: line,
                project_id: Some(project_id.to_string()),
                icon: None,
                icon_color: None,
                cover_url: None,
                tags: None,
                format: None,
            },
        )
        .await
        .map_err(|e| e.to_string())?;
        return Ok(made.id);
    };

    // A run that failed after writing this line is tried again. The line
    // names its recording, so a page that already holds the recording's link
    // and these words has it.
    if let Some(route) = source {
        let text = pages::get_page(pool, &page_id).await.map_err(|e| e.to_string())?.content;
        if text.contains(route) && (text.contains(body) || text.contains(&escape(body))) {
            return Ok(page_id);
        }
    }

    let edit = match pages::page_format(pool, &page_id).await.map_err(|e| e.to_string())? {
        PageFormat::Tree => {
            let link = source.map(|r| format!(" (<a href=\"{}\">recording</a>)", escape(r))).unwrap_or_default();
            json!({ "page_id": page_id, "ops": [{ "op": "append", "html": format!("<p>{}: {}{link}</p>", escape(&date), escape(body)) }] })
        }
        // A text page has no append. Its whole text is replaced with itself
        // and the new line.
        PageFormat::Markdown => {
            let text = pages::get_page(pool, &page_id).await.map_err(|e| e.to_string())?.content;
            json!({ "page_id": page_id, "find": "", "replace": format!("{}\n\n{line}\n", text.trim_end()) })
        }
    };
    match editor.edit_page(edit, context).await {
        Ok(result) if result.success => Ok(page_id),
        Ok(result) => Err(result.error.unwrap_or_else(|| "The note could not be added to the project's Notes page.".into())),
        Err(e) => Err(e.to_string()),
    }
}

/// Text as it goes into a page's html.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// When the record at `route` happened, if its table says.
pub(super) async fn said_at(pool: &PgPool, route: &str) -> crate::error::Result<Option<chrono::DateTime<chrono::Utc>>> {
    let Some(key) = crate::api::record_refs::record_table(route) else {
        return Ok(None);
    };
    let facts = crate::api::record_refs::record_facts(pool, std::slice::from_ref(&key)).await?;
    Ok(facts.get(&key).and_then(|f| f.at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::yjs::YjsState;
    use std::sync::Arc;

    fn editor(pool: &PgPool) -> PageEditorTool {
        PageEditorTool::new(Arc::new(pool.clone()), Some(YjsState::new(pool.clone())))
    }

    async fn notes(pool: &PgPool) -> Vec<(String, String, String, Value, String)> {
        sqlx::query_as(
            "SELECT d.date::text, n.body, n.author, n.source_refs, n.kind \
               FROM wiki_notes n JOIN wiki_days d ON d.id = n.subject_id \
              WHERE n.subject_type = 'day' ORDER BY n.id",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }

    /// A spoken note lands in the notes of the day it was said on, as the
    /// owner's, naming the recording. Every line is invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_note_goes_to_the_day_it_was_said_on(pool: PgPool) {
        // 03:30 UTC on the 4th is the evening of the 3rd in Chicago.
        sqlx::query(
            "INSERT INTO data_communication_transcription (id, text, started_at, source_stream_id, source_table, source_provider) \
             VALUES ('tr_1', 'Virtues, note that the spare key is in the blue drawer.', '2030-01-04T03:30:00Z', 'rec_1', \
                     'stream_ios_microphone', 'ios')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let ctx = ToolContext { timezone: Some("America/Chicago".into()), ..Default::default() };
        let source = "/record/communication_transcription/tr_1";
        let made = add(&pool, &editor(&pool), &json!({ "body": " The spare key is in the blue drawer. ", "source": source }), &ctx).await;
        assert!(made.success, "{:?}", made.error);
        assert_eq!(made.data["note"]["day"], "2030-01-03");

        assert_eq!(
            notes(&pool).await,
            [(
                "2030-01-03".to_string(),
                "The spare key is in the blue drawer.".to_string(),
                "human".to_string(),
                json!([source]),
                "memo".to_string()
            )]
        );

        // A second try at the run that heard it keeps no second note.
        let retried = add(&pool, &editor(&pool), &json!({ "body": "the spare key is in the blue drawer", "source": source }), &ctx).await;
        assert!(retried.success, "{:?}", retried.error);
        assert_eq!(retried.data["already_kept"], true);
        assert_eq!(notes(&pool).await.len(), 1);

        // Without a source it is today's note, with nothing to name.
        let today = add(&pool, &editor(&pool), &json!({ "body": "The gate code changed." }), &ctx).await;
        assert!(today.success, "{:?}", today.error);
        let all = notes(&pool).await;
        assert_eq!((all.len(), &all[1].3), (2, &json!([])));
    }

    /// A note for a project is a dated line on the Notes page in that
    /// project's folder. The page is made on the first note and added to
    /// after that; a page the owner renamed is left alone.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_note_for_a_project_goes_on_its_notes_page(pool: PgPool) {
        sqlx::query("INSERT INTO app_projects (id, name) VALUES ('nb_house', 'House')").execute(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO data_communication_transcription (id, text, started_at, source_stream_id, source_table, source_provider) \
             VALUES ('tr_1', 'Virtues, note for the house project that the boiler was serviced.', '2030-01-03T18:00:00Z', 'rec_1', \
                     'stream_ios_microphone', 'ios')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let ctx = ToolContext { timezone: Some("UTC".into()), ..Default::default() };
        let tool = editor(&pool);
        let source = "/record/communication_transcription/tr_1";
        let pages_in_project = || async {
            sqlx::query_as::<_, (String, String)>(
                "SELECT p.id, p.title FROM app_project_items i JOIN app_pages p ON i.url = '/page/' || p.id \
                  WHERE i.project_id = 'nb_house' ORDER BY i.added_at",
            )
            .fetch_all(&pool)
            .await
            .unwrap()
        };
        let text_of = |id: String| {
            let tool = &tool;
            async move {
                let read = tool.get_page_content(json!({ "page_id": id }), &ToolContext::default()).await.unwrap();
                read.data.to_string()
            }
        };

        let first = add(&pool, &tool, &json!({ "body": "The boiler was serviced.", "source": source, "thread": "/project/nb_house" }), &ctx).await;
        assert!(first.success, "{:?}", first.error);
        let pages = pages_in_project().await;
        assert_eq!(pages.iter().map(|p| p.1.as_str()).collect::<Vec<_>>(), ["Notes"]);
        assert_eq!(first.data["note"]["page"], format!("/page/{}", pages[0].0));
        let text = text_of(pages[0].0.clone()).await;
        assert!(text.contains("Jan 3, 2030: The boiler was serviced.") && text.contains(source), "{text}");

        let second = add(&pool, &tool, &json!({ "body": "The plumber's quote was 400.", "thread": "/project/nb_house" }), &ctx).await;
        assert!(second.success, "{:?}", second.error);
        assert_eq!(pages_in_project().await.len(), 1, "the same page");
        let text = text_of(pages[0].0.clone()).await;
        assert!(text.contains("The boiler was serviced.") && text.contains("The plumber's quote was 400."), "{text}");

        // A second try at the run that heard the first note writes no second
        // line for it.
        let retried = add(&pool, &tool, &json!({ "body": "The boiler was serviced.", "source": source, "thread": "/project/nb_house" }), &ctx).await;
        assert!(retried.success, "{:?}", retried.error);
        let text = text_of(pages[0].0.clone()).await;
        assert_eq!(text.matches("The boiler was serviced.").count(), 1, "{text}");

        // Nothing went to the day's notes.
        assert!(notes(&pool).await.is_empty());

        // A page the owner renamed is theirs; the next note makes a new one.
        sqlx::query("UPDATE app_pages SET title = 'House log' WHERE id = $1").bind(&pages[0].0).execute(&pool).await.unwrap();
        let third = add(&pool, &tool, &json!({ "body": "The gate code changed.", "thread": "/project/nb_house" }), &ctx).await;
        assert!(third.success, "{:?}", third.error);
        let titles: Vec<String> = pages_in_project().await.into_iter().map(|p| p.1).collect();
        assert_eq!(titles, ["House log", "Notes"]);

        for project in ["/project/nb_none", "/person/person_1", "House"] {
            let refused = add(&pool, &tool, &json!({ "body": "The gate code changed.", "thread": project }), &ctx).await;
            assert!(!refused.success, "{project} should be refused");
        }
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_empty_note_a_long_one_and_a_made_up_source_are_refused(pool: PgPool) {
        let ctx = ToolContext::default();
        assert!(!add(&pool, &editor(&pool), &json!({ "body": "   " }), &ctx).await.success);
        assert!(!add(&pool, &editor(&pool), &json!({}), &ctx).await.success);
        assert!(!add(&pool, &editor(&pool), &json!({ "body": "x".repeat(MAX_CHARS + 1) }), &ctx).await.success);
        let made_up = add(&pool, &editor(&pool), &json!({ "body": "The gate code changed.", "source": "/record/communication_transcription/tr_none" }), &ctx).await;
        assert!(!made_up.success);
        assert!(notes(&pool).await.is_empty());
    }
}
