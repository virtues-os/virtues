# Backgrounds

The picture on a new chat is a setting, and every kind of background goes
through the same path. Read this before you add a style, a renderer or a new
way to choose one. The manual's page is
[docs/use/backgrounds.md](../../docs/use/backgrounds.md); what leaves the
server is in [privacy-boundary.md](privacy-boundary.md).

## The model

```
setting  = '' | plain | view/<skill id> | style | style/collection | style/collection/picture
file     = picture × appearance (Light or Dark)
```

- **Style**: one renderer and one art direction. Its manifest names the
  renderer (`image`, `dots`, `ascii`, `gradient`, `animated-gradient`, `wash`) and lists its collections.
- **Collection**: a curated set inside a style.
- **Picture**: one entry in a collection. An image style's picture is a file
  set per appearance, and a loop per appearance when it moves (see "A video
  loop"); a drawn style's picture is parameters.
- **Appearance** is never part of the setting. Every picture has a Light and
  a Dark version, or its renderer derives one: an image pack with one
  version marks its dark version `dim`, and a drawn style draws in the
  theme's ink.
- **`view/<skill id>`** makes a skill's view the background. A new chat
  in the main view draws it behind itself (ChatView); `Background.svelte`
  draws nothing for it. No style may be named `view`: the server skips a
  style folder with that id and `tools/backgrounds/build.py` refuses to
  build one. `site:<skill id>` is the earlier spelling. The app still
  reads it, and the server rewrites a stored one when it starts
  (`FOLLOWERS` in `skill_templates/former_ids.rs`). A view can play a video
  loop that its skill keeps in `assets/` (see "A video loop").

The setting is stored in `ui_preferences.background`, so every device shows
the same picture. `''` shows Watercolors, changing daily (`DEFAULT_STYLE` in
`lib/backgrounds/builtin.ts`), drawn from the starter so nothing is asked of
the server before a choice is made. The default is also the fallback when a
chosen style is missing or no longer offered (`resolved` in the store).

A setting that names a picture or a collection its style no longer has
falls back to the nearest part that still names pictures: the collection,
then the style (`widen` in `lib/backgrounds/resolve.ts`). The stored
setting is left as it is. So a style's pictures can be redrawn without
sending anyone back to the default. For a style the app draws itself this
happens at once, before the server's list of styles arrives, so home is
never blank while it waits.

A setting that stops above one picture rotates daily (`pickForDay` in
`lib/backgrounds/resolve.ts`): it changes at local midnight, shows every
picture once per cycle in a seeded shuffle, and never shows one picture two
days running. The arrows choose another picture for the rest of the day
(`ui_preferences.background_today`). A collection that holds one picture is
that picture, not a rotation: the arrows then step through the whole style
and each step becomes the setting (`stepPool` in `controls.ts`).

Ids are `[a-z0-9-]{1,64}`, because they are part of a stored setting.
Renaming a style after release breaks every setting that names it. Renaming
a collection or a picture sends those settings up to the style.

## Where a style comes from

| Kind | Where it lives | Offered now |
|---|---|---|
| Built in | `lib/backgrounds/builtin.ts`, shipped with the app | Dots, ASCII, Gradients, Animated gradients, the washes |
| Starter | a part of a downloaded style: manifest in `lib/backgrounds/<style>-starter.json`, files in `static/backgrounds/<style>/` | Watercolors |
| Downloaded | the server's `/var/lib/virtues/backgrounds/<style>/`, fetched once from the catalog when picked | Watercolors |

**A drawn style is built in. A style of files is downloaded,** except for
one starter set, because every image in the app bundle grows every update
for everyone.

The store (`lib/stores/background.svelte.ts`) lists built-in styles first,
then the server's (`allStyles`). Oil paintings and Photographs fill the
card, so they are not offered: `isOffered` in `builtin.ts` leaves them out
of `allStyles` and `available`, and a setting that names one shows the
default. The catalog still lists them, and a server that has one keeps its
folder. A drawn style resolves at once. A downloaded style or a starter
needs `GET /api/backgrounds`, and until it answers home shows today's cached
picture.

### The starter set

The catalog answers only a server whose account pays, and a new server's
account can't pay until Setup's Your AI step, which comes after the step
where the background is picked. So the app ships the first picture of each
Watercolors collection, cut by `tools/backgrounds/starter.py` from the built
style.

- Watercolors are Virtues' own paintings, so they can be published in this
  repo. A style made from licensed or credited work never gets a starter
  here.
- The starter's paths are the full style's, so a setting that names a
  starter picture names the same picture in the whole style.
- Until the server has Watercolors, the starter is the style: the pickers
  list it with the built-in styles, its files load from the app
  (`starterFileUrl`), and the catalog's Watercolors entry is left out of
  `available` so it doesn't show twice.
- When the setting names Watercolors and the catalog offers it whole, the
  store has the server download it (`#completeStarter`), once per app
  session. Once installed, the server's copy takes the starter's place in
  `allStyles`.
- Rebuilding Watercolors means running `starter.py` again and committing its
  two outputs.

## Renderers

`image` is drawn by `components/Background.svelte` itself, because it is
what most people see on the first frame. Every other renderer draws a style
the app ships (`DrawnStyle`, whose pictures are `DrawnPicture` parameters)
and is registered in three places, kept apart so nothing extra loads at
launch:

| Where | What |
|---|---|
| `lib/backgrounds/resolve.ts` | its id in `DrawnRenderer`, and a type for its parameters (`DotsParams`, `AsciiParams`, `GradientParams`, `AnimatedGradientParams`, `WashParams`) |
| `lib/backgrounds/renderers.ts` | the loader for its component; `Background.svelte` loads it the first time a setting needs it |
| `lib/backgrounds/controls.ts` | its thumbnail in `drawnThumbnail`, which loads with the pickers |

Dots and ASCII each draw their own scenes. A scene is layers from far to
near, each a skyline, and a sky. ASCII's five are in
`lib/backgrounds/scenes.ts`: it outlines each skyline in characters and
leaves the ground mostly open. Dots' twelve are in
`lib/backgrounds/dotScenes.ts`: it draws a scene as halftone, where a
dot's size is how dark the scene is at its place, and a scene may also
have a figure in front of every layer (a tree, a rocket). The five scenes
both styles have share their ids. A new ASCII scene goes in `SCENES` and
`SCENE_TITLES` in `builtin.ts`; a new Dots scene goes in `DOT_SCENES` and
`DOT_SCENE_TITLES`.

The washes (`wash`) are a gradient in a theme color (`--wash-<tint>` in
`themes.css`) and never move, so `WashField.svelte` is a plain element and
does not use `DrawnField`. The pickers list them under Plain and never as
a style of their own: a picker that names styles reads `background.listed`,
which leaves the washes out, and Setup offers no tints.

Gradients (`gradient`) are soft fields of color under a fine grain, in
`lib/backgrounds/gradients.ts`: a ground that changes from top to bottom and
a few blurred ellipses on it, placed as fractions of the picture's width and
height. Each gradient carries its own colors for Light and for Dark, mid
tones in Light and deep ones in Dark, so the theme's ink reads over both.
They are a picture's colors and follow no theme token. A gradient never
moves and fills the card with no fade (`isStrip` in the store), so
`GradientField.svelte` draws it once for a size, a theme and a
picture and does not use `DrawnField`. A new gradient goes in `GRADIENTS`,
in `GradientId` and in `GRADIENT_TITLES` in `builtin.ts`.

Animated gradients (`animated-gradient`) are broad soft fields of color
that run into each other and drift slowly, under a film grain, in
`lib/backgrounds/animatedGradients.ts`. Each is five colors for Light and
five for Dark, a ground and four that fold over it, plus the angle its
bands run at, how far they are drawn out, and a seed for its place in the
noise. A WebGL fragment shader draws the field at most 640 pixels wide and
the canvas scales it up, which loses nothing because the field has no
edges. The grain, the still style's tile in two layers, goes on at full
size after. One WebGL canvas serves the window and every thumbnail, and a
web view without WebGL gets a still wash of the same colors.
`AnimatedGradientField.svelte` moves through `DrawnField` like Dots and
ASCII, and like a still gradient fills the card with no fade. A new one
goes in `ANIMATED_GRADIENTS`, in `AnimatedGradientId` and in
`ANIMATED_GRADIENT_TITLES` in `builtin.ts`.

A thumbnail is drawn in the appearance it is asked for (`thumbnail` in
`controls.ts`), which need not be the one on screen: a look's card in
Settings shows its background in the look's own theme. A canvas cannot
resolve a CSS variable, so the stills read their colors through
`lib/backgrounds/tokens.ts`.

A renderer must:

- **Draw both appearances.** Follow `appearance` from the store; a theme
  change redraws at once.
- **Fill its layer.** `Background.svelte` sizes it (see "Where a picture
  goes").
- **Cost little while it moves.** The glass over the picture (the home
  tiles, the corner button) blurs whatever is under it, and a frame that
  changes makes the blur redraw. Draw at most 20 frames
  a second, 10 while another app has the focus, nothing while
  `document.hidden`, and one still frame under `motion.reduced`.
  `components/backgrounds/DrawnField.svelte` does all of this: a renderer's
  component hands it a draw function and the moment for the still frame, as
  `DotsField.svelte` and `AsciiField.svelte` do.
- **Draw a thumbnail** for the pickers, in the current appearance: a still
  of the same draw function (`dotsPreview`, `asciiPreview`).

## Where a picture goes

The picture shows on a new chat, and behind the Inbox when nothing is
waiting on you. Chats and other pages show none, and neither does a new
chat in the side pane.

- **On a computer** the main card draws it while the main view is a new
  chat (`.window-scene` in `SplitContainer`), under the view, so the
  sidebar and the side card stay on the plain desk. It fades in when the
  main view becomes a new chat and out when the chat begins or another item
  takes its place, and it stays mounted so it does not load again. When the
  window opens it settles out of a slight zoom, once.
- **In the side pane** a new chat is plain paper: no picture, no skill
  view behind it and no picture button (`pictured` in `ChatView`).
- **On the phone** the new chat draws it itself (`home-scene` in
  `ChatView`), with a second copy under the keyboard.
- **The Inbox** draws it behind its empty list when nothing is waiting on
  you (`InboxView`).

The picture stands along the card's bottom edge, 44% of its height
(`--strip-height` on `.window-scene`), fading up into the paper under
`--window-scene-mask`. The fade is the top third of the strip and the rest
is the picture in full. A picture whose manifest says `fade: top`
(Watercolors, painted with the top unpainted) and the drawn styles with
marks (Dots, ASCII, the washes) stand there (`isStrip` in the store). A
gradient, still or animated, is the exception: it fills the card with no fade. A new style of
pictures must be painted or cropped for the bottom edge, or it is not
offered (`isOffered`).

`Background.svelte` still has a branch that fills the card with a picture
that lacks `fade: top`, cropped around its `focus`. No offered style uses
it, and a dated TODO at `isStrip` covers removing it together with
`onScene`.

Words that stand on the background without glass (the headline, the notes
line) use `use:onScene` (`lib/backgrounds/onScene.svelte.ts`), which sets
an ink that reads over a picture that fills the card. Give it to anything
new that stands there.

## Adding a style

### An image pack

1. Lay the source out as `<source>/new-chat-light/<collection>/<name>.<jpg|png|webp>`,
   with `new-chat-dark/` beside it when each picture has a night version.
   With no dark folder, each picture's dark version is the light one dimmed.
2. Build it: `python3 tools/backgrounds/build.py --style <id> --title "<Name>" --source <dir> --out <styles dir>/<id>`,
   with `--prompts` when a prompts file holds the titles. When the dark
   folder's pictures are different places, the tool proposes pairs in
   `tools/backgrounds/pairs/<id>.tsv`; check them in `review.html` and fix
   the file. Pictures are AVIF at 1792 and 896 wide.
3. Package every style: `python3 tools/backgrounds/package.py --styles <each style dir> --out <dist dir>`.
4. Upload the new archives to the bucket under `backgrounds/`, then
   `catalog.json` last ([deployment.md](deployment.md)). A server that has
   the style updates to a rebuilt archive on its own.

### A drawn style

1. Write the renderer: a draw function of the time alone, so a frame needs
   nothing from the one before; a component that takes `params` and
   `appearance` (`DrawnProps`) and gives the function to `DrawnField`; and a
   still of the same function for the thumbnail.
2. Register it in the three places under Renderers.
3. Add its manifest to `lib/backgrounds/builtin.ts`: collections of
   pictures, each a set of parameters.
4. Check it under Reduce motion, in a hidden window, in both appearances, on
   the phone, and against the bundle budget ([performance.md](performance.md)).

### A video loop

A picture of an image style can move: its version for an appearance names a
`loop`, a video by format (`mp4`, `webm`) as a path beside its `files`. The
renderer stays `image`, and the `files` are the loop's still. An app that
does not read `loop` shows the still.

1. Put the video in the source beside the picture, with the same name
   (`<name>.mp4`, `.mov` or `.webm`), or alone, when its first frame is the
   still. A still given beside it should be that frame, or the picture jumps
   when the loop fades in.
2. Build and package as for an image pack. `build.py` encodes each loop with
   ffmpeg as H.264 MP4 at 20 frames a second, at most 1792 wide, with no
   sound, and marks the picture `fade: top`, since a video has no
   transparent edge: it stands along the bottom edge and the strip's mask
   fades its top. A dimmed dark version plays the light one's loop, dimmed.
   `package.py` puts the loops in the archive.

`Background.svelte` plays the loop over its still and fades it in once it is
playing. The still shows while the loop loads, under Reduce motion (no
`<video>` is made), and wherever the loop cannot play, such as a phone in
Low Power Mode. The loop pauses while the window is hidden. It plays at the
rate it was encoded, 20 frames a second, also while another app has the
focus, where a drawn style drops to 10.

A browser asks for a video in byte ranges; WebKit (Safari, and the Mac and
phone apps) asks for its first two bytes, then the rest. A route that ignores
the range sends the whole file each time, and on a phone a large file sent
that way can stall. The file route (`GET /api/backgrounds/files/...`) and a
view's files stream from disk through `server/api/ranged.rs`, which answers
the range with 206.

A skill's view can play a loop too. Its page loads the pictures, videos and
fonts in its skill's `assets/` folder as `assets/<file>`, and nothing else
there, because the view's files answer anyone who can reach the server. Its
CSP allows media from the server. The view keeps the rules above itself:
`<video src="assets/<file>" muted loop playsinline autoplay>` over an image
of its first frame, and no video under `prefers-reduced-motion`.

## Rules every style keeps

- **Nothing to unlock, count or collect.** No "new" marks, no count of
  pictures seen, no streaks. Home is seen every day, and its picture should
  never ask for attention.
- **No mark of where a style comes from in the pickers.** A card may say its
  size and its download progress; where it comes from is in the manual.
- **Plain stays first.** Someone who wants nothing behind a chart can have
  nothing, and No tint is the first card under it.
- **The apps load pictures from the server only.** A catalog preview must be
  a `data:image/` URL; the server drops anything else.
