# Backgrounds plan

Status: slices 1 to 5 are built and the three image styles are published.
Slice 6, night versions of the paintings, is not built, and two decisions are
open. The model, the starter set, the renderers and how to add a style are in
[build/backgrounds.md](../build/backgrounds.md); the manual page is
[docs/use/backgrounds.md](../../docs/use/backgrounds.md), and what leaves the
server is in [privacy-boundary.md](../build/privacy-boundary.md).

The picture behind home is a setting. You pick a style, a collection in it,
or one picture, and the app shows it in Light and Dark. This plan replaced
decision 8 of [visual-direction-plan.md](visual-direction-plan.md).

## Decisions

Made 2026-11-20:

- **Both painting sets ship, as two styles.** The muted set is Watercolors
  (`watercolors`) and the original set is Oil paintings (`oil-paintings`).
- **Light and dark are paired now, night versions later.** Each collection's
  light pictures are matched with its dark ones by curation, because the
  light and dark source folders show different places.
- **Only home, for now.** The day page keeps its own picture ("Paint this
  day", `api/day_picture.rs`).
- **The levels are called Style › Collection.** "Theme" keeps meaning Light
  and Dark, and it is never picked in the background picker.
- **The lake is not a choice.** It was the default and the fallback.

Changed in the code on 2026-12-01 (`c948792aa`):

- The lake is deleted. The default and the fallback are Watercolors, changing
  daily, drawn from a starter set the app ships.
- The window shows a picture only along its bottom edge. Oil paintings and
  Photographs fill the window, so the pickers no longer offer them
  (`isOffered` in `lib/backgrounds/builtin.ts`). The catalog still lists
  them.

## What is built

1. **The asset tool and the pairs.** `tools/backgrounds/build.py` writes a
   style's `manifest.json`, AVIF at 1792 and 896 wide, and `review.html`.
   The pairs are tracked in `tools/backgrounds/pairs/<style>.tsv`; the tool
   proposes them from titles and prompts, and after that the file wins.
2. **One component and the setting.** `GET /api/backgrounds` and
   `/api/backgrounds/files/<style>/…` (`virtues-core/src/api/backgrounds.rs`),
   `lib/backgrounds/resolve.ts`, `lib/stores/background.svelte.ts`
   (`ui_preferences.background`) and `components/Background.svelte`.
3. **The pickers.** `components/backgrounds/BackgroundControl.svelte` on home
   and `BackgroundPicker.svelte` in Settings › Appearance, and Follow the day
   in `lib/utils/theme.ts` and `app.html`.
4. **Delivery.** `tools/backgrounds/package.py` writes `catalog.json` and one
   `<style>-<sha12>.tar` per style. virtues-api serves both to a subscriber's
   key and logs nothing (`services/virtues-api/src/routes/backgrounds.rs`).
   The server caches the catalog for a day, downloads a style when it is
   picked, checks its size and sha256, and swaps it in
   (`api/backgrounds.rs`, `downloads.rs`). `VIRTUES_BACKGROUNDS_SOURCE`
   points a server at a self-hosted copy.
5. **A second renderer.** Dots and ASCII (see "Moving styles").

Published: Watercolors and Oil paintings on 2026-11-20, and Photographs on
2026-11-21. Archives are AVIF only: 40.8 MB, 36.8 MB and 29.2 MB. Photographs
is a single-version pack of free Unsplash photographs with Unsplash+ left
out, so Dark dims the Light picture, and each title names the subject and the
photographer, the credit Unsplash asks for. The sources stay outside the
repo: the paintings are about 400 MB as made.

Not yet tried: a download through the live API with a real subscriber key.

## The home control

Built as proposed on 2026-11-20. A glass button in the bottom right corner of
home opens a popover; on the phone it is in the chat's ⋯ menu. The popover
has:

- **Arrows** to the picture before and after. Under a rotating setting they
  change the picture for the rest of today
  (`ui_preferences.background_today`), and rotation resumes the next day.
  Under one picture they change the setting to its neighbor in the
  collection. "Keep this picture" turns today's picture into a fixed setting.
- **A collection picker** that swipes sideways. Choosing a collection sets
  the setting to that collection, rotating.
- **Appearance:** Light, Dark, System and Follow the day. Follow the day is a
  fourth theme choice, `day`: Light from sunrise to sunset and Dark
  otherwise. Sun times come from today's forecast on the server
  (`GET /api/weather/current`, for its last known location), are cached as
  `virtues-sun` so `app.html` paints the right theme on the first frame, and
  fall back to 07:00 and 19:00.

Settings › Appearance keeps the full picker, with Plain first.

## Moving styles

Shaders, loops and drawn styles have three costs an image does not:

- Glass blurs whatever is under it. A `backdrop-filter` over a picture that
  changes every frame redraws the blur every frame, and WKWebView pays the
  most.
- Under `prefers-reduced-motion`, a moving style shows one still frame.
- A moving style pauses when the window is hidden and drops its frame rate
  when nothing on screen is changing.

Dots (`dots`) and ASCII (`ascii`) are built into the app
(`lib/backgrounds/builtin.ts`), so they need no download, and their pictures
are parameters. Each scene is a function of time alone (`dots.ts`,
`ascii.ts`), so a frame needs no state from the one before. Both draw through
`components/backgrounds/DrawnField.svelte`, which caps drawing at 20 frames a
second, drops to 10 when the window is not focused, stops while it is hidden,
and shows one frame under Reduce motion. An aquarium scene for ASCII was
added and reverted on 2026-12-01.

## What is left

- **Slice 6: night versions** of the paintings, each light painting getting a
  night version of the same place, replacing the curated pairs.
- A video loop needs a file route that streams with `Range`
  ([build/backgrounds.md](../build/backgrounds.md)).

## Open decisions

1. Daily rotation, built as proposed: a rotating setting changes at local
   midnight and keeps its picture for the day. Not confirmed by the owner.
2. What the arrows do under a rotating setting, and how Follow the day finds
   sunrise and sunset. Both are built as proposed and not confirmed.

## When this plan is done

Delete it when slice 6 ships or is dropped. What stays is
[build/backgrounds.md](../build/backgrounds.md), the manual page and the
privacy boundary entry.
