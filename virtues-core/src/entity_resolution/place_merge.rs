//! Two `wiki_places` rows that are one place become one row.
//!
//! The resolver links a stay to the nearest place whose radius covers it
//! (`places::resolve_or_create_place`). Once a second row exists inside the
//! first one's radius, stays split between the two for good. An answer typed
//! in your own words makes the same split from the other side: "my place" a
//! block from Home, or "Work" beside the place set as where you work.
//!
//! Two rules decide that two rows are one place (`plan`):
//!
//! - Same name, close together. Two named places within `SAME_NAME_M` whose
//!   names match once case, accents, punctuation and a note after "/" or
//!   "—" are set aside (`name_key`). A name that means home ("my place")
//!   matches Home, and one that means work matches the place set as Work.
//!   Two different names never join, so two shops in one building stay
//!   apart.
//! - An unnamed place inside a named one. An unnamed place whose center lies
//!   within a named place's radius joins it, unless you answered something
//!   about it ("Not important", a wrong map name, not Home, not Work) or
//!   muted its audio.
//!
//! The row kept is Home, else Work, else the named one, else the one with
//! more stays (`keep_first`). Everything that pointed at the other row moves
//! to it (`merge`), and the other row's id and name go into the kept row's
//! `merged_from`, so nothing you typed is lost.
//!
//! It runs after each resolution pass, after a rebuild of the visits, and
//! after you name a place (`api::place_review::answer`).

use std::cmp::Ordering;

use sqlx::{PgPool, Row};

use crate::error::Result;
use crate::maps::naming::same_name;

/// Two named places this close with the same name are one place.
const SAME_NAME_M: f64 = 150.0;

/// Names that mean "where I live", once `name_key` has read them.
const HOME_WORDS: &[&str] = &["home", "my home", "my place", "my house", "my apartment", "my flat", "our place", "our home", "our house"];
/// Names that mean "where I work".
const WORK_WORDS: &[&str] = &["work", "my work", "office", "my office", "the office", "work office"];

/// A name as this module compares it: what comes before a note after "/",
/// "—", "–", " - " or "(", then `same_name`. "Corner Cup / the one by the
/// park" and "corner cup" are one name.
pub(crate) fn name_key(name: &str) -> String {
    let cut = ["/", "—", "–", " - ", "("].iter().filter_map(|s| name.find(s)).min().unwrap_or(name.len());
    let key = same_name(&name[..cut]);
    if key.is_empty() { same_name(name) } else { key }
}

/// A name that carries more than a name: a note after "/" or "—", a
/// lowercase start ("that hotel by the station"), or a sentence. Such a name
/// is asked about once (`api::place_review`).
pub(crate) fn noted_name(name: &str) -> bool {
    let name = name.trim();
    ["/", "—", "–", " - ", "("].iter().any(|s| name.contains(s))
        || name.chars().next().is_some_and(char::is_lowercase)
        || name.split_whitespace().count() > 8
}

/// One row as the rules read it.
#[derive(Debug, Clone)]
pub(crate) struct Spot {
    pub id: String,
    pub name: String,
    pub is_named: bool,
    pub lat: f64,
    pub lon: f64,
    pub radius_m: f64,
    pub visits: i64,
    pub is_home: bool,
    pub is_work: bool,
    /// You answered something about it, or muted its audio: an unnamed
    /// place stays as it is.
    pub marked: bool,
}

impl Spot {
    /// Home, Work or a name of yours.
    fn set(&self) -> bool {
        self.is_named || self.is_home || self.is_work
    }
}

/// Which of two rows is kept: Home, then Work, then a named one, then more
/// stays, then the id, so the choice is the same on every run.
fn keep_first(a: &Spot, b: &Spot) -> Ordering {
    b.is_home
        .cmp(&a.is_home)
        .then(b.is_work.cmp(&a.is_work))
        .then(b.is_named.cmp(&a.is_named))
        .then(b.visits.cmp(&a.visits))
        .then(a.id.cmp(&b.id))
}

/// Whether the names of two set places say they are one place.
fn same_by_name(a: &Spot, b: &Spot) -> bool {
    let means = |s: &Spot, other: &Spot| {
        let key = name_key(&s.name);
        (other.is_home && HOME_WORDS.contains(&key.as_str())) || (other.is_work && WORK_WORDS.contains(&key.as_str()))
    };
    let (ka, kb) = (name_key(&a.name), name_key(&b.name));
    (a.is_named && b.is_named && !ka.is_empty() && ka == kb) || (a.is_named && means(a, b)) || (b.is_named && means(b, a))
}

