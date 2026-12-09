//! The box's API version: one integer a UI can compare against.
//!
//! **Why an integer and not the release version.** A UI runs against boxes
//! older and newer than itself (phones update themselves; boxes update when
//! they update), and "does this box have what I need" is a capability
//! question. A release tag cannot answer it: prereleases, local builds and
//! `dev` all order badly, and two builds of one tag can differ. So the box
//! carries one number, Tailscale's `CapabilityVersion` pattern, served in
//! `/health` as `api_version`. A box that predates it reports nothing, which
//! every UI reads as **0**.
//!
//! **The rule that makes skew safe: the API only grows.** New request fields
//! are optional; response fields are added, never removed or retyped; renames
//! keep the old name as an alias. So a newer box never breaks an older UI, and
//! this number only has to answer the other direction: whether a UI may use
//! something new. A UI keeps its floor as `MIN_BOX_API`
//! (`apps/web/src/lib/boxApi.ts`) and shows "Your server needs an update"
//! below it. See `agents/record/local-ui.md`.
//!
//! **Raise it** when the box gains an endpoint, field or behavior a UI may
//! come to depend on, and add a row. Never lower it; never reuse a number.
//!
//! | v | change |
//! |---|---|
//! | 1 | baseline: the API as of 2026-09-29, the first box to report a version |
//! | 2 | the page socket (`/ws/yjs/:page_id`) enforces the document contract: `?contract=N` says what the client reads; below a page's contract it is closed with 4426, above the box's its updates are not applied, and an update outside the contract closes it with 4422; `GET /api/pages/:id` says the page's `contract` |
//! | 3 | pages carry `format`, and `GET /api/pages/:id` says `box_contract`; `POST /api/pages` takes `format`; `POST /api/pages/convert`, which reads a `paste` as text; `GET /api/pages/:id/markdown`; a version posted without `snapshot` is cut by the box, and a block page refuses one; `POST /api/pages/:id/versions/:version_id/restore` (answers `version_number`, `changed`, `notes`); version detail says `format`, `markdown` and `html`; `edit_page` takes `base` and `ops` on a block page; the page socket keeps awareness for clients that join late |
//! | 4 | `POST /api/media/upload` takes the Drive `id` a page's file is stored under, sent before the file, and answers with the file stored at that id or refuses it (a box below 4 stores the bytes under an id of its own); `GET /api/media/uploads?ids=` says how each upload stands; `POST /api/pages/convert` is gone, a paste converting in the page; the document contract is 2 (`footnote`, `figure`, `veil`: articles as block pages), and `GET /api/pages/:id` says `kind` and `lineage` |
//! | 5 | `ios_ingest` stores HealthKit `cycle`, `symptom` and `wrist_temperature` records and tombstones a `deleted` one; the phone turns cycle tracking on only at 5 or above, because a box below 5 drops an unknown type while the phone's anchor moves past it for good (deletions are sent regardless, and a box below 5 loses them) |
//! | 6 | threads carry `state` (`active`, `background`, `finished`, `dropped`), `current_status_by`, `current_status_refs`, `months`, `answers_from`, `is_suggesting` and `last_looked_at`; `PUT /api/threads/:id` takes `state`, `answers_from` and `is_suggesting`, and a status written there is marked as the owner's; `outcome` and `is_backlog` are still sent, worked out from `state`, and `is_backlog` is still taken |
//! | 7 | threads carry `cover_url`, which `PUT /api/threads/:id` takes (`null` removes it); `GET /api/threads/:id/previews` gives the first words of each thing in a thread; `POST /api/threads/time` takes spans of time spent in the app; the thread state `dropped` is `archived`, and `outcome` and `POST /api/threads/:id/archive` keep `dropped` for older apps |
//! | 8 | threads carry `target_on` and `target_span` (`day`, `week`, `month`, `season`): what a thread aims for, stored as the first day of the span; `PUT /api/threads/:id` takes both, and `target_on: null` removes the target |
//! | 9 | `POST /api/tasks/read-time` reads a day or time from a phrase the app's own reader could not, with one model call, and answers `{ read: { due_on, due_at } }` or `{ read: null }` |
//! | 10 | background threads are out for now: `PUT /api/threads/:id` reads `state: background` and `is_backlog` as active, and no thread is in the background, so a UI offers no such state; threads no longer carry `months`, which nothing wrote or read |
//! | 11 | threads carry `main_subject_url`, one person, place, organization or thing the thread is mainly about, which `PUT /api/threads/:id` takes (`null` takes it away); a thread's graph includes things |
//! | 12 | a task's deadline and its planned time are apart: tasks carry `planned_at` (when it is planned to start) in place of `due_at`, and `due_on` is the deadline alone, never set from a time; `POST /api/tasks` and `PATCH /api/tasks/:id` take `planned_at` (and still `due_at`, as the same), and setting one never moves the other; `POST /api/tasks/read-time` answers `{ due_on }` for a day alone or `{ planned_at }` for a time |
//! | 13 | projects (still `threads` in every path) carry `goal` and `is_tracking` in place of `is_suggesting`, and the state `backlog` in place of `background`; `POST /api/threads` and `PUT /api/threads/:id` take `goal`, and `PUT` takes `is_tracking`, which the server otherwise turns on when a project first has a goal and a target; `state: finished` is refused for a project with no goal; `PUT` no longer reads `is_backlog` |
//! | 14 | a project's `thing_id` and `thing_title` are gone: the object it sat under is one of its links; `main_subject_url` reads back the main link (the one chosen, or else the first subject linked) and `PUT` with `null` drops the choice; the list carries `main_subject_url` and `link_urls`; `POST /api/threads` takes `main_subject_url`, a subject to link from the start; `GET /api/subjects/match?name=` gives the subjects whose whole name a new project's name matches |
//! | 15 | threads are projects and things are objects in every name: `/api/threads…` is `/api/projects…`, `/api/thread-suggestions…` is `/api/project-suggestions…`, `/api/chats/:id/thread-suggestion/decline` is `…/project-suggestion/decline`, and `/api/wiki/things` and `/api/wiki/thing/:id` are `/api/wiki/objects` and `/api/wiki/object/:id`; the fields `thread_id`, `thing_id`, `suggested_thread_id`, `declined_thread_ids`, `thread_name`, `thread_color`, `thread_icon`, `thread_state` and `thread_gone` take `project` or `object` in place of the old word; a ref is `/project/{id}` or `/object/{id}`, and the kind beside an id is `project` or `object`; list fields named `threads` and `thread` keep their names |
//! | 16 | a project has no state and no status: projects no longer carry `state`, `outcome`, `is_backlog`, `current_status`, `current_status_at`, `current_status_by`, `current_status_refs` or `last_looked_at`, and `PUT /api/projects/:id` ignores `state` and `current_status`; `archived_at` alone says a project is archived, and `POST /api/projects/:id/archive` reads no body; `is_tracking` needs a goal and no longer a target, and it needs `is_adding_automatic` (Smart folder): turning tracking on turns Smart folder on, turning Smart folder off turns tracking off, and both turn on when a project is given a goal; the `file` and `archive` kinds of suggestion are gone, so a suggestion is `task` or `who` |
//! | 17 | the sidebar's dots: a project summary carries `has_unseen`, `POST /api/projects/:id/seen` marks a project seen, and `GET /api/inbox/seen` reads (null before the first look) and `PUT` replaces the keys of the Inbox items seen at the last look |
//! | 18 | `POST /api/dictation/token` answers `{ token, url, model, sample_rate }` for one live dictation session in the composer, or `{ error }` with a sentence to show; a UI on a server below 18 has no dictation in a browser tab |
//! | 19 | Smart folder is set up in a short exchange: `POST /api/projects/description-draft` answers `{ text }` from a name, goal and main link and stores nothing; `POST /api/projects/:id/smart-folder/preview` answers the description, the records that would be added (`add`) and the ones your server is not sure of (`unsure`), a rough `count`, `starts_on` and how far back it proposes, and adds nothing; `POST /api/projects/:id/smart-folder/start` saves the description, turns Smart folder on and looks back in the background; a project carries `look_back`, `look_back_asked_at` and `looked_back_at`; `POST /api/projects` reads `description`, and a project made without one gets a drafted one shortly after; `PUT /api/projects/:id` refuses `is_adding_automatic: true` for a project with no goal that was never set up |
//! | 20 | a suggestion may be of kind `description`: a new description for a project, offered after you took a few similar records out of it; its payload carries `description` (what accepting writes) and `title` (what the records have in common), and `POST /api/suggestions/:id/accept` writes it; a UI that does not know the kind labels its answer as adding a task |
//! | 21 | records reach every project that is not archived, and `is_adding_automatic` no longer decides it: the read of a finished conversation and the filing of new single records are shown every such project, `POST /api/projects` asks for one look back over the last year, so its answer carries `look_back: "year"` with `looked_back_at` null until the look back finishes, which waits until search is ready, and `PUT /api/projects/:id` no longer refuses `is_adding_automatic: true` for a project with only a name; the field, the setup's preview and its start remain until the page stops using them |
//! | 22 | the setup by example is gone: `POST /api/projects/description-draft`, `POST /api/projects/:id/smart-folder/preview` and `POST /api/projects/:id/smart-folder/start` are removed; a project no longer carries `is_adding_automatic` or `look_back_asked_at`, and `POST` and `PUT` no longer read `is_adding_automatic` or `description`; `is_tracking` needs only a goal; `look_back` is `year` or null |
//! | 23 | a project has a story: `GET /api/projects/:id/story` answers `{ story }`, null when it has none, where a story is `{ text, page_id, updated_at }` and each sentence of `text` ends with links labelled `source` to the records it rests on; `POST /api/projects/:id/story` writes it now and answers `{ outcome, story }`, with `outcome` one of `wrote`, `exists`, `nothing` or `no_records` |
//! | 24 | a project's story is revised: `POST /api/projects/:id/story` on a project that has a story revises it from the records filed since the editor last looked, and answers `outcome` `revised`, `unchanged` or `refused`, where 23 answered `exists`; your server also writes and revises stories by itself at night |
//! | 25 | asking for a project's story goes through the wiki maintainer: `POST /api/projects/:id/story` keeps the request, starts the skill and answers 202 `{ requested: true }`, or 400 when nothing is filed in the project; `GET /api/projects/:id/story` adds `asking`, true while the request waits for a run or a run of the wiki maintainer is going, so the page asks again until it is false and then shows the story it finds |
//! | 26 | `POST /api/voice/session`, with an optional body `{ voice, timezone }`, answers `{ token, url, model, sample_rate, voice, instructions, tools, chat_id }` for one voice session, or `{ error }` with a sentence to show; the device opens `url` with the token and sends `instructions`, `tools` and `voice` in its first frame |
pub const API_VERSION: u32 = 26;

#[cfg(test)]
mod tests {
    /// Cycle tracking on the phone turns on at 5 or above: a box below it
    /// drops the new HealthKit types while the phone's anchor moves past
    /// them. The version only rises, so this holds from 5 on.
    #[test]
    fn the_box_takes_cycle_samples() {
        assert!(super::API_VERSION >= 5);
    }
}
