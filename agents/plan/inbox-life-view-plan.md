# Inbox: the life view

**Status:** slices 1, 2 and 4 built on wave 2026-12-12, checked in a browser
on a dev database, not yet on a real box or in the light theme. Slice 3 is
not built. Written 2026-12-11. The design is the "Inbox map" canvas in Claude
Design, row "v2.1". Every record, person and project on it is invented.

The life view is a view in the Inbox beside the List. It draws the last few
weeks of your life as a field of points: one cluster per project, sized by how
much happened in it, with the things in your Inbox on top. It answers "what is
my life about right now, and what changed since I last looked", and every part
of it opens the thing in the list.

## What the owner decided

- **It stays a view in the Inbox** (2026-12-11), when asked whether it should
  instead be the landing view of the projects area: "Keep in Inbox".
- **Records in no project are stars in the space between** (2026-12-11):
  "everything else should be next to similar things on the page like random
  stars throughout right? not jumbled but the 'between space'". There is no
  separate "Everything else" cloud.
- **The v1 drawing, with v2's content** (2026-12-11). A version drawn with
  named gradient bubbles, a large serif headline and pills "feels a little
  ai-slop low quality" next to the dense particle field. Points are matte,
  never metallic. A trackpad scroll zooms and a drag pans.
- **The axis picker is left behind** (2026-12-11): "not needed".
- **Exactly like the design** (2026-11-27, said of the Graph): the build
  follows the canvas, and a change from it is asked about first.

## What the view does

- **Clusters.** One per open project, sized by its records in a 4-week
  window. A thing that repeats (watering plants every 3 days) is a ring.
- **Stars.** A record in no project is a small, faint, unlabeled point. It
  sits near the projects it is most like: just outside one, on the line
  between two, or loose toward the edge when it is like none. Its place is
  seeded by its id, so it does not move from day to day. Filing a record moves
  its star into the project.
- **People.** Small ringed points beside the project they belong to. Hovering
  one draws threads to their records. Clicking one filters the list.
- **New since you last looked.** New records twinkle. The header names how
  many. Clicking that shows only what is new, the list becomes a digest
  grouped by project, and "Mark all as seen" moves the mark.
- **The sentence.** One quiet line in the header from your server, for
  example "Mostly the kitchen this month". The names in it are links that
  open their cluster.
- **Opening a project.** Clicking a label, a dot or a name in the sentence
  flies the camera to the cluster and opens a panel: its sentence, trend and
  counts, 12 weekly bars, the open tasks, its people, and Open project. The
  list filters to it. Esc, the close button or empty space flies back out.
- **A suggested project.** Where stars thicken away from every project, a
  dashed ring and a card say "These look like one thing" with Make it a
  project and Not now. Not now carries no penalty and does not come back for
  the same records.
- **The time bar.** 12 weeks, with the 4-week window. Play steps through the
  weeks and the clusters gather and thin.
- **3D and Share.** 3D tilts the field so height is time and turns slowly;
  drag turns it and W, A, S, D, Space and Shift fly. Share shows a titled
  snapshot with project names, and hides titles and people's names by
  default.

## What exists to build on

- **The Graph** (`InboxGraph.svelte`) is now the life view. The layout is
  `inbox/life.ts`, the WebGL drawing `inbox/life-render.ts`, and the sky
  points `inbox/graph.ts`. It is shown in the Inbox and on the Projects
  home.
- **Filing** (`api/project_records.rs`) puts records in projects with a
  reason, and a removal stays removed. Records are mostly filed at the level
  of a conversation (`data_*_session`), not single messages.
- **Project suggestions** (`api/project_suggestions.rs`) propose projects
  from cited evidence, with neutral names for sensitive subjects. They run
  once, after setup.
- **A last-seen mark** exists for skills (`app_skills.seen_at`,
  `api/attention.rs`). The Inbox has none yet.
- **`app_projects.centroid`** is kept at the embedding width but nothing reads
  or writes it (`database/mod.rs`).

## Gaps found before building

1. **Conversations are not moments.** Done: a sky week carries each day's
   message, email and voice sessions with the project each is filed in
   (`api/sky.rs`, `SkyConversation`). Automated email and one-sided message
   sessions are left out.
2. **Few records are in a project yet** on a real box, so most of the field is
   stars. With every star drawn, the stars drown the projects. The field
   needs a star budget: draw at most about as many stars as project points,
   each standing for several records, and fade them as their number grows.
3. **Similarity.** The shared person and place rule works with no model
   calls. Placing a star by meaning needs a project vector, for example the
   mean of its filed records' embeddings, which could reuse
   `app_projects.centroid`. Slice 1 uses the existing rule.
4. **The sentence** needs the morning pass that writes insights about active
   projects. Until it exists, the header shows no sentence rather than a
   templated one.
5. **Suggestions** need to run again after setup, on the thick spots in the
   field, under the same evidence checks.
6. **Light theme.** The design is dark only. The default theme is light, so a
   light version is drawn and confirmed before slice 1 ships.
7. **Phone.** Not designed. The view is desktop and tablet only for now.

## Slices

1. **The field in the Inbox.** Move the Graph's drawing into an Inbox view
   with v2.1's look: clusters by project over a 4-week window, stars by the
   shared person and place rule with a star budget, people, labels that keep
   their size under zoom, the hover card with weekly bars, opening a project
   with the panel and the camera, list filtering, and the 12-week time bar.
   Needs gap 1. Done when it matches the canvas in dark and light and a real
   box shows recognizable clusters.
   Built, except the light theme and a real box are not checked.
2. **New since you last looked.** A last-seen mark for the Inbox, twinkling
   new records, the header count, the digest and Mark all as seen. Built; the
   mark is `ui_preferences.inbox_seen_at`, and the digest is a panel on the
   field.
3. **The sentence and suggestions.** The header sentence with linked names,
   and suggested projects where stars thicken. Needs gaps 4 and 5.
4. **3D and Share.** The 3D field, flying, and the Share snapshot. Built:
   height is time over the twelve weeks, the fly keys work only while the
   pointer is on the field, and Share copies or saves a picture with people's
   names hidden by default. There is no Post, because nothing to post to
   exists.

## Open questions for the owner

- Does the Graph move from the Projects home to the Inbox, or exist in both?
- Is the star budget right: draw about as many stars as project points, each
  standing for several records?
- Should placing stars by meaning (gap 3) come before slice 3, or wait until
  shared person and place have been seen on a real box?

## What each persona gets

- **Narrative seeker:** the shape of the month at a glance and one sentence
  about it in words, with each name in it opening the story behind it.
- **Quantified self:** counts, trends and 12 weekly bars on every project,
  and the new-since-last-look count.
- **Tech prosumer:** the field itself, 3D flying and the Share snapshot.
- **Recovery:** nothing marks a quiet project as failing, there is no streak,
  and a suggestion can be dismissed with no penalty. Share hides names by
  default.
- **Data sovereign:** the view reads only what your server already has.
  Slice 1 makes no model calls.