/// The merges to make, as `(keep, absorb)` ids, in order. A row absorbed is
/// out of every later pair, and a pair whose kept row was itself absorbed
/// goes to the row that took it.
pub(crate) fn plan(spots: &[Spot]) -> Vec<(String, String)> {
    let dist = |a: &Spot, b: &Spot| crate::geo::haversine_distance(a.lat, a.lon, b.lat, b.lon);
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (i, a) in spots.iter().enumerate() {
        for (j, b) in spots.iter().enumerate().skip(i + 1) {
            let d = dist(a, b);
            let joined = if a.set() && b.set() {
                d <= SAME_NAME_M && same_by_name(a, b)
            } else if a.set() != b.set() {
                let (set, loose) = if a.set() { (a, b) } else { (b, a) };
                !loose.marked && d <= set.radius_m
            } else {
                false
            };
            if joined {
                pairs.push((d, i, j));
            }
        }
    }
    // Nearest first, so an unnamed place inside two named ones joins the
    // nearer.
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut into: Vec<usize> = (0..spots.len()).collect();
    let root = |into: &Vec<usize>, mut i: usize| {
        while into[i] != i {
            i = into[i];
        }
        i
    };
    let mut out = Vec::new();
    for (_, i, j) in pairs {
        let (ri, rj) = (root(&into, i), root(&into, j));
        if ri == rj {
            continue;
        }
        // An unnamed place already taken by one named place is not taken
        // again by another.
        if (!spots[i].set() && ri != i) || (!spots[j].set() && rj != j) {
            continue;
        }
        let (keep, absorb) = if keep_first(&spots[ri], &spots[rj]) == Ordering::Greater { (rj, ri) } else { (ri, rj) };
        into[absorb] = keep;
        out.push((spots[keep].id.clone(), spots[absorb].id.clone()));
    }
    out
}

/// Every place with a position, as the rules read it.
async fn spots(pool: &PgPool) -> Result<Vec<Spot>> {
    let rows = sqlx::query(
        "SELECT p.id, p.name, COALESCE(p.is_named, false) AS is_named, p.latitude, p.longitude, p.radius_m, \
                (SELECT count(*) FROM wiki_refs r WHERE r.entity_id = p.id AND r.source_table = 'data_location_visit') AS visits, \
                EXISTS (SELECT 1 FROM app_user_profile u WHERE u.home_place_id = p.id) AS is_home, \
                COALESCE((p.metadata->>'is_work')::boolean, false) AS is_work, \
                (COALESCE(p.metadata, '{}'::jsonb) ?| array['passing_through', 'rejected_match', 'not_home', 'not_work']) \
                  OR COALESCE(p.is_audio_muted, false) AS marked \
         FROM wiki_places p WHERE p.latitude IS NOT NULL AND p.longitude IS NOT NULL",
    )
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|r| {
            Ok(Spot {
                id: r.try_get("id")?,
                name: r.try_get("name")?,
                is_named: r.try_get("is_named")?,
                lat: r.try_get("latitude")?,
                lon: r.try_get("longitude")?,
                radius_m: r.try_get("radius_m")?,
                visits: r.try_get("visits")?,
                is_home: r.try_get("is_home")?,
                is_work: r.try_get("is_work")?,
                marked: r.try_get("marked")?,
            })
        })
        .collect()
}

/// Make every merge the two rules find. Returns the rows absorbed, as
/// `(keep, absorb)`.
pub async fn merge_same_places(pool: &PgPool) -> Result<Vec<(String, String)>> {
    let merges = plan(&spots(pool).await?);
    for (keep, absorb) in &merges {
        merge(pool, keep, absorb).await?;
    }
    if !merges.is_empty() {
        tracing::info!(merged = merges.len(), "joined places that are one place");
    }
    Ok(merges)
}

