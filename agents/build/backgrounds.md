# Backgrounds

The picture behind home is a setting, and every kind of background (a
painting, dots, later a shader, a video loop or a photograph) goes through
the same path. Read this before you add a style, a renderer or a new way to
choose one. The manual's page is [docs/use/backgrounds.md](../../docs/use/backgrounds.md);
what leaves the server is in [privacy-boundary.md](privacy-boundary.md).

## The model

```
setting  = '' | plain | style | style/collection | style/collection/picture
file     = picture × appearance (Light or Dark)
```

- **Style**: one renderer and one art direction. Its manifest names the
  renderer (`image`, `dots`, `ascii`) and lists its collections.
- **Collection**: a curated set inside a style.
- **Picture**: one entry in a collection. For an image style it is a file
  set per appearance; for a drawn style it is parameters.
- **Appearance** is never part of the setting. Every picture has a Light and
  a Dark version, or its renderer derives one: an image pack with one
  version marks its dark version `dim`, and a drawn style draws in the
  theme's ink.

The setting lives in `ui_preferences.background`, so every device shows the
same picture. `''` shows Watercolors, changing daily (`DEFAULT_STYLE` in
`lib/backgrounds/builtin.ts`), drawn from the starter so nothing is asked of
the server before a choice is made. It is what home shows until one is made,
and the fallback when a chosen style is missing or no longer offered
(`resolved` in the store). A setting that stops above one picture rotates
daily (`pickForDay` in `lib/backgrounds/resolve.ts`): it changes at local
midnight, walks a seeded shuffle per cycle, shows every picture once per
cycle, and never shows one two days running. The arrows choose another
picture for the rest of the day (`ui_preferences.background_today`).

Ids are `[a-z0-9-]{1,64}`, because they are part of a stored setting.
Renaming a style or a collection after release breaks every setting that
names it.

## Where a style comes from

| Kind | Where it lives | Example |
|---|---|---|
| Built in | `lib/backgrounds/builtin.ts`, shipped with the app | Dots, ASCII |
| Starter | a part of a downloaded style, its manifest in `lib/backgrounds/<style>-starter.json` and its files in `static/backgrounds/<style>/` | Watercolors |
| Downloaded | the server's `/var/lib/virtues/backgrounds/<style>/`, fetched once from the catalog when picked | Watercolors |

The store (`lib/stores/background.svelte.ts`) lists built-in styles first,
then the server's (`allStyles`). Styles whose pictures fill the window (Oil
paintings, Photographs) are not offered: `isOffered` in
`lib/backgrounds/builtin.ts` leaves them out of `allStyles` and `available`,
and a setting that names one shows the default. The catalog still lists
them. A drawn built-in style resolves at once; a
downloaded one, or a starter, needs `GET /api/backgrounds`, and until it
answers home shows today's cached picture.

**A drawn style is built in. A style of files is downloaded,** except for
one starter set. Files ship in the app bundle only for the starter,
because every image in the bundle grows every update for everyone.

### The starter set

The catalog answers only a server whose account pays, and a new server's
account can't pay until Setup's Your AI, which comes after You, where the
background is picked. So the app ships the first picture of each Watercolors
collection, 8 pictures and 3.8 MB, cut by `tools/backgrounds/starter.py` from
the built style. The Watercolors are Virtues' own paintings, so they can be
published in this repo. A style made from licensed or credited work, such as
Photographs from Unsplash, never gets a starter here. Its paths are the full style's, so a setting that names a
starter picture names the same picture in the whole style.

- Until the server has Watercolors, the starter is the style: the pickers
  list it with the built-in styles, its files load from the app
  (`fileUrl`), and the catalog's Watercolors entry is left out of
  `available` so it doesn't show twice.
- When the setting names Watercolors and the catalog offers it whole, the
  store has the server download it (`#completeStarter`), once per app
  session. When it is installed, the server's copy takes the starter's place
  in `allStyles`.
- Rebuilding Watercolors means running `starter.py` again and committing its
  two outputs.

## Renderers

A style's manifest names its `renderer`. `image` is drawn by
`components/Background.svelte` itself, because it is what most people see on
the first frame. Every other renderer draws a style the app ships
(`DrawnStyle`, whose pictures are `DrawnPicture` parameters) and is
registered in three places, kept apart so nothing extra loads at launch:

