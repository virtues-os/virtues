# Design system

This file is the Virtues design system: its tokens, materials, shell, page
grammar, primitives and prohibitions. It is the only design document. The
app renders it at `/design`, with the live parts placed in it (see
[How /design works](#how-design-works)).

The app stores one person's mail, money, health and days. It should look
calm and finished, because people have to trust it with that. Jittery
accents, cramped boxes and alignment that is a pixel off make it look
unfinished.

Order of precedence: the owner's instructions, then this file, then taste.
Check every claim here against the code before you build on it. When this
file and the CSS disagree, the CSS is what ships and this file is the bug.
Every number below was read off the tree on 2026-11-17, and those in
[Motion](#motion) on 2026-12-11.

### How /design works

`/design` is a page in the app (`DesignView`) that renders this file, read
from the repo at build time. Editing the file is editing the page.

- **A token named in backticks shows its current value beside it** on the
  page, read from the cascade and read again when the theme changes. When
  the text claims one number and the chip shows another, the text is stale.
- **A specimen is a file named `<Name>.specimen.svelte`, kept beside its
  component**
  (`Button.specimen.svelte` next to `Button.svelte`), found by
  `lib/design/specimens.ts` with no list to maintain. A fenced block with
  the language `specimen` and the file's name, and nothing inside, places
  it here. The page names any specimen this file does not place, and any
  block whose specimen does not exist.
- **A new primitive gets a specimen and a block in the same change.** A
  primitive nobody can see gets rebuilt by hand in the next view that needs
  it.
- The sun and moon in the page's toolbar preview Light and Dark without
  saving. Leaving the page puts back the theme you chose.

---

## Who it is for

Every visual decision is made for the five personas in
[personas.md](personas.md). The two primaries set the default.

| Persona | What the design owes them |
|---|---|
| Narrative seeker (primary) | Reading text in the serif at a comfortable measure. Words lead, chrome recedes. |
| Quantified self (primary) | Charts and tables in the reply and on the page, in the same tokens as everything else, with tabular figures. |
| Tech prosumer | Craft at the last few pixels: motion, glass, alignment, nothing a pixel off. |
| Recovery | No streak you can break, no nag about a lapse, no overdue alarm, anywhere. Counts are fine. |
| Data sovereign | Nothing on screen marks work as on or off the server. Where data goes is written down in the manual and [privacy-boundary.md](privacy-boundary.md). |

When you report or review a design, say what each persona gets from it,
primaries first.

---

## Themes

**There are two themes and a switch.**

| Setting | Theme | Notes |
|---|---|---|
| Light | Oxford | The default. `DEFAULT_THEME` in `virtues-registry` must match `DEFAULT_THEMES.light` in `lib/utils/theme.ts`. |
| Dark | Asgard | Near-black and near neutral, with bright main text, two cool grays below it and quiet hairlines. The glass and the painting stay. Derived from the same tokens, never ported from a reference. |
| Match system | Oxford or Asgard | Follows `prefers-color-scheme`. |

```specimen Contrast
```

The tokens below live in `apps/web/src/themes.css`. A BASE `:root` block holds
the values every theme starts from; Oxford's block applies to `:root` as well,
so Light is the default, and Asgard's blocks override them for Dark. A theme name stored before the cut
lands on Light or Dark by its darkness (`RETIRED_THEMES` in `theme.ts`), so
nobody on a dark theme is dropped onto a white page.

A design is checked in Light and in Dark. Nothing else needs checking.

---

## Tokens

All tokens live in `apps/web/src/themes.css`. `app.css` registers the fonts
and holds the few app-wide rules (the focus reset, the Glass setting, the
selection color).

**Write the `--color-` spelling in a component.** `themes.css` defines raw
values (`--surface`, `--border`, `--primary`) and bridges them to Tailwind
through `@theme inline` as `--color-surface`, `--color-border`,
`--color-primary`. Both resolve. The bridged name is the one the rest of
the tree uses and the one a Tailwind utility maps to. Raw names belong
inside `themes.css` only.

### Color

| Role | Token | Use |
|---|---|---|
| Desk | `--desk` | The window's ground, behind the cards. |
| Page | `--page` | A card: the pane you work in. |
| Ink | `--color-foreground` | Text, and the fill of the page's one primary `Button`, with the surface as its words. |
| Muted, subtle | `--color-foreground-muted`, `--color-foreground-subtle` | Secondary text, captions. Three inks, no others. |
| Hairline | `--color-border` | A framed block's edge. Decoration, held to no contrast minimum. |
| Field edge | `--color-border-field` | A text field's edge at rest (Input, Textarea, SearchField). It shows where a field is, so it holds 3:1 against the page in both themes. |
| Accent | `--color-primary` | Means *now* or *pressable*. The person picks it (see [Accent](#accent)). |
| Status | `--color-success`, `--color-warning`, `--color-error`, `--color-info` | A state a person can act on. |

```specimen Colors
```

**One accent, with two meanings.** `--color-primary` is the only color a page
carries, and it means *now* (a live marker, today's bar, the open clip) or
*pressable* (a link, a text action). It is never a rule, a fill for
decoration, a border for emphasis or a button's fill, and it never marks
where work ran. The page's one filled `Button variant="primary"` is ink, as
the website draws it: dark on Light and light on Dark, whatever accent the
person picked.

### Accent

The person picks the accent in Settings, Appearance, from seven swatches: Navy
(the default), Blue, Indigo, Purple, Pink, Teal and Graphite (`ACCENTS` in
`lib/utils/theme.ts`), or chooses their own color from the last swatch,
which opens the system color picker. It is saved on the profile beside the
theme (`ui_preferences.accent`, a swatch id or a `#rrggbb`), cached for the
pre-paint in `app.html`, and set as `data-accent` on `<html>`.

- **Each swatch is tuned twice** in `themes.css`, as `--accent-light` and
  `--accent-dark`, so links and the filled button's label clear AA on the
  page in both themes. Light's `--primary` reads `--accent-light` and Dark's
  reads `--accent-dark`. Hover, press and the tint are mixed from it, so a
  swatch is one value per theme.
- **A chosen color is fitted to both themes.** `tuneAccent` keeps its hue
  and saturation and moves its lightness: darker until it clears 4.6:1 on
  Light's page, lighter until it clears 7:1 on Dark's, where the swatches
  sit. A color that already clears is kept. Both tunings are set on
  `<html>` as `--accent-light` and `--accent-dark` with
  `data-accent="custom"`.
- **No red, green or amber swatch.** Those mean danger, success and warning,
  and an accent in one of them would make a link read as a state. A person
  may still choose one of their own.
- Every swatch is a plain `[data-accent]` rule as well, so an element can
  show a swatch other than the chosen one: the picker's dots and the
  specimen below do this.

```specimen Accents
```

**Do not use color to suggest a category that does not exist.** A hue on a
lane suggests a relationship the data does not have. Separate lanes by form
and weight.

**Semantic color appears only on a state a person can act on.** A neutral
fact keeps `color: inherit`. A warning is different from an error: a run that
stopped at its budget did what it was told and should look paused, not
broken.

**State a condition once**, in one place, in one style. A row that is broken
gets one small mark, not a red border, a red fill and red text.

**Never hardcode the ink on a filled control.** Use `--color-surface` or
`--color-background`, never `white`: in Dark the accents are light, and white
on light vanishes.

**Color literals stay in `themes.css`.** A chart's own paint is the exception,
and even there the values are read from tokens. Canvas code, which cannot
resolve `var()`, reads tokens with `getComputedStyle` and keeps a literal only
as the fallback.

### Grays

Every gray in Light is neutral: the grounds (`--background`,
`--surface-elevated`, `--desk`), the borders and the washes have no hue of
their own, so the only color on a page is its ink and its accent. The inks
keep their navy.

Every gray wash mixes one pigment, `--wash-ink`, into whatever is behind it,
so it reads on any ground. On Light the pigment is a neutral near-black, so a
wash is a plain gray like the grounds and lines. A pigment with a hue tints
everything it touches: a warm one comes out beige on the white sheet. On Dark
it is white.

**A tinted block at rest uses `--fill-bg`** (6% on Light, 3% on Dark): a sent
message, an open card, a chip, a key cap. It is a wash, so it shows on any
ground, where the surface token would vanish on a ground of its own gray.
`--surface-elevated` is for a pane's own ground. On the sheet the two come
out within a step of each other.

The interaction ramp sits above the fill. Four steps, no others:

| Step | Token | Mix, Light / Dark | Means |
|---|---|---|---|
| Rest | | 0% | nothing |
| Hover | `--hover-bg` | 4% / 5% | the pointer is here |
| Selected | `--active-bg` | 7% / 9% | where you are |
| Press | `--press-bg` | 10% / 12% | held down, only while pressed |

```specimen Ramp
```

The steps on Light are light on purpose, so a chosen row stays quiet beside
its text. Hover is lighter than the fill, so a block that rests on `--fill-bg`
must not change to `--hover-bg` under the pointer: it would get lighter.

**Never use a surface token for an interaction state.** `--surface-elevated`
is one fixed color, so on a ground of the same gray it is no step at all,
where a wash is a step off whatever is behind it. That bug shipped twice:
dead hovers across 39 rules, and an active tab drawn white on white. **Never
use an interaction step for a block at rest** either: a block filled with
`--hover-bg` sits next to one filled with `--fill-bg` as a second gray. The scrollbar's thumb is on the same ramp at 28% on Light and 22% on
Dark, with no track.

### Type

Four faces, all self-hosted `woff2` in `apps/web/static/fonts/`. A box runs on
a LAN with no guaranteed egress, and the kiosk is Linux, so no face may be a
CDN or a system font.

| Token | Face | Cuts | For |
|---|---|---|---|
| `--font-serif` | EB Garamond | 400 only | Reading text and titles. |
| `--font-serif-ui` | EB Garamond UI | 400 only | The serif in a row beside an icon or a control. |
| `--font-serif-lead` | EB Garamond Lead | 600, Latin only | The first word of a day's Abstract, and bold in a chat reply set in the essay layout. Nothing else. |
| `--font-sans` | Avenir | 400, 500, 700 | The chrome: labels, buttons, menus, captions. |
| `--font-mono` | IBM Plex Mono | 400, 500, 600 | Code, and a chart's own labels. |
| `--font-hand` | Nothing You Could Do | 400 | The owner's notes in a day page's margin, and nothing else. |

**The scale has seven steps.** Every font size in the app is one of them.

| Token | Face | Used for |
|---|---|---|
| `--text-title` | serif | A page title. |
| `--text-heading` | serif | A section title, a step's heading. Also `--md-h2-size`. |
| `--text-lead` | serif | The box's line: a list row, a card's question, a caption under a chart. |
| `--text-body` | serif or sans | What you read and what you type. |
| `--text-label` | sans | A row, a button, a link, a menu item, a field. Also `--chrome-label-font-size`. |
| `--text-small` | sans | A label, a quiet verb, a note, a date, a chart's readout. |
| `--text-caption` | sans | A tab, a group heading, a hint. |

```specimen Type
```

A chart's SVG may set its own tick and lane labels below 12px. Nothing else
may. The markdown sizes (the `--md-` tokens in `themes.css`) are the one definition both
the page and the editor read, which keeps the editor WYSIWYG; they take their
values from this scale.

Today about 20 distinct sizes are written as literals in `.svelte` files,
most often 13, 12, 14 and 15px. Moving them onto the scale is open work, and
`design-lint.sh` does not count off-scale sizes yet.

**Weight never signals state.** A selected row changes fill and ink, never
weight: a bolder label is a wider one, and everything beside it moves.

**Sans text is regular weight.** Labels, titles, buttons and rows in the sans
stay at 400, and hierarchy comes from size, ink and the serif. The heavier
sans faces are for bold inside written content (`--prose-strong-weight`), not
for interface text.

**Two text styles per surface at most**, a title aside. A surface that needs
a third usually has too much on it.

**A section heading is larger than the rows under it.**

**Figures are tabular** (`font-variant-numeric: tabular-nums`) wherever
numbers sit in a column or update in place.

All text uses grayscale antialiasing (`-webkit-font-smoothing: antialiased`
on `html`).

#### The serif has one weight

There is no bold serif and no italic serif. EB Garamond has an italic and we
don't ship it. Ask the serif for `font-weight: 700` and CSS returns the one
cut with no warning. Ask for italic and the browser slants the roman, which
looks like what it is. A serif hierarchy is set with size, ink and space. A
proposal for a second weight is a new font file and a change to this file,
not a CSS change. `design-lint.sh` (`serif-impossible`) counts any bold or
italic asked of `--font-serif`.

`--font-serif-lead` is its own family so that the 600 cut is reached only by
name. Inside `EB Garamond` it would be handed to every `<strong>` and table
header that asks the serif for bold. The essay layout's reply bold names it
on purpose: a reply's bold lead-ins are how it is scanned, and in the regular
cut they read as plain text. The owner chose this on 2026-11-21.

#### Two serif tokens for one font

EB Garamond declares ascent and descent of 1.007 and 0.298, which leaves
centered letters visibly low beside an icon. `EB Garamond UI` is the same
file registered with corrected metrics (0.943 and 0.290), so the cap band
lands on the center line. Use `--font-serif-ui` in a row and `--font-serif`
in prose: the correction in prose would move the first baseline across the
wiki and pages. The derivation is the comment above the registration in
`app.css`.

#### Center text by its capitals

Where one line of text sits in a box beside an icon or a button (a field, a
row, a composer, a button's label), center the capitals: the middle of the
band from the top of a capital to the baseline goes on the box's middle
line. This is how Apple centers text in its controls. Lowercase letters then
sit a little low, and that is expected. Centering the lowercase, or all the
ink, leaves capitals and tall stems (A, k, d, t) looking high.

Measure it, since the line box does not show it: put a zero-height
inline-block at the start of the line to find the baseline, and take the cap
height from `measureText('A').actualBoundingBoxAscent` on a canvas in the
same font. Move the text with the box's top and bottom padding, keeping
their sum, so the box's height does not change. In Avenir at 16px the
capitals center with even padding.

#### In the chrome

The app is drawn with two faces: `--font-sans` for text and the chrome,
and `--font-serif` (with `--font-serif-ui`) for titles. Code is always
`--font-mono`.

Settings, Appearance has a Body font (sans, serif or mono) and a Heading
font (serif, sans or mono), kept in this browser
(`stores/pageDisplay.svelte.ts`). They apply to the whole app: pages, chats,
the wiki, the sidebar, tabs, menus and Settings itself. The store sets the
two tokens themselves on the root, so a surface follows by using the tokens
and never names the setting. Use `--font-sans` and `--font-serif` in new
code; a literal family name opts a surface out.

The faces have different x-heights at one size (Avenir 0.468, EB Garamond
0.405, IBM Plex Mono 0.516), so a face that takes another's place is a
second registration of the same file with `size-adjust` (app.css): 'EB
Garamond Text' and 'IBM Plex Mono Text' in the sans's place, 'Avenir Title'
and 'IBM Plex Mono Title' in the serif's. No size changes anywhere, and the
swapped text reads as large as what it replaced. 'EB Garamond Text' answers
every weight with its one cut.

Text size (small, medium, large) is for reading text: pages, chat replies
and wiki articles. Labels and menus keep their size. The preview on the
Appearance page (`LabPreview`) is home, so it shows the two fonts and not
the text size, which home has no reading text to show.

#### The Avenir license is unresolved

Avenir is a commercial Monotype face. EB Garamond and IBM Plex Mono are OFL.
The repo has no license information for the three Avenir files either way,
and only a human can settle it. Until then, don't add weights, don't copy the
files into another product, and don't remove them: swapping the sans is a
design decision.

### Spacing

**A 4pt grid, set mostly in eights.** Gaps between blocks are 8, 12, 16,
20, 24, 32, 40, 48, 56 or 64px; 4px is for the inside of something small,
such as a chip. A turn opens 48px below the last. `design-lint.sh` counts any
padding, margin or gap in px that is not a multiple of 4 (`off-grid`), and
allows two exceptions: 6px and 22px.

**Page widths.** Three, in `themes.css`. A view declares the one it is
designed for with `Page`'s `maxWidth` or, when it lays out its own column,
`usePageWidth` (`stores/pageWidth.svelte.ts`), and sets the column's
`max-width` from the result. The person reading can change it from the width
button in the page bar. The choice is kept per kind of page on that device.

| Width | Token | Size | For |
|---|---|---|---|
| Reading | `--page-reading` | the reading measure | text and plain lists |
| Medium | `--page-medium` | 60rem | a page with a side column |
| Full | `--page-full` | the whole pane | grids, tables and list pages |

Settings is the one room with its own Reading column: `--page-settings`
(42.5rem), wide enough for a row's label, help and control side by side.
`SettingsPage` and the landing pass it to `usePageWidth` as `reading`.

Never cap a page column with a literal or a token directly: the page bar
can't change a width it doesn't know about. A measure inside the column (a
paragraph at 60ch, a dialog) is not the page's width and stays as it is.

**A page has one measure, and its padding lives on the outer scroller.**
Center the measure inside that padding, never pad from inside it, or two
pages that claim the same width start their text at different x. When a
layout responds to width, use a container query, not a media query: with
the side pane open the main view runs out of room, not the window.

### Controls

Every box you click is one of three heights, from `themes.css`:

| Token | For |
|---|---|
| `--control-h` | every control: a Button, an IconButton, a field, a select, the header's glass buttons |
| `--control-nested-h` | a control inside a card, a row or a field: a tab's ×, a row's ⋯, Copy code |
| `--control-touch-h` | a control on a touch screen |

Under `(pointer: coarse)` a Button, a field and a select grow to 44px
themselves. A field's text grows to 16px there too, because iOS zooms the
page into any field set smaller. An IconButton chooses its size
(`size="nested"`, `size="touch"`), since a nested one stays small and takes a
44px hit area around it instead. Sidebar rows are 32px with 2px between
them, so a row lands every 34px.

```specimen Controls
```

### Radius

| Token | Used by |
|---|---|
| `--radius-xs` | a drop line's end |
| `--radius-sm` | a box inside a box, such as a tab's × |
| `--radius-md` | a labeled button, a menu, a popover, a menu's rows, a sidebar row and its hover fill (`--card-radius`, `--sidebar-interactive-radius`), a side tab |
| `--radius-lg` | the main and side cards, the header's glass controls, a text field, the search field |
| `--radius-xl` | a card in the pane, a home tile |
| `--radius-full` | a pill: a badge, a chip, a toggle's track, the page bar's actions, home's row of places; and a circle for an `IconButton` |

The composer is the one exception today: `ChatInput.svelte` gives it its own
16px radius, which is off this scale. On a computer, while it is one row,
its ends are round (a 26px radius, half its height).

Since 2026-12-07 icon buttons, the page bar's actions and the row of
places under home's composer are pills, after the website's header. Home's
row has no edge at rest, like the website's header links: a wash and full
ink under the pointer. A labeled `Button`, a menu's rows and the sidebar's rows keep
`--radius-md`.

```specimen Radius
```

A radius is one of these, 0, or 50% for a dot. Write the token, not the
length.

### Elevation

**One shadow.** `--shadow-float` is on every layer that floats over a page:
menus, popovers, dialogs. Glass carries its own lift (`--lq-lift`), described
under [Glass](#glass). Nothing else casts a shadow: not a card in the pane, not
the chrome. A shadow is never mixed from the ink: on Dark the ink is light, and
the shadow comes out as a white haze.

**Separation goes whitespace, then a step of 3 to 5% lightness, then
elevation.** Stop at the first one that works. Do not reach for a 1px rule.

**Elevation is for things that float over the page.** A plane that fills the
screen, such as the phone's drawer, takes the page's own paint and gets its
depth from sliding.

### Stacking

**Anything that floats over a page or the app takes a step from the ladder.**
The ladder is in `themes.css`, low to high:

| Step | For |
|---|---|
| `--z-sticky` | a page's sticky bar, breadcrumbs, outline |
| `--z-dropdown` | dropdowns, menus, a field's list of matches |
| `--z-popover` | a ref preview, a selection popover, a hover note |
| `--z-page` | a full-screen page on the phone, and a page opened from it one above |
| `--z-overlay` | the sidebar's first row, the side pane's strip, side panels, the floating layer |
| `--z-modal` | dialogs, search |
| `--z-lightbox` | fullscreen media |
| `--z-context-menu` | the right-click menu, and `--z-context-submenu` one above it |
| `--z-tooltip` | tooltips and the label that follows a drag |

A neighbor of a step is a `calc()` from it. A scrim under its popover is
`calc(var(--z-popover) - 1)`, and a floating menu that opens over another is
`calc(var(--z-overlay) + 1)`.

**Order inside one component is a small plain number.** A placeholder over
its field, a marker over its line and a table's own pinned header only have
to beat their siblings. Do not give them a step from the ladder: a table
header at `--z-sticky` would tie with the page's sticky bar.

The setup flow numbers its own fixed layers below `--z-overlay`. The ladder
has no step for them.

### Motion

Motion is how the app feels in the hand. The bar is a control that answers
on the frame you press it, nothing you have to wait for, and anything moving
that you can catch halfway. The owner named Linear, Vercel and Family as the
feel to match (2026-12-10).

#### Should it move at all

Decide this before choosing a curve. Most motion that feels wrong should not
be there.

| How often you see it | Motion |
|---|---|
| Many times an hour: a shortcut, switching side tabs, typing, ⌘K | None, or an instant change. Switching tabs is one frame. |
| Several times a session: hover, press, a menu opening | Short, on the tokens below. |
| Rarely: a page opened from search, a first run | May carry more weight. |

**Motion needs a purpose.** It shows where a thing came from or went,
confirms a press, keeps your place while the layout changes, or says work is
running. Motion with none of these is removed, not tuned. An action you take
from the keyboard never waits on an animation.

#### Timing

The shell's tokens, always on `--ease-premium`:

| Token | For |
|---|---|
| `--motion-hover-in` | a hover coming on |
| `--motion-hover-out` | going off: instant on, gentle off, so running the pointer down a list leaves a short trail |
| `--motion-press` | sinking on press |
| `--motion-release` | springing back |
| `--motion-state` | a selection changing, a group folding |
| `--motion-enter` | a popover or menu appearing |
| `--motion-exit` | it leaving, on `--ease-exit`, which speeds up as it goes |
| `--motion-layout` | a pane resizing, a tab opening or closing |

```specimen Motion
```

Springs, for a control that moves to a new place:

| Spring | Where it is | For |
|---|---|---|
| `SNAPPY` (stiffness 450, damping 32) | `lib/utils/springEasing.ts`, also as `SNAPPY_CURVE` for Svelte and `SNAPPY_STYLE` for CSS | a fill gliding between choices, the sidebar's rows re-sorting. It reaches its mark quickly and passes it by a hair before it settles. |
| `--ease-glass` | `themes.css` | a pressed glass control coming back up. The one overshoot in the shell, for scale only, never for a size that moves its neighbors. |
| `--ease-sidebar` | `themes.css` | the sidebar opening and closing (below). |

- **Interface motion finishes within `--motion-layout`.** A spring is judged
  by when it reaches its mark, not by its settling tail.
- **Nothing arriving or answering eases in.** A curve that starts slow
  delays the moment you are watching. `--ease-exit` is the one curve that
  accelerates, and it is only for leaving. The fold in `HomePanel` still
  fades its rows in on a literal `ease-in`; it should be `--ease-premium`,
  as the same fold in `InThisChat` is.
- **Leaving is quicker than arriving.** What you dismissed is out of the
  way before you look for what is under it.
- **A new timing is a token.** Curves from an outside guide are not ours. A
  new one goes in `themes.css` in the change that first uses it, beside the
  ones above.

The sidebar opens in 240ms and closes in 200ms (`data-sidebar-motion` on
the root). Its glass moves on the same clock with no spring, and the row
labels fade in as the panel opens, 8ms apart. A panel that lands empty and
fills in later reads as slow.

#### Press and hover

A pressed control sinks a little, always to `--press-scale` (97%, as on
the website): an IconButton, the ∴, the header's corner buttons, a tab, a
pill. A row takes the press fill and keeps its size, because a wide row that
shrinks reads as a wobble; its glyph sinks instead and springs back. No
press goes below 95%: past that it reads as a bounce.

**A chosen thing is one fill that glides.** In a list, a menu, a selector
or a pill group, one fill moves to the row or option you are on, so a run
down a list reads as one motion (`lib/actions/glide.ts`, `PillTabs`,
`Segmented`). Coming from nothing lit, it fades up where it lands. See
[Interaction](#interaction).

**Hover is for a pointer that can hover.** On a touch screen a tap sets
`:hover` and leaves it on until the next tap elsewhere. The build wraps
every rule whose selector has `:hover` at its top level in
`@media (hover: hover) and (pointer: fine)` (`hoverGate` in
`apps/web/vite.config.ts`), so write `:hover` plainly and don't add the
query yourself. A `:hover` inside `:not()`, `:is()`, `:where()` or `:has()`
is not wrapped, because there it means "while not hovered" or "hovered or
focused", and the other half must still apply on touch.

#### Things that appear

- **A popover grows from what opened it.** `FloatingContent` and the
  context menu set `transform-origin` from their placement, so a menu under
  a button grows down from the button. A dialog has no anchor and grows from
  its center.
- **Nothing appears from `scale(0)`.** Start a little smaller, about 96%,
  with the opacity at zero. A thing that grows from a point looks like it
  came from nowhere.
- **A tooltip waits once.** `TooltipLayer` waits 800ms for the first one,
  then for 1500ms after one closes the next shows at once, so reading along
  a row of icons is not a wait per icon.

#### Interruptible

**Anything moving can be caught.** Click it again, press Escape while it
opens, point at another row: it turns around from where it is. A CSS
transition and a spring both do this; an `@keyframes` animation restarts
from its first frame. Use keyframes only for things that run on their own
to the end, such as the `Bone` highlight and the working pulse.

**A drag follows the pointer one to one**, and on release its speed decides
where it goes, not only its distance. A sheet flung down closes even when
it moved a short way.

#### Performance

**Animate `transform` and `opacity`.** They move on the compositor and
leave the page's layout alone. A width, a height, a top or a padding moves
every neighbor on every frame. The exceptions are where the layout itself
is what changes: the sidebar narrowing, a pane resizing, a fold opening,
and `clip-path` for a reveal.

#### Pages

**A page arrives rather than cutting** (`lib/tabs/arrive.ts`): when a tab's
page changes it rises a few pixels as it fades up, quickly enough that
opening still feels instant. A page opened from search comes up further, on a
soft spring. Home and a new chat keep still, because a fading ancestor cuts
glass off from what it frosts.

**Only work loops.** A page the AI is writing pulses until it finishes. A
loading web page turns a short arc in its tab and runs a line along the
header's rule. Nothing loops for decoration.

**Look for layout jumps.** A placeholder takes the real layout's shape. Pin
the height of anything whose contents swap. Don't start in a state you are
about to leave.

**Under `prefers-reduced-motion`, keep the information and drop the
travel.** A fade can stay; a slide becomes a fade. A CSS media block cannot
reach Svelte's JS transitions, so those zero their own duration.
`design-lint.sh` counts files that move something with no answer
(`no-reduced-motion`): a transition on `transform` or `all`, keyframes that
transform, or a Svelte transition not taken from `lib/utils/transitions`,
whose helpers already answer it. A color or opacity fade is not counted.

#### Checking motion

- Play it at a tenth of its speed (the Animations panel in the browser's
  developer tools). Look for a jump at the start or end, and for two things
  meant to move together that finish at different moments.
- Interrupt it halfway, every way it can be interrupted.
- Try it on a phone for anything you touch. A simulator does not show a
  stuck hover or a laggy tap.

Where an outside guide on feel disagrees with this file, this file wins.
The ones that have come up: a focus ring ([Interaction](#interaction)), a
medium or semibold label ([Type](#type)), a layered or second shadow
([Elevation](#elevation)), and its own easing curves.

---

## Materials

The window has three materials: the desk, paper and glass.

```specimen Materials
```

### Desk

`--desk` is the ground: #0A0A0B in Dark and #F2F2F0 in Light. The sidebar
stands on it with no panel of its own, and the cards stand on it. The cards
are the only raised surfaces.

The picture is not on the desk. It shows in the main card while the main
view is a new chat (`SplitContainer`), and behind the Inbox when nothing is
waiting on you ([backgrounds.md](backgrounds.md), "Where a picture goes"). It is in full color in Light; Dark dims it through
`--window-scene-filter`.

### Paper

The main view and the side pane are each a card, a sheet of paper
(`--page`) at `--radius-lg` (10px), standing `--window-air` in from the
window's edges and 10px from the sidebar (`PANE_GAP_PX`). With the side
pane open the two cards meet with no gap: the side card's left edge is the
one hairline between them, and the corners at the seam are square
(`SplitContainer`). The paper is #141415 in Dark and
#FFFFFF in Light, a step lighter than the desk, and a hairline
(`--card-edge`) draws the card's edge where the step is too small to show
it. A new chat keeps its paper, and the picture is drawn on it. A page that
fits its content draws its own narrower paper, and the card goes clear so
the desk shows either side.

**Reading text is always on paper, never on glass.**

### Glass

Glass is for the few things that float: the selected side tab, the corner
buttons, the home tiles, and on the phone its bars. The sidebar is not
glass, and neither is the ∴ at its top. It is one recipe, `.lq` in
`app.css` with its `--lq-` tokens in `themes.css`. Do not add a second
glass.

- **One density and one lift.** Every glass is the same. It is dense
  enough that a label stays readable over the picture, and a flat fill,
  because a gradient down a tall surface shows bands in Chrome. Dark's is
  denser than Light's. Most glass sits over plain paper, and in Light it
  keeps the paper's tone, a shade lighter, and shows its edge.
- The rim (`--lq-rim`) and the lift (`--lq-lift`) are set per theme in
  `themes.css`; Dark's are plainer than Light's.

**The Glass setting** (Settings, Appearance) is a switch, on by default and
kept per browser (`lib/stores/glass.svelte.ts`). On, every fill thins the
surface by its share times `--lq-see`, which `app.css` sets to 2.1. Off puts
`data-glass="none"` on the root, set before the first paint in `app.html`:
the fills become the plain surface and the backdrop filters go, and the rim
and the lift stay. `prefers-reduced-transparency` is the same as Off.

**A backdrop root turns glass into a flat tint.** Any ancestor with
`clip-path`, `filter`, `mask`, `opacity` below 1 or a `view-transition-name`
stops the blur at that ancestor. When glass looks too transparent, look up
the tree first.

The web can blur but cannot refract: Safari and WKWebView have no SVG
displacement in `backdrop-filter`.

---

## The shell

### Window header

The window's top row is the main header (`ActionToolbar`), the first row of
the main card. It is `--main-header-h` tall (`MAIN_HEADER_PX`, 48px), and
the cards stand `--window-air` down from the window's top edge. The
sidebar's first row and the side pane's strip stand on the main header's
line, so the ∴, Back and Forward, and the side tabs read as one row across
the window. That line is 37px down: the air, the card's 1px edge and half
the row. In the Mac app the traffic lights sit on it (`CENTRE_Y` in
`src-tauri/src/traffic_lights.rs`), so a change to the row's height or to
the air changes that constant too. They are drawn about 12pt across and
20pt apart whichever macOS SDK the app links (`PITCH` there): the macOS 26
SDK's own buttons are 14pt and 23pt apart, and the shell draws them smaller.
The air above the cards moves the window in the Mac app.

From left to right:

- **The sidebar's first row** (`WindowHeader`, `HeaderMark`), in the
  sidebar's grey, on the desk. The ∴ stands on the column of the
  rows' icons, and your assistant's name (the one set in Settings, Virtues
  by default) where their labels start, with no chevron. The name is a
  title, so it is set in the heading font (`--font-serif-ui`): serif when
  headings are serif, and whatever Settings · Appearance picks otherwise. That
  row opens the server menu (`serverMenu.ts`): your server's name ("Nick's
  server") with its version under it, which opens Updates, then Settings,
  Sources, Devices and Help. The menu is as wide as the sidebar's rows, and
  the list steps back behind it (42% and a 1px blur). At the row's end
  stand two icons: Search (⌘K) and Hide the sidebar (⌘B). In the Mac app,
  where the window's buttons take the start of the row, the ∴ is a square
  alone before those icons. In full screen macOS hides the buttons, and the
  row is laid out as in a browser. The row goes with the sidebar: hidden,
  the ∴ (a square with no name, its menu opening under it), Show the
  sidebar and Search move to the main header's left end, or to the start
  of the strip in tabs on top. Hidden
  completely, New stands beside them and opens what the sidebar's Create
  row does (`showNewMenu`). With the icons kept, Create is among them and
  the header has no New.
- **The main header** across the main card (see
  [Action toolbar](#action-toolbar)).
- **The side pane's strip** across the side card, while the side pane is
  open (see [Tabs](#tabs)).

### Sidebar

The sidebar stands flat on the desk, with no panel of its own. It is open
by default, for a new user too. Hidden (⌘B, Hide in its first row, or a
click on its edge), it leaves its icons by default, and the main header
starts with the icon that shows it again. Hiding narrows it on
`--motion-sidebar`, and the words fade out before its edge reaches them.

**The hidden sidebar's icons** (`SidebarRail`, `railMove.ts`). The door,
Create and Go to icons and your pins' icons stay on the desk in a column, flat, with no panel. They
are the open sidebar's own icons, moved there on `--motion-sidebar` with
no entrance of their own: they are measured before the change and slide
to their new places, and back on opening. A pin's tip carries its
shortcut (⌘1 to ⌘7), a pinned project's icon takes a dragged tab and
shows the same tint and flash as its row, and it carries the accent dot
when your server filed something new there. While they show, the window
takes the **top strip** (`.strip` on `SplitContainer`): the header row
runs across the window on the desk, the main header's rule goes, and the
icon column and the cards start under the row. The window's buttons never
move, and no card is cut around them. Right-click Show the sidebar, Hide
the sidebar or an icon to pick between Show icons when hidden, Show tabs
when hidden (below) and Hide completely, which leaves nothing on the desk
(`hiddenMenu.ts`, `sidebarState.hiddenStyle`, kept on this device).
Settings · Appearance has the same choice under Layout, and Setup's You
step asks "Sidebar or Tabs on top" on a desktop layout.

**Tabs on top** (`TabStrip`, `TabRow`, the `tabs` of `windowShellStore`).
The third hidden style is a strip of tabs across the window's top row. It
stands on the desk on the main header's line, so the window's buttons
never move, and the main card starts under it. From the left: Show the
sidebar, Search and Go to, the doors as icon tabs (the Inbox with its dot),
a thin rule, then the tabs, 172px wide, which share the room down
to 112px and then scroll with the edge they scroll toward faded. After
them, + opens the sidebar's Create menu, each thing in a new tab, and ⌘T
opens a new tab at once. Go to and + open their menus on hover, as the
sidebar's rows do. ⌄ at the right end lists every tab with Find a tab and
Recently closed (⇧⌘A). A tab is any main item and keeps its own Back and
Forward. Opening something that is already a tab selects that tab, and a
door picked again goes back to its front page. Closing a tab
changes nothing else. Recently closed keeps the last ten, main and side,
across restarts, and ⇧⌘T reopens the newest where it was. A closed web
tab's page is suspended at once, so it comes back with its Back list.
While the strip shows, the main header has no lead block. With the
sidebar shown the tabs wait as they were and the main view works as
above. In tabs on top, ⌘W, ⌘1 to ⌘9, Ctrl-Tab and ⇧⌘[ ] are a browser's
keys (`when` on the shortcut), ⌘-click opens a new tab and ⌥⌘-click opens
beside (`lib/tabs/opening.ts`). The side pane's strip draws its tabs with
the same `TabRow`.

**The tab you are on joins the main card** (`joined` on `TabRow`). The
strip stands on the card's top edge and reaches 1px into it. The tab you
are on is 34px tall, in the card's paper, with the card's edge along its
top and sides, and its feet curve out into the card's edge on both sides.
It reads as the top of the card under it, so it has no glass. The other
tabs keep their pill on hover, level with its middle, with a short line
between two of them. **A web page lends its color** (`tabs/pageTint.ts`).
In the Mac app a web page that names a color (`<meta name="theme-color">`)
gives it to its tab, the main header and the pins bar, as Safari and Dia
do. The ink turns near black where black reads better on the color, and
white elsewhere. A color near black or white keeps the card's edge on the
tab, as the card does. A page that names no color, and every Virtues page,
keeps the card's paper. On the same tab the color fades in, out and from
one site's to the next on `--motion-layout`, the tab's feet with it
(`--tab-paper` is a registered color). The old color stays 400ms after the
site changes, so two colored sites never flash the paper between them.
Switching tabs changes it at once. A dragged tab keeps its page's color in
the air. **Your pins are a bar under the main header** (`PinBar`), where a
browser keeps its bookmarks, in the same order as the sidebar's Pinned
group. A pin opens as a tab, or goes to the tab already showing it, ⌥⌘-click
opens it beside, and a pin to a site opens as a web page with the site's
icon. Pins that don't fit go under » at the bar's end. A pin you just made
grows in and shows the drop tint once, as its sidebar row does. The list is
kept on this device, so the bar is there on the first frame and the page
under it does not jump.
Every row stands 4px in from the column's sides with 8px of padding, so
the icons and the ∴ stand on one column.

**Only the selected row is bright.** Rows rest in the sidebar's mid grey
(`--sidebar-ink`). The row of the main item takes `--active-bg` and the
full ink (`--sidebar-ink-strong`). A door is the selected row while the
main view is its front page, and the Inbox stays selected on any of its
tabs and views.

Rows are `--sidebar-interactive-height`, 4px apart. The column starts under
the sidebar's first row: the first door stands 4px under the ∴'s control
(`--chrome-tab-h`), as the rows stand to each other, so the ∴ reads as the
first row.

The sidebar is one list (`HomePanel`):

1. **Doors**: Inbox, Wiki and Skills (`DOORS` in
   `lib/stores/sidebarDoors.svelte.ts`). Each opens its front page; none
   lists its contents. Only the Inbox is shown until you arrange them:
   Wiki and Skills are in Go to, and Customize sidebar gives either a row.
   A profile with an arrangement saved keeps it. Tasks, Pages and
   Bookmarks have no door: the Inbox has the Table, Calendar and Map, and
   Go to lists Pages and Bookmarks. A door can be reordered and hidden on
   the desktop (drag, Alt and an arrow, or Move up and Move down in its
   menu), saved on the profile as `sidebar_doors`. Customize sidebar lists
   every door with a check beside the shown ones, and Reset to default.
   The last shown door cannot be hidden. The phone's bar is Chat, Pages
   and then every door in the same order, the hidden ones too, since the
   phone has no Go to (`DoorBar`). Each door is its icon alone, and the
   bar is a pill the composer's height. The composer above it is a pill
   too while it is one row (`ChatInput`).
2. **Create and Go to**: two rows under the doors. Each opens its menu
   beside it when the pointer rests on the row for 120ms, and the menu
   closes 220ms after the pointer leaves the row and the menu
   (`contextMenu.hoverOwned`). Such a menu leaves the page under it live.
   It takes the arrow keys, Home, End and Escape, a letter that starts one
   of its rows, and Enter once a row is reached, and none of them while
   the focus is in something typed in. A letter no row starts stays the
   page's.
   Going from one row's open menu to the other's keeps the one panel: it
   glides to the new row and size in 180ms and its rows fade in. The
   hidden sidebar's icons have the same two, opened the same way
   (`lib/sidebar/verbMenus.svelte.ts`). Pressed, by pointer, touch or Enter, the menu
   stays until a choice or a press elsewhere, with its first row reached.
   Create lists Chat, Page, Task and Project, and Web page (⌘T) in the
   Mac app, each with its shortcut, each opening in the main view. Create
   is the selected row while the main view is a new chat, which no Recents
   row stands for. Go to lists the places with no row: Wiki, Skills and
   Projects, then Pages and Bookmarks, then Today and Yesterday, and the
   Inbox first when its door is hidden (`goToMenuItems`). Wiki and
   Projects open their page on a click, and resting on them opens the
   wiki's sections or your projects. Menus go two deep and no further.
   In any pressed menu, Right on a row with a submenu moves the keys into
   it: the arrows, Tab, Home and End move through its rows, Enter chooses
   one, and Left or Escape goes back to the menu (`keys.ts`). A letter
   reaches the next row it starts, in the menu or in the submenu the keys
   are in.
3. **Pinned**: what you keep, of any kind, in your order
   (`lib/stores/pins.svelte.ts`), kept with Pin from a row's or a side
   tab's menu. Each row starts with its kind's glyph, a project's in its
   color, and has a pin over the end of its title. Alt and an arrow move
   a pin. A Recents row dropped on the head or among the rows is pinned,
   and a pin dropped in Recents is unpinned. With no pins the group is
   not drawn. ⌘1 to ⌘7 open the first seven pins, and holding ⌘ shows
   each one's number in place of its name (`KEYED_PINS`).
   - **Projects are pins.** The sidebar has no Projects group. Your server
     pins a new project as it is made (`pin_new_project`), you unpin it
     like any pin, and Go to lists every project. A pinned project's menu
     is the project's menu. It takes a dropped row or tab, which files it
     there: a row that can also be pinned
     is filed from the middle half of the project's row, and placed among
     the pins from its top or bottom quarter. When something is filed
     into a pinned project, or your server pins a new one, the pin shows
     the drop tint once for 900ms and is scrolled into view
     (`pinsStore.flash`).
4. **Recents**: what you were working on, sorted for the main item. The
   head names what it sorts for after its label: "Recents · Half
   marathon", the main item's project, or "Recents · Today" when the item
   has none. A filter in the head narrows the list to one kind, names the
   kind in the label ("Recent chats") and is remembered. The label opens
   every row (`/recents`, or the chats or pages list while the filter is
   on).
   - A pinned thing is listed once, under Pinned.
   - **A row starts with its kind's glyph** where a door's glyph stands,
     as on the phone (`kindGlyph`): a chat, a page, a project, a skill, and
     the globe for a web page. Earlier's rows do the same in quieter ink.
   - **Chats and pages**: chats in no project or in the main item's
     project, and pages (`lib/sidebar/recents.svelte.ts`). Rows related to
     the main item come first, then the rest, newest first by the later of
     their last change and your last visit. Related means filed in the main
     item's project (the project's own page, its chats and the things in
     it), and at most five more routes the server relates to the main item:
     linked to or from it, or naming a person it names
     (`lib/sidebar/related.ts`, `LINKED_MAX`, `getRelated`). A server
     without that read sorts by the project alone.
   - **Rows move only when the main item changes** (`lib/sidebar/earlier.ts`).
     They are placed 150ms after the last change to the main item or to what
     is related to it, so the rows move once, and keep their places until it
     changes again. A new chat or page joins at the top. While the pointer
     or keyboard focus is in the sidebar the rows keep their places, and
     they move when it leaves. A re-sort glides on the snappy spring
     (`SNAPPY_CURVE`, about 425ms), for the moves and for a row crossing
     between Recents and Earlier, and a row that joins without a partner
     fades in. Under reduced motion the rows change places without moving.
   - **Recents shows as many rows as fit**, up to ten. When rows have gone
     quiet, it keeps the newest of them until it shows five.
   - **Earlier** is the last row of Recents. A row nobody opened or changed
     for a day folds into it, unless it is pinned, related to the main item
     or on screen: the main item and a page open beside it count as opened
     while they show. Rows Recents has no room for are listed there too.
     Earlier opens in place, grouped by the day each row was last opened or
     changed (Today, Yesterday, a weekday, then a date), each row with its
     time, up to ten rows. It ends in Show all, which opens what the label
     opens.
     Whether Earlier is open is not remembered. Nothing in Recents or
     Earlier shows a count.
   - The row of the main item is the selected one, whichever surface has
     focus.

Every group folds from its label and the fold is remembered. A group with
nothing in it is not drawn.

Under the list, at the sidebar's bottom, stands **Feedback**
(`SidebarFooter`): a row with the word Beta at its end, which opens the
Feedback dialog. It is not a door: it cannot be hidden or reordered.

**The sidebar is quieter than the pane.** No borders, no fills of its own, no
badges, no rules. Type and spacing make the structure. Nothing in the sidebar
may be more prominent than the page.

**Hover fills the icon and the row.** Under the pointer and on the active
row the line glyph becomes its solid version (`SOLID_GLYPHS` and `fillable`
in `AtlasIcon`) and the ink comes up. The row under the pointer also takes
`--hover-bg`, an item and a section head alike (owner, 2026-12-02).

**A section head is a row.** Pinned and Recents are the height, corner and
type size of the rows under them, in quieter ink. A head whose group has a
page opens it from the row and folds from its chevron.

**The phone's menu is this list, drawn for the thumb** (`MobileDrawer`).
It lies under the view and shows when the view slides aside. The top row
is ∴ and the assistant's name, which opens the same server menu, and New,
which opens the New menu's four things and then Note, Photo and File into
the Inbox (`DrawerAdd`). Under it are Recents, with its pins, its sort and
Earlier as above, and then every active project. The rows are 44px with
their kind's icon, mid-gray, and the row of the open item is in full ink on
the wash. The rows are placed while the menu is shut and hold still while
it shows. The foot is one field, Search or ask. The menus open as the
phone's bottom sheet (`MenuSheet`). The menu has no doors, since the bar
has them, and no filter.

**The phone's Skills page is one column of cards of words** (`SkillsView`,
`SkillCard` with `compact`). Yours and Virtues span the page. A card has
no picture, so no skill's page loads in a frame: it is the name, with the
switch at its end for one that came with your server, then what the
latest run left or what the skill is for, in two lines at most, then when
it runs. A tap anywhere but the switch opens the skill. New skill is the +
in the top bar, and the page has no search field, since search is in the
menu.

### Tabs

The main view has no tabs. What you pick in the sidebar is the main item,
the main view shows it, and the window's Back and Forward step through the
items you showed (`lib/stores/window-shell.svelte.ts`). Each item keeps its
own page history, and Back walks it before it steps to the item before.

Tabs are in the side pane, the card on the right, and they belong to the
main item. Each main item keeps its own set: pick another item and the pane
shows that item's set, go back and the first set returns. Closing the pane
keeps its tabs. The toggle at the main header's end and ⌘\ open it again on
them, or on a new chat when the set is empty (`toggleSidePane`).

- **What opens beside**: Open beside in the menu of a row, a link or a
  mention (`openMenuItems`, with ⌘-click as its shortcut), ⌘-click on a
  project or Recents row, what you pick in search opened from the strip's
  +, and a page or a skill's view the assistant makes in a chat, which opens in that
  chat's side pane and opens the pane by itself (`openBesideChat`). A link
  inside the side pane opens there. A press in the sidebar or the main view
  acts on the main item. Opening beside leaves focus where it was, and
  something that is already the main item comes to the front there instead
  of opening twice (`openBeside`).
- **The pane's width** is 480px until you drag its edge, and at least
  320px. In a small window it narrows to leave the main view 360px. The
  width is saved in the browser with the rest of the window
  (`virtues-window-shell`).
- **The strip** (`WindowTabBar`) is the side card's first row, as tall as
  the main header and with the same rule under it. In the Mac app the
  window's one in-app browser tab stands first, under every main item. Then
  come the item's tabs, then +, and the pane's close at the right end. +
  opens search, and what you pick opens as a tab in the side pane
  (`search.into`). A right-click on + shows the new-tab menu
  (`newTabMenuItems`): Chat, Page, Task and Project, Today and Yesterday,
  the browser in the Mac app, and Go to. Each opens as a side tab, or comes
  to the front where it already shows (`openerOn`). On a
  clear card (a page that fits its content) the strip stands on the desk
  and draws no rule. The side pane never shows the picture: a new chat
  there is plain paper.
- **A side tab's menu** has Open here, Copy link, Pin and Close. Open here
  makes the tab the main item, as dragging it onto the main view does.
  Pointing at a tab opens its hover card (`TabHoverCard`) with the full
  title and its actions: Rename, Open here, Compact and Close.
- **A drag opens a thing where you let it go** (`SplitContainer`). A side
  tab dropped on the main view becomes the main item, and on the top strip
  it becomes a tab there (`moveToStrip`). A strip tab dropped on the side
  pane, or on the right of the main view while the pane is closed, opens
  beside and leaves the strip (`moveBeside`). The tab you are on gives way
  to its neighbor first, and the last tab you are on stays. A row dragged
  from the sidebar opens on the main view or beside by the same two zones.
  The zone under the pointer shows `--drop-tint` in its card's shape,
  square at the seam, and with the pane closed the side zone is as wide as
  the pane will be. A chat composer under the pointer mentions the thing
  instead, and a project page files a row into its project.
- **Keys**: ⌘⇧[ and ⌘⇧] step through the side tabs, and ⌘⇧T reopens a
  closed one.
- **The phone has no side pane.** It shows one view, and what would open
  beside opens in place.

Every tab is the same width whatever its title, 28px tall at
`--radius-md`, so the strip reads as a row of equal slots and a tab does not
jump when its chat names itself. The selected side tab is on glass (`.lq`).
In tabs on top the tab you are on joins the main card instead (see
[Sidebar](#sidebar)).
Tabs you are not on have no fill until you point at them. While the
main view has focus, the selected side tab dims its ink.

- **Switching tabs is instant.** Fill and ink change in one frame; only the
  hover fades.
- **Opening and closing a tab is one motion run both ways** on
  `--motion-layout`: the space opens and the neighbors glide aside, then the
  tab fades in; closing reverses it. Tabs already open when the window loads
  do not animate.
- **A crowded strip shrinks its tabs together**, down to their icons, then
  scrolls.
- **A tab carries the sidebar's marks.** A chat that is replying shows the
  working ∴ in place of its icon. A reply that landed in the background puts
  the unread dot on the icon's corner. A title that does not fit fades over
  its last 24px instead of ending in an ellipsis.
- **The strip's only tab hides its × until you point at it.** Shown at
  rest, it would offer to close the one page in the pane.

### Action toolbar

Every page on the desktop has an action toolbar along its top
(`ActionToolbar`, drawn by `TabContent` above every view, so no view lays out
its own). In the main view it is the main header, the window's top row. In
the side pane it is a shorter row under the strip.

The main header, from left to right:

- **Left**: with the sidebar hidden, the icon that shows it (⌘B), after the
  Mac app's traffic lights, then Search (⌘K) and New. In tabs on top the
  strip holds Show the sidebar, Search and Go to, and this block is gone. This New opens the
  same menu under itself, at its own width, and shows pressed as the
  sidebar's does. Then Back and Forward for the window.
- **Middle**: nothing. The empty row moves the window in the Mac app.
- **Right**: the page's status (`usePageStatus`), such as "Saving",
  "Offline" or "Couldn't save" (a saved page shows nothing), then what the
  page lets you do: controls handed over with `usePageActions`, then
  buttons from `paneActions.set`, two inline and the rest behind a `···`,
  then the page's width on a page that declares one (`usePageWidth`), and
  last the side pane's toggle (⌘\).

The header names no page, as a chat app's header does not. The page names
itself at its top: `Page` draws its title on every screen, and a view with
a heading of its own (a chat, a wiki page, a task, a skill) draws that. The
Inbox draws none, because its lit door says where you are. Its row is lit
in Recents too, and that row renames the page (double-click or F2) and
drags onto a project to file it or onto a composer to mention it. A wiki
page and a task's own page also draw the line above their heading
(`PageParent`), which names the nearest parent and opens the whole path as
a menu (`pathMenuItems`). Other pages draw no path: Back and the sidebar
take you up. The path a view publishes (`paneActions.setCrumbs`) still
tells Recents the item's project (`tabs/itemProject.ts`).

The Projects page switches between its List and its Graph beside its
title, and both views open on the same heading, so the switch stays where
it is.

On a new chat the main header keeps only Back and Forward and draws no rule,
so the new chat's card is one surface under its picture.

On a web page in the Mac app the header is the browser's one row, and the
page fills the card under it from edge to edge, its bottom corners the
card's own (`WebPageView`):

- **Middle**: Reload, which turns into Stop while the page loads (the two
  cross-fade), then the address (`WebBar`), at most 760px wide and centered
  so the header keeps room to move the window by. At rest the address is the site,
  centered; pointing at it brings up a fill with ⌘L at its end. A click or
  ⌘L slides the site to the left end on the controls' spring while the
  rest of the address fades in, the site in full ink and the path muted,
  all selected. Typing fills in the rest of a site from your history,
  selected. The list under the field starts with what Return does, lit,
  marked ↩, with the letters you typed in full ink, and ends with a search
  for your words. ⇧⌘C copies the link and the address says "Link copied"
  for a moment.
- **Right**: the Downloads button once there is a download, with a ring
  around its arrow that fills as the bytes come in, then the side pane's
  toggle.
- Holding or right-clicking Back or Forward lists the page's own history.
  A load that takes longer than 150ms runs a 2px accent line along the
  header's rule, and a load that fails says so on the page, with Try
  again. The address of the link under the pointer shows in a pill at the
  page's lower left corner, drawn by the Mac app's core.

The side pane's toolbar is 36px tall and shows no name, because the tab
above it names the page. It holds Back and Forward for that tab, the status
as a line of text, then the view's controls, Pin, and More, which holds the
page's actions and its width. More shows only when it adds something: a
view whose controls carry their own More gets none for the width alone.
While the side pane is open, the toolbar of the surface you are not in dims
until you point at it.

The status says the page's state, and for a skill which model slot runs
it. It never marks work as on or off your server.

The phone has no toolbar. There a page keeps its controls at its top too,
beside its title, and the chat keeps its corner button.

### Search

The palette (`SearchModal`) opens centered on the window, near the top, on a
blurred veil. What you pick opens in the main view, from ⌘K and every other
way in, except from the side strip's +, where it opens as a tab in the side
pane (`search.into`). Its rows, its commands, its settings rows and Ask
Virtues all follow that, and the footer says where: Return reads "Open
beside" from the +, and "Open" from everywhere else.
On the phone and under reduced transparency the veil has no blur.

### Glyphs

**The icons are Myna** (`@iconify-json/mynaui`, named `mynaui:…`). The shell's
own things keep their names in `AtlasIcon`'s table (`atlas:wiki`,
`atlas:pages`), and each name draws a Myna icon. `scripts/myna-icons.mjs`
bundles only the icons the source names, so write a name out in full: a name
built at runtime is not bundled. The icons named by code the first paint
loads come with it; the rest load just after it, and one drawn sooner holds
its space, empty, until it arrives (`Icon.svelte`). Older Remix and Phosphor names are mapped in
`lib/legacyIcons.ts`. Brand marks come from Simple Icons. The icons a person
picks for a page, chat or project come from Lucide (`lib/lucide.ts`,
`IconPicker`).

**Line icons render at 1.25px of ink.** `AtlasIcon` derives its stroke from
its size. Two glyph sizes: 14px beside 12px text, and 16px (`SHELL_GLYPH_PX`)
in rows and the header.

**Labels lead; icons support them.** A column of identical full-contrast
icons makes a sidebar look like every other sidebar. Sidebar icons rest at
half opacity (`--sidebar-icon-opacity`) and come up on hover and for the
active row.

The ∴ is the one filled shape in the chrome.

### Alignment

**One left edge.** Every icon in a column starts at the same x, and every
label starts at the same x. Near misses (12, 16, 20px) look careless even
when nobody can say why.

---

## The page

What is drawn inside a pane.

### One sentence per page

Every page has one sentence that states its purpose, written before anything
is drawn. Every object on the page either develops that sentence or supports
it with evidence. Remove anything that does neither.

The sentence may appear once, under the title, in the sans. It is the only
prose the page writes for itself. A row gets at most one line under its
title. **Do not write text to fill a slot.** A section with nothing to say
does not render.

### Framed and unframed blocks

**An unframed block is the box speaking; a framed block is where you
answer.** That is the page's only decoration, and it carries meaning. The
box's words are unframed: serif at the page's measure, flush on the paper.
Your turn is framed: `--color-surface` inside a 1px `--color-border` at
`--radius-xl`, because it is a surface you write on.

**Do not hand-roll a bordered box.** Use `Card`: one padded surface, or
`<Card list>` for rows divided by hairlines, each padding itself. A card marks
something you can act on. Do not use one only to group content.

### Page genres

Decide which grammar applies before styling anything.

- **The article**: the wiki's day, person, place, year. A centered title,
  one reading measure, sections that hide when empty, and margins either
  side for contents and notes. For reading, with no conversation on the
  page.
- **The room**: chat and the interview. The thread is the whole page. A
  picture sits inside the column at the measure of the words.
- **The tools**: Settings and the list pages. `Card` for surfaces,
  `UniversalDataGrid` for rows, and no furniture of their own.

### Sequence and progress

A sequence with state is numbered on the reading axis, as headings in the
thread (`1 of 4 · Connect AI`). Controls sit on their own line under the
words they belong to.

**Show progress as text.** `1 of 4` cannot be misread. A row of per-step marks
rendered as `— ——` and looked like a typo.

### Mounting

A component that computes its own phase is mounted once. A parent must not
remount it to change that phase, or the two chase each other.

---

## Primitives

The parts every page is built from. Each lives in `apps/web/src/lib/` and
should have a specimen on `/design` (`Popover`, `Page` and `Section`
do not yet). When a primitive exists, a page uses it: a hand-made
copy is a regression, however small.

"Today" is what the code does now. "Decided" is where it is going, and the
gap is open work.

| Primitive | Job | Today | Decided |
|---|---|---|---|
| `Button` | A labeled action. `primary` is the one action a page is for, at most one; `primary` fills with ink; `danger` destroys something and is never also primary; it is red ink and an edge at rest and fills only under the pointer, so it never looks like the primary. Its words are sans at 400, like every other label. `expanded`, `haspopup` and `controls` make it a menu or fold trigger. | `--radius-md`; 34px, 44px on touch. About 125 files, beside about 370 hand-styled `<button>`s, most of them rows, cells and swatches. | Kept. |
| `IconButton` | A button with no words. `label` is required and feeds `aria-label` and `title`. | `nested` 20px, `control` 34px (the default), `touch` 44px; ghost, secondary, danger. About 55 files. | Kept. |
| `TextAction` | A button with no box: a quiet link in `--color-primary`. `inline` keeps `font: inherit` mid-sentence. `expanded` and `controls` make it a fold's trigger. | About 80 files. | Kept. |
| `Input`, `Textarea` | Text fields with label, help and validation. | 34px, 44px on touch; 14px text, 16px on touch. 12 and 3 files, beside about 100 raw fields. | Kept; the raw fields move onto them. |
| `Switch`, `Select` | A toggle and a choice among named options. | `Select` (`lib/components`) is 34px on the field edge and opens a menu of `MenuItem` rows on `lib/floating`, with keyboard, typeahead and groups; `variant="bare"` sits in a sentence or an underlined form. No native `<select>` is left: it draws the operating system's menu, which ignores the theme. `Switch` lives under `settings/`. | Promote `Switch` to `lib/components`. |
| Checkbox | A box you tick. | None: `TaskCheck` and `TaskCard` each build `role=checkbox`, beside about 10 native ones. | Add one. |
| `Segmented` | Two to five exclusive choices in a row. | `lib/components/Segmented.svelte`, a radio group, used by Appearance, Data, You, the switch on a skill's page and Bookmarks. Four older builds remain (ContextViewPanel, DayPage, DisplaySettingsPopover, IconPicker). | Move the four onto it. |
| `PillTabs` | Tabs that choose what a list shows. | `lib/components/PillTabs.svelte`: fully rounded pills, the chosen one on `--fill-bg`, a tablist moved with Left and Right. Used by the Inbox's tabs and kinds, a project's kinds (All, Tasks, Records, Story), the Projects page's Active and Archived, and the Skills page's Yours and Virtues. `stretch` gives each tab an equal share of the row at 36px, as on the phone's Skills page. `scroll` keeps the row on one line that scrolls sideways and brings the chosen tab into view, as the phone's Inbox kinds do; the caller sets `--pill-tabs-inset` when the row runs out to the screen's edges. | Kept; a list's other tab rows move onto it. |
| `Chip` | A small label, filter or step. | `lib/components/Chip.svelte`: a filter button (`selected` is the selected wash), a step (`variant`: `primary` fills with ink, at most one in a row; `secondary` has an edge), a link in the accent, or a label on the fill. Used by Bookmarks and by the next steps under a chat reply (`ReplyFoot`). Beside it still: `Badge`, `LinkChip`, `ProjectChip`, `DataGridFilterChip`, `ref-badge.css`, and `.chip` in 13 files. | Move those onto `Chip`. |
| `MenuItem`, context menu | A row in a menu. A row with a `description` is two lines, label over a muted 13px line, with more padding than a one-line row (8px above, 9px below). | `MenuItem` in 22 files, the context menu and its submenus among them; the context menu positions itself (`contextMenu/fit.ts`). | One menu on `lib/floating`. |
| `Popover` | Anything anchored to a control. | `lib/floating` in about 24 files; about 15 overlays hand-build their own. | Everything anchored uses it. |
| `Modal` | A dialog. `DialogHost` draws confirm and prompt on it. | 16 files; SearchModal, MediaLightbox and MobileDrawer build their own. Its close is a hand-made 28px button, and it uses raw `--surface` and `--border`. | Close on `IconButton`, `--color-` tokens. |
| Tooltip | A name for something whose words are hidden or cut off. | `data-tip` through `TooltipLayer` (29), and the browser's `title=` (185). | `data-tip` only, and only where words are hidden. |
| `Card` | A framed surface. | 5 files. | Kept. |
| List row | One row in a list. | `.row` written about 188 times; `SettingRow`, `LinkRow`. `UniversalDataGrid` for list pages (19 files). | One row primitive; the grid stays for list pages. |
| Section label | The heading of a group of rows. | `Section` in 4 files; `.eyebrow`, `.group-label`, `.section-title`, `.kicker` in 26. | One label. |
| `EmptyState`, `LoadingState`, `ErrorState` | What a page shows when there is nothing yet. | Built on `StateBlock`; used in 1, 3 and 3 files, beside 26 hand-made empty states and the spinner icon placed by hand in 31. | Kept, and used. |
| `Bone` | A placeholder bar for content that has not arrived, laid out in the shape of that content. A highlight passes across it and rests; under reduced motion it pulses. | `lib/components/Bone.svelte`; used by `UniversalDataGrid`'s loading rows. | Kept; any new skeleton is built from it. |
| `Page` | The page frame and its width. | About 20 files. | Kept. |

### What they look like

```specimen Button
```

```specimen IconButton
```

```specimen TextAction
```

```specimen Input
```

```specimen Switch
```

```specimen MenuItem
```

```specimen Modal
```

```specimen Card
```

```specimen Badge
```

```specimen Chip
```

```specimen StateBlock
```

```specimen Bone
```

```specimen TooltipLayer
```

**On touch screens, enlarge the control itself.** Under `(pointer: coarse)`
a list row zeroes its own padding and the button inside it takes that
padding, so the 44pt floor is cleared by the thing you press. An inline prose
link is the one exception: a 44pt box around it would swallow taps on the
lines above and below.

---

## Interaction

- **No focus rings**, from the browser or from a component. The global
  `:where(:focus, :focus-visible)` reset is in `app.css`. Focus still moves
  and the keyboard still works.
- **A row that names a destination navigates to it.** A chevron beside it
  expands. Two hit targets.
- **No control that goes where you already are.**
- **The sidebar keeps the arrow cursor.** Its rows, menus and header tools
  show the hover fill and no pointing hand, as in Claude, ChatGPT and the
  macOS sidebar. The text cursor stays on rename fields and the resize
  cursor on the sidebar's edge. Since the fill is then the only sign of the
  target, the sidebar's rows share one fill that glides to the row under
  the pointer (`lib/actions/glide.ts`); coming from outside the list it
  fades up in place. The context menu, its submenus and `Select`'s list
  use the same fill, which follows the menu's focus from the pointer or
  the keyboard; their rows draw no hover fill of their own there.
  `Segmented` does the same for its choice: the picked option sits on one
  thumb that slides to the new one. The top row takes the same fill,
  drawn at the height of Search, New and Hide beside it.
- **A control's glyph previews its action under the pointer.** The panel
  glyph's divider slides the way the panel is about to go (`PanelGlyph`):
  on Hide the sidebar, Show the sidebar and the side pane's toggle, which
  draws its divider at the right edge.
  It runs once per hover and never loops. The ∴ itself stays still under the pointer.
- **Modifier hints wait for a bare accelerator**, never for a key held alone.
  ⌘⇧4 holds ⌘ for as long as it takes to drag a screenshot.
- **Reveal-on-hover has a keyboard path and is visible on touch.** HTML5
  drag events don't fire on touch, so every drag has a keyboard equivalent
  (Alt and an arrow) and a menu equivalent.
- **Tooltips only where words are hidden or cut off.**

### Drag and drop

Every drag uses the same marks, from `themes.css`:

| Token | For |
|---|---|
| `--drop-line` | where a dragged thing will land between others |
| `--drop-line-width` | that line, with a 1px radius |
| `--drop-tint` | a thing or zone that will take the drop |
| `--drag-source-opacity` | the dragged thing's place while it is away |

- **The thing in your hand looks like itself**: the whole pill, with its
  fill. Set the dragged look before the browser takes its snapshot, and dim
  the source after.
- **Only a place that will take the drop lights up.** Elsewhere the cursor
  says no.
- **A composer names what a drop will mention.** While a row or a side tab is
  over an empty composer, its placeholder reads
  "Drop to mention" and the item's name, cut at a word after 24 characters
  (`ChatInput`). A drag from another window shows "Drop to mention" alone:
  its data can be read only when it lands.
- **A drop that worked does not fly home.**
- **Marks fade in on `--motion-hover-in` and out on `--motion-hover-out`.**
  Things that move on a drop slide on `--motion-state`.
- **A drag never leaves state behind.** Escape, a drop outside, and the
  source unmounting all clear the line, the tint and the dimming.

---

## Writing in the interface

UI strings follow the writing rules in the repo's `CLAUDE.md`: plain
English, sentence case, second person, sentences under about 25 words,
hyphens or periods instead of em dashes. An error says what happened and how
to fix it. A button's verb names the place it goes: "Open sources", never an
arrow alone.

---

## Prohibited patterns

Each of these shipped and had to be undone.

1. **No colored strip on a row's leading edge.** At 2px on a 32px row the
   color identified nothing and looked like a stray mark.
2. **No rule where space would do.** See [Elevation](#elevation). There are
   no rules in the sidebar.
3. **Nothing in the chrome recedes.** A recessed sidebar turned its empty
   lower half into a visible object.
4. **No size between the scale's steps**: no `12.5px`, `13.5px`, `15px`,
   `26px`. A value a pixel off its neighbor reads as a mistake.
5. **No monospace as decoration.** A keyboard hint is not code. Mono kickers
   at 9.5 to 10.5px were the clearest sign of the old style.
6. **No uppercase, letterspaced serif.** We ship no small-cap cut, so it is
   stretched capitals. It was the most conspicuous thing on every settings
   page, although it was meant to be quiet.
7. **No color without a meaning.** A compacted tab does not get the accent.
8. **No mark of where work runs**: no cloud marks, no "off your server"
   labels, no lanes. They worried people and nobody used them.
9. **No streak you can break, no nag about a lapse, no overdue alarm.**
   Someone in recovery sees every page, and these land as guilt.
10. **No wrapper fade** around a page that already staggers its blocks in.
    It doubled the ghosting.

---

## The checklist

Count each row before a page ships. `tools/design-lint.sh` counts the rows
marked with its rule name, as a ratchet against `tools/design-lint.baseline`:
it fails only when a count rises. Escape a single line with `design-ok: <why>`
in a comment on or above it. Never cut a baseline from the shared checkout
(see `CLAUDE.md`).

| | Limit | Lint rule |
|---|---|---|
| prose the page writes for itself | 1 sentence | |
| `Button variant="primary"` | at most 1 | |
| colored things that mean neither *now* nor *pressable* | 0 | |
| `border` and `background` on a block with no input, button or link | 0 | |
| `box-shadow` in the pane | 0 | `shadow` |
| a radius that is not a radius step | 0 | `radius` |
| off-grid px in padding, margin or gap | 0 | `off-grid` |
| `--font-mono` outside code and a chart's SVG | 0 | `mono`, `mono-literal` |
| a font size under 12px outside a chart's SVG | 0 | `tiny-type` (counts under 11px) |
| a half-pixel font size | 0 | `half-px-type` |
| a font size off the scale | 0 | |
| color literals outside `themes.css` and a chart's paint | 0 | `hex-literal`, `rgb-literal` |
| bold or italic asked of the serif | 0 | `serif-impossible` |
| raw `--primary`, `--border`, `--surface` in a component | 0 | |
| `--surface-elevated` as a hover, active or selected state | 0 | |
| a hand-made copy of a primitive | 0 | |
| distinct font sizes on one list or drawer, its title aside | at most 2 | |
| files that move something with no reduced-motion answer | 0 | `no-reduced-motion` |

---

## Removed designs

Kept for the reasoning. Don't rebuild one without answering why it went.

- **Fourteen more themes** (removed 2026-11-17). Everything was designed in
  Oxford and Asgard, and sixteen themes multiplied every check by sixteen.
- **An ink print of the painting as the desk** (2026-11-15). Glass over it
  looked wrong, and with the header row over the print's blank sky it barely
  showed.
- **Flush panes** that met the sidebar edge to edge with a 1px split line.
  Replaced by inset paper cards.
- **A one-row header** with the page's tools in the window corner, while
  the tabs kept the row (2026-11-15). The tools went back to the action
  toolbar under each tab the same day. The main header is one row again
  since 2026-12-11, with no tabs over the main view: the row belongs to the
  one page under it, so the tools stay above the page they act on.
- **Pins as tabs in the strip** (2026-12-12 to 2026-12-14). In tabs on top
  your pins were 124px tabs after the doors, each keeping its own tab. They
  took room from the tabs you had open, and a pin looked like an open tab.
  They are the bar under the main header now, where a browser keeps its
  bookmarks.
- **The tab row over the main view** (2026-12-11). Tabs on top beside a
  sidebar gave two lists of where you are, and the tabs repeated Recents.
  The main view shows what the sidebar picks, and tabs are only in the
  side pane, where they belong to the main item.
  Its toolbar row under the tabs went with it into the main header. Tabs
  on top came back on 2026-12-12 as a style of the hidden sidebar only
  (Sidebar, above), never beside the open sidebar.
- **The page's name in the main header** (2026-12-14). The header named
  the project and the page all the time ("Half marathon › Shoes for the
  long runs"), opened the page's parents as a menu, renamed in place and
  dragged to file. Chat apps name nothing there, and beside the page's own
  title, its Project chip and its lit row in Recents, the name was said
  three or four times. The page names itself at its top, and its row in
  Recents renames and drags.
- **The floating glass sidebar, and the picture behind the whole window**
  (2026-12-11). The sidebar was a panel of glass over a picture that
  filled the window, and a new chat had no paper, so its words stood on the
  picture. The owner chose a sidebar that stands flat on the desk, with the
  paper as the only raised surface, as in Linear. The picture shows on a
  new chat, inside the main card. Other pages, the Inbox and the side pane
  are plain.
- **The glass rail** (2026-12-11). The hidden sidebar left a strip of glass
  with the door and project icons, the sidebar glyph at its top and
  Feedback under the last project. A new user's sidebar no longer starts
  hidden: open, it shows more at once than the rail did. The same day the
  owner brought the icons back for the hidden sidebar, flat on the desk and
  not raised, "with a menu option for this vs fully closed", as the same
  icons moving to their new place. For the window's buttons the owner
  turned down, in order, a wider column, the buttons over the page's
  corner, a page edge that steps around them, and the buttons moved onto
  the page's header. The top strip is what was kept.
- **Glass on the ∴** (2026-12-11). The ∴ had a glass square of its own
  while it stood alone beside the Mac app's window buttons, and it went
  with the rail. In the sidebar's first row the ∴ and the name are one
  button shaped like the rows under it, and the owner kept it flat. A
  glass chip there would look like a second selected item beside the
  selected side tab, and over the plain desk it has nothing to blur.
- **A status capsule** in the header for the server's state. Beside the ∴ it
  read as a second mark.
- **A pointer-following glow in the sidebar, and a hover fill in the rail.**
  The icon filling in replaced both. The open sidebar's rows took a hover
  fill again on 2026-12-02. The rail took one again on 2026-12-03, as a
  circle: the fill that went was a rounded square, which looked boxy behind
  a lone icon, and with the arrow cursor the icon filling in was the only
  sign of the target. The rail itself went on 2026-12-11.
- **A "∴ Virtues" logo lockup in the header row, and New chat beside the
  ∴.** The ∴ widening into the sidebar's first row, with "Virtues" on the
  labels' line, replaced both.
- **"Virtues" in the serif on the top row, and the ∴ at the top of the
  rail** (2026-12-03). The row named the app while its menu was about your
  server, and the rail's ∴ showed the sidebar, which the panel icon also
  did. The row now names your assistant, in the heading font. "Nick's
  server" was tried first and read as cold.
- **The home page** (`/home`, 2026-10-06). Home and chat had become one
  place, and the page was a second front door. A day's account is the
  wiki's day article.
- **The Timeline page** (`/timeline`, 2026-11-20). A full-pane map of one day
  with a list beside it, lanes under it and questions about places. It read
  as too much on one page. Today's route is the Inbox's Map view, and the
  old address opens it.
- **A painting in the page's margin, and a full-width painting over a
  room.** A framed painting on one page is decoration, and a cinematic band
  over a column of chat looked like two products stacked.
- **A vertical stepper**, after chips, a progress rule and an accordion.
  Progress on the reading axis needs no rail.
- **Recents as a list** of rooms already in the nav. Recent holds things,
  never doors.
- **New as a door** (2026-12-11). New was the first door, a row that opened
  the New menu. It is an icon in the sidebar's first row, between Search and
  Hide, and opens the same menu, so the doors are the three places. A saved
  arrangement that still names the New door skips it.

---

## Naming

Check whether a word is taken before reusing it.

- **`data_content_bookmark`** owns "bookmark" for ingested saved links.
- **`app_project_items.role = 'pin'`** is retrieval scope, unrelated to
  `tab.pinned`.
- **`tab.pinned`** is tab compaction (Compact and Expand in a tab's menu).
- **"The desk"** is the window's ground (`--desk`). It is not a section of
  the sidebar.
- **"Side pane"** is the card on the right that holds the main item's tabs,
  the word the app's labels use ("Open the side pane"). Don't call it a
  split, a panel or the right pane.
