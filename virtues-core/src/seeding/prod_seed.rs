//! Production seed - baseline data for new deployments
//!
//! Seeds user-specific defaults (assistant profile).
//!
//! Note: Models, agents, and built-in tools are no longer seeded to the database.
//! They are read directly from the virtues-registry crate at runtime.
//! See: crates/virtues-registry/

use crate::database::Database;
use crate::Result;
use tracing::info;

/// Seed assistant profile defaults
/// Uses static configuration from virtues-registry
/// Updates the singleton assistant profile row with defaults if not already set
pub async fn seed_assistant_profile(db: &Database) -> Result<()> {
    let defaults = virtues_registry::assistant::assistant_profile_defaults();

    // The assistant profile singleton UUID
    let profile_id =
        uuid::Uuid::parse_str("00000000-0000-0000-0000-000000000001").expect("Valid UUID constant");
    let profile_id_str = profile_id.to_string();

    // Store values in variables before binding (borrow lifetimes)
    let assistant_name = defaults.assistant_name.clone();
    let default_agent_id = defaults.default_agent_id.clone();
    let enabled_tools = defaults.enabled_tools.clone();
    let ui_preferences = defaults.ui_preferences.clone();

    // Update assistant profile with defaults, but only for NULL fields.
    // This preserves any user customizations while setting initial defaults.
    // No model is seeded: NULL slots mean "follow the Virtues default" at read
    // time. Seeding one froze the registry's then-current chat model into the
    // row, where it kept being served long after the default moved on.
    sqlx::query!(
        r#"
        UPDATE app_assistant_profile
        SET
            assistant_name = COALESCE(assistant_name, $1),
            default_agent_id = COALESCE(default_agent_id, $2),
            enabled_tools = COALESCE(enabled_tools, $3),
            ui_preferences = COALESCE(ui_preferences, $4),
            updated_at = now()
        WHERE id = $5
        "#,
        assistant_name,
        default_agent_id,
        enabled_tools,
        ui_preferences,
        profile_id_str
    )
    .execute(db.pool())
    .await?;

    info!("✅ Seeded assistant profile defaults from registry");
    Ok(())
}

pub async fn seed_production_data(db: &Database) -> Result<()> {
    info!("🌱 Seeding production defaults...");

    // Note: Models, agents, and built-in tools are no longer seeded to the database.
    // They are read directly from virtues_registry at runtime.

    seed_assistant_profile(db).await?;

    retire_getting_started_chat(db).await?;

    info!("✅ Production seeding completed successfully");
    Ok(())
}

/// Older servers created a getting-started chat here at boot; Setup does that
/// work now. Where nobody wrote in the chat and no interview began in it, it
/// holds only the server's own lines, and it is deleted. Where someone did,
/// it stays: an interview begun in it keeps its transcript there
/// (`getting_started::interview_source`), and anything else they wrote is
/// theirs.
async fn retire_getting_started_chat(db: &Database) -> Result<()> {
    let id = crate::api::getting_started::GETTING_STARTED_CHAT_ID;
    let unwritten: Option<bool> = sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT 1 FROM app_chat_messages WHERE chat_id = c.id AND role = 'user') \
                AND NOT EXISTS (SELECT 1 FROM app_user_profile WHERE interview_started_at IS NOT NULL) \
           FROM app_chats c WHERE c.id = $1",
    )
    .bind(id)
    .fetch_optional(db.pool())
    .await
    .map_err(|e| crate::Error::Database(format!("read the getting-started chat: {e}")))?;
    // None: this server never had the chat.
    if unwritten == Some(true) {
        crate::api::trash::purge(db.pool(), crate::api::trash::TrashKind::Chat, id).await?;
        info!("Deleted the unused getting-started chat");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::getting_started::GETTING_STARTED_CHAT_ID as ID;
    use sqlx::PgPool;

    async fn seed_room(pool: &PgPool) {
        sqlx::query("INSERT INTO app_chats (id, title, message_count) VALUES ($1, 'Getting started', 0)")
            .bind(ID)
            .execute(pool)
            .await
            .expect("seed the chat");
        add_message(pool, "m_server", "assistant", 1).await;
    }

    async fn add_message(pool: &PgPool, id: &str, role: &str, seq: i64) {
        sqlx::query(
            "INSERT INTO app_chat_messages (id, chat_id, role, content, sequence_num) \
             VALUES ($1, $2, $3, 'Hello.', $4)",
        )
        .bind(id)
        .bind(ID)
        .bind(role)
        .bind(seq)
        .execute(pool)
        .await
        .expect("seed a message");
    }

    async fn exists(pool: &PgPool) -> bool {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM app_chats WHERE id = $1)")
            .bind(ID)
            .fetch_one(pool)
            .await
            .expect("read the chat")
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_unused_chat_is_deleted(pool: PgPool) {
        seed_room(&pool).await;
        retire_getting_started_chat(&Database::from_pool(pool.clone())).await.expect("retire");
        assert!(!exists(&pool).await);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_chat_someone_wrote_in_stays(pool: PgPool) {
        seed_room(&pool).await;
        add_message(&pool, "m_user", "user", 2).await;
        retire_getting_started_chat(&Database::from_pool(pool.clone())).await.expect("retire");
        assert!(exists(&pool).await);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_chat_that_holds_the_interview_stays(pool: PgPool) {
        seed_room(&pool).await;
        sqlx::query("UPDATE app_user_profile SET interview_started_at = now()")
            .execute(&pool)
            .await
            .expect("start the interview");
        let started: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM app_user_profile WHERE interview_started_at IS NOT NULL",
        )
        .fetch_one(&pool)
        .await
        .expect("read the profile");
        assert_eq!(started, 1, "the migrations seed one profile row");
        retire_getting_started_chat(&Database::from_pool(pool.clone())).await.expect("retire");
        assert!(exists(&pool).await);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_server_without_the_chat_is_left_alone(pool: PgPool) {
        retire_getting_started_chat(&Database::from_pool(pool.clone())).await.expect("retire");
        assert!(!exists(&pool).await);
    }
}