| Where | What |
|---|---|
| `lib/backgrounds/resolve.ts` | its id in `DrawnRenderer`, and a type for its parameters (`DotsParams`) |
| `lib/backgrounds/renderers.ts` | the loader for its component; Background.svelte loads it the first time a setting needs it |
| `lib/backgrounds/controls.ts` | its thumbnail in `drawnThumbnail`, which loads with the pickers |

A renderer must:

- **Draw both appearances.** Follow `appearance` from the store; a theme
  change must redraw at once.
- **Fill its layer.** Background.svelte sizes it: a drawn style stands along
  the bottom of the window and fades up into the desk ("Where a picture
  goes").
- **Cost little while it moves.** The window's glass blurs whatever is
  under it, and a frame that changes makes the blur redraw. Draw at most
  20 frames a second, 10 while another app has the focus, nothing while
  `document.hidden`, and one still frame
  under `motion.reduced` (`stores/motion.svelte.ts`).
  `components/backgrounds/DrawnField.svelte` does all three: a renderer's
  component hands it a draw function and the moment for the still frame,
  as `DotsField.svelte` and `AsciiField.svelte` do.
- **Draw a thumbnail** for the pickers, in the current appearance. A drawn
  style draws a still of the same function (`dotsPreview`, `asciiPreview`).

## Where a picture goes

A picture whose manifest says `fade: top` (Watercolors, painted with the top
unpainted) and a drawn style stand along the bottom of the window, under
`--window-scene-mask`. That is the only place the window shows a picture: a
new style must be painted or cropped for the bottom edge, or it is not
offered (`isOffered`). A picture without `fade: top` would fill the window
with no mask, cropped around its `focus`; `isStrip` in
`stores/background.svelte.ts` decides, and no offered style does that now.

Words straight on the background (the headline, the notes line, the
unselected tabs) use `use:onScene` (`lib/backgrounds/onScene.svelte.ts`),
which measures the part of a full picture behind them and sets the ink that
reads over it. Give it to anything new that stands on the background without
glass.

## Adding a style

### An image pack (paintings, photographs)

1. Lay the source out as `<source>/new-chat-light/<collection>/<name>.<jpg|png|webp>`,
   and `new-chat-dark/` beside it when each picture has a night version. With
   no dark folder, each picture's dark version is the light one dimmed.
2. Build it: `python3 tools/backgrounds/build.py --style <id> --title "<Name>" --source <dir> --out <styles dir>/<id>`,
   with `--prompts` when there is a prompts file for titles. With a dark
   folder whose pictures are different places, the tool proposes pairs in
   `tools/backgrounds/pairs/<id>.tsv`; check them in `review.html` and fix
   the file. Pictures are AVIF at 1792 and 896 wide.
3. Package every style: `python3 tools/backgrounds/package.py --styles <each style dir> --out <dist dir>`.
4. Upload the new archives to the bucket under `backgrounds/`, then
   `catalog.json` last ([deployment.md](deployment.md)). A server with the style already
   updates to a rebuilt archive on its own.

### A drawn style (dots, a shader, ASCII)

1. Write the renderer: a draw function of the time alone, so a frame needs
   nothing from the one before; a component that takes `params` and
   `appearance` (`DrawnProps`) and gives it to `DrawnField`; and a still of
   the same function for a thumbnail.
2. Register it in the three places under Renderers.
3. Add its manifest to `lib/backgrounds/builtin.ts`: collections of
   pictures, each a set of parameters.
4. Check it under Reduce motion, in a hidden window, in both appearances,
   on the phone, and against the bundle budget ([performance.md](performance.md)).

### A video loop

Not built. A loop is files, so it is a downloaded style with its own
renderer. The server's file route (`GET /api/backgrounds/files/...`) reads a
whole file into memory and has no `Range`, which Safari needs for video, so
it needs streaming with ranges first, and a still frame under Reduce motion.

## Rules every style keeps

- **Nothing to unlock, count or collect.** No "new" marks, no count of
  pictures seen, no streaks. Home is seen every day, and its picture should
  never ask for attention.
- **No mark of where a style comes from in the pickers.** A card may say
  its size and its download progress; where it comes from is in the
  manual.
- **Plain stays first.** Someone who wants nothing behind a chart can have
  nothing.
- **The apps load pictures from the server only.** A catalog preview must be
  a `data:image/` URL; the server drops anything else.