/// Move everything that points at `absorb` to `keep`, then remove `absorb`.
pub(crate) async fn merge(pool: &PgPool, keep: &str, absorb: &str) -> Result<()> {
    // One article per place: the kept one's, else the absorbed one's moves.
    let articles: Vec<String> = sqlx::query_scalar("SELECT subject_id FROM wiki_articles WHERE subject_type = 'place' AND subject_id = ANY($1)")
        .bind([keep, absorb])
        .fetch_all(pool)
        .await?;
    if articles.iter().any(|a| a == keep) && articles.iter().any(|a| a == absorb) {
        crate::api::wiki_articles::delete_article(pool, "place", absorb).await?;
    }

    let mut tx = pool.begin().await?;
    crate::api::aliases::move_to(&mut tx, absorb, "place", keep).await?;
    // Each statement first drops what would collide with a row `keep`
    // already has, then moves the rest.
    let steps: [&str; 15] = [
        "UPDATE wiki_articles SET subject_id = $1 WHERE subject_type = 'place' AND subject_id = $2",
        "DELETE FROM wiki_refs a USING wiki_refs k \
         WHERE a.entity_id = $2 AND k.entity_id = $1 AND a.source_table = k.source_table \
           AND a.source_id = k.source_id AND a.role IS NOT DISTINCT FROM k.role",
        "UPDATE wiki_refs SET entity_id = $1 WHERE entity_id = $2",
        "UPDATE wiki_notes SET subject_id = $1 WHERE subject_type = 'place' AND subject_id = $2",
        "UPDATE wiki_rules SET subject_id = $1 WHERE subject_type = 'place' AND subject_id = $2",
        "DELETE FROM app_chat_edit_permissions a USING app_chat_edit_permissions k \
         WHERE a.entity_id = $2 AND k.entity_id = $1 AND a.chat_id = k.chat_id",
        "UPDATE app_chat_edit_permissions SET entity_id = $1 WHERE entity_id = $2",
        "DELETE FROM app_pins WHERE url = '/place/' || $2 AND EXISTS (SELECT 1 FROM app_pins WHERE url = '/place/' || $1)",
        "UPDATE app_pins SET url = '/place/' || $1 WHERE url = '/place/' || $2",
        "DELETE FROM app_project_items a USING app_project_items k \
         WHERE a.url = '/place/' || $2 AND k.url = '/place/' || $1 AND a.project_id = k.project_id",
        "UPDATE app_project_items SET url = '/place/' || $1 WHERE url = '/place/' || $2",
        "UPDATE app_projects SET main_subject_url = '/place/' || $1 WHERE main_subject_url = '/place/' || $2",
        "UPDATE app_tasks SET place_id = $1 WHERE place_id = $2",
        "DELETE FROM app_task_links a USING app_task_links k WHERE a.place_id = $2 AND k.place_id = $1 AND a.task_id = k.task_id",
        "UPDATE app_task_links SET place_id = $1 WHERE place_id = $2",
    ];
    for sql in steps {
        sqlx::query(sql).bind(keep).bind(absorb).execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE app_user_profile SET home_place_id = $1 WHERE home_place_id = $2")
        .bind(keep)
        .bind(absorb)
        .execute(&mut *tx)
        .await?;
    // The kept row fills what it lacks from the other, and keeps the other's
    // id and name. The other's question state stays behind: the kept place
    // was asked about, or was named, on its own.
    sqlx::query(
        "UPDATE wiki_places k SET \
           category = COALESCE(k.category, a.category), \
           address = COALESCE(k.address, a.address), \
           cover_image = COALESCE(k.cover_image, a.cover_image), \
           is_audio_muted = COALESCE(k.is_audio_muted, false) OR COALESCE(a.is_audio_muted, false), \
           metadata = (COALESCE(a.metadata, '{}'::jsonb) - 'shown_at' - 'ask_after' - 'later_count' - 'passing_through' \
                         - 'rejected_match' - 'not_home' - 'not_work' - 'named_with' - 'name_before' - 'source' \
                         - 'name_checked' - 'merged_from') \
             || COALESCE(k.metadata, '{}'::jsonb) \
             || jsonb_build_object('merged_from', COALESCE(k.metadata->'merged_from', '[]'::jsonb) \
                  || COALESCE(a.metadata->'merged_from', '[]'::jsonb) \
                  || jsonb_build_array(jsonb_build_object('id', a.id, 'name', a.name))), \
           updated_at = NOW() \
         FROM wiki_places a WHERE k.id = $1 AND a.id = $2",
    )
    .bind(keep)
    .bind(absorb)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM wiki_places WHERE id = $1").bind(absorb).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place at `m` meters north of (0, 0).
    fn spot(id: &str, name: &str, m: f64) -> Spot {
        Spot {
            id: id.into(),
            name: name.into(),
            is_named: !name.starts_with("Location"),
            lat: m / 111_195.0,
            lon: 0.0,
            radius_m: 100.0,
            visits: 1,
            is_home: false,
            is_work: false,
            marked: false,
        }
    }

    #[test]
    fn a_name_is_read_without_its_note() {
        assert_eq!(name_key("Corner Cup / the one by the park"), "corner cup");
        assert_eq!(name_key("Nick’s Place — my brother"), "nicks place");
        assert_eq!(name_key("nick's place/brothers"), "nicks place");
        assert_eq!(name_key("Reed Hardware (Main St)"), "reed hardware");
        assert_eq!(name_key("/"), "");
        assert!(noted_name("that hotel by the station"));
        assert!(noted_name("Nick’s Place — my brother"));
        assert!(noted_name("my place"));
        assert!(!noted_name("Reed Hardware"));
        assert!(!noted_name("Saint Mary of the Lake Catholic Church"));
    }

    #[test]
    fn the_same_name_close_by_is_one_place() {
        let mut a = spot("a", "Nick’s Place — my brother", 0.0);
        a.visits = 20;
        let b = spot("b", "nick's place/brothers", 100.0);
        let far = spot("far", "Nick’s Place", 400.0);
        let other = spot("other", "Reed Hardware", 20.0);
        assert_eq!(plan(&[b, a, far, other]), vec![("a".to_string(), "b".to_string())], "the one with more stays is kept");
    }

    #[test]
    fn words_for_home_and_work_join_home_and_work() {
        let mut home = spot("home", "Location 0.0000, 0.0000", 0.0);
        home.is_home = true;
        let mine = spot("mine", "my place/home", 104.0);
        let mut work = spot("work", "Okafor & Sons", 2000.0);
        work.is_work = true;
        let w = spot("w", "Work", 2016.0);
        let far = spot("far", "my place", 420.0);
        let got = plan(&[home, mine, work, w, far]);
        assert_eq!(
            got,
            vec![("work".to_string(), "w".to_string()), ("home".to_string(), "mine".to_string())],
            "a home word far from Home stays apart"
        );
    }

    #[test]
    fn an_unnamed_place_inside_a_named_one_joins_it_unless_you_answered_about_it() {
        let named = spot("named", "Reed Hardware", 0.0);
        let inside = spot("inside", "Location 1", 47.0);
        let outside = spot("outside", "Location 2", 140.0);
        let mut passing = spot("passing", "Location 3", 60.0);
        passing.marked = true;
        let loose = spot("loose", "Location 4", 30.0);
        let got = plan(&[named, inside, outside, passing, loose]);
        assert_eq!(got, vec![("named".to_string(), "loose".to_string()), ("named".to_string(), "inside".to_string())]);
    }

    #[test]
    fn different_names_and_two_unnamed_places_stay_apart() {
        let a = spot("a", "Corner Cup", 0.0);
        let b = spot("b", "Reed Hardware", 16.0);
        let c = spot("c", "Location 1", 300.0);
        let d = spot("d", "Location 2", 330.0);
        assert!(plan(&[a, b, c, d]).is_empty());
    }

    #[test]
    fn an_unnamed_place_joins_the_nearer_of_two() {
        let a = spot("a", "Corner Cup", 0.0);
        let b = spot("b", "Reed Hardware", 150.0);
        let between = spot("between", "Location 1", 90.0);
        assert_eq!(plan(&[a, b, between]), vec![("b".to_string(), "between".to_string())]);
    }

    async fn insert(pool: &PgPool, id: &str, name: &str, named: bool, lat: f64, meta: &str) {
        sqlx::query("INSERT INTO wiki_places (id, name, latitude, longitude, radius_m, is_named, metadata) VALUES ($1, $2, $3, 0.0, 100, $4, $5::jsonb)")
            .bind(id)
            .bind(name)
            .bind(lat)
            .bind(named)
            .bind(meta)
            .execute(pool)
            .await
            .unwrap();
    }

    async fn visit(pool: &PgPool, place: &str, n: usize) {
        for i in 0..n {
            let id = format!("{place}_v{i}");
            sqlx::query(
                "INSERT INTO data_location_visit (id, latitude, longitude, started_at, ended_at, source_stream_id, source_table, source_provider) \
                 VALUES ($1, 0.0, 0.0, NOW() - make_interval(days => $2::int, hours => 2), NOW() - make_interval(days => $2::int), $1, 'visits', 'test')",
            )
            .bind(&id)
            .bind(i as i32 + 1)
            .execute(pool)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, role, occurred_at) \
                 VALUES ($1, 'place', $2, 'data_location_visit', $3, 'location', NOW())",
            )
            .bind(format!("ref_{id}"))
            .bind(place)
            .bind(&id)
            .execute(pool)
            .await
            .unwrap();
        }
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_merge_moves_the_stays_tasks_and_pins_and_keeps_the_name(pool: PgPool) {
        insert(&pool, "place_keep", "Corner Cup", true, 0.0, r#"{"source": "user"}"#).await;
        insert(&pool, "place_typed", "corner cup / by the park", true, 0.0009, r#"{"source": "user", "shown_at": "2026-01-01"}"#).await;
        insert(&pool, "place_drift", "Location 0.0003, 0.0000", false, 0.0003, "{}").await;
        insert(&pool, "place_far", "Location 0.0100, 0.0000", false, 0.01, "{}").await;
        visit(&pool, "place_keep", 3).await;
        visit(&pool, "place_typed", 1).await;
        visit(&pool, "place_drift", 2).await;
        visit(&pool, "place_far", 1).await;
        sqlx::query("INSERT INTO app_tasks (id, title, origin, place_id) VALUES ('task_1', 'Return the mug', 'owner', 'place_typed')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO app_pins (id, url, label) VALUES ('pin_1', '/place/place_drift', 'Corner')")
            .execute(&pool)
            .await
            .unwrap();

        let merged = merge_same_places(&pool).await.unwrap();
        assert_eq!(merged.len(), 2);
        let left: Vec<String> = sqlx::query_scalar("SELECT id FROM wiki_places ORDER BY id").fetch_all(&pool).await.unwrap();
        assert_eq!(left, vec!["place_far", "place_keep"]);
        let stays: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_refs WHERE entity_id = 'place_keep'").fetch_one(&pool).await.unwrap();
        assert_eq!(stays, 6);
        let task: Option<String> = sqlx::query_scalar("SELECT place_id FROM app_tasks WHERE id = 'task_1'").fetch_one(&pool).await.unwrap();
        assert_eq!(task.as_deref(), Some("place_keep"));
        let pin: String = sqlx::query_scalar("SELECT url FROM app_pins WHERE id = 'pin_1'").fetch_one(&pool).await.unwrap();
        assert_eq!(pin, "/place/place_keep");
        let (name, from): (String, serde_json::Value) =
            sqlx::query_as("SELECT name, metadata->'merged_from' FROM wiki_places WHERE id = 'place_keep'").fetch_one(&pool).await.unwrap();
        assert_eq!(name, "Corner Cup");
        let names: Vec<&str> = from.as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).collect();
        assert!(names.contains(&"corner cup / by the park"), "the typed words are kept: {names:?}");
        assert!(merge_same_places(&pool).await.unwrap().is_empty(), "a second run finds nothing");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn home_keeps_its_place_when_a_home_word_joins_it(pool: PgPool) {
        insert(&pool, "place_home", "Location 0.0000, 0.0000", false, 0.0, "{}").await;
        insert(&pool, "place_mine", "my place", true, 0.0009, r#"{"source": "user"}"#).await;
        visit(&pool, "place_mine", 4).await;
        sqlx::query("INSERT INTO app_user_profile DEFAULT VALUES ON CONFLICT DO NOTHING").execute(&pool).await.unwrap();
        sqlx::query("UPDATE app_user_profile SET home_place_id = 'place_home'").execute(&pool).await.unwrap();
        assert_eq!(merge_same_places(&pool).await.unwrap(), vec![("place_home".to_string(), "place_mine".to_string())]);
        let home: Option<String> = sqlx::query_scalar("SELECT home_place_id FROM app_user_profile").fetch_one(&pool).await.unwrap();
        assert_eq!(home.as_deref(), Some("place_home"));
    }
}
