# Appearance lab

Settings, Appearance becomes one page where you pick a whole look, see it on
real pages, and change any part of it. The design was drawn with the owner on
2026-12-03 on a private canvas ("Appearance lab v2"). This plan is the build
order and what is still open.

## What the owner asked for

- Backgrounds were hard to find your way through and to pick. ASCII felt
  unfinished, Dots were disliked, and Watercolors faded out too soon at the
  top.
- One place for every appearance setting, with the choices visible. A row
  that hides its options in a menu or behind "More" was rejected.
- A large view of the app on the left and the settings on the right.
- Looks (first called presets): Light, Dark, Reading room and Terminal, with
  a way to import one. Two looks named for people are to be made later.
- Changes apply at once. No Keep, Undo or Compare button.
- A fifth background style for pictures of your own.

## The page

| Part | What it is |
|---|---|
| Looks | A row of cards across the top. A look sets the theme, accent, both fonts, text size, background and glass together. |
| Yours | The look you have made by changing things. It appears once your settings match no named look, and it is kept in the browser at the moment you pick another look, so the Yours card puts it back. A saved or imported look with the same choices as one already listed is not added. |
| Preview | Home as the app draws it, small, with your settings on it: the sidebar, the headline, the composer and the background, laid out at a window's size and scaled to fit. The owner had the other surfaces (Chat, Page, Day, Phone) removed on 2026-12-03, so the text size has nothing to show on. |
| Color | Theme as four swatches (Light, Dark, System, Daylight) and the accent. |
| Type | Headings, Body and Size. |
| Background | The style, its pictures, how strong it is on pages, and Glass. |
| Accessibility | Motion today. Contrast, the size of menus and labels, and line spacing are slice 4. |

Theme, accent, background and saved looks are stored on the profile
(`ui_preferences`) and follow you to every device. Type, glass and motion are
kept in the browser, as they were before the lab. A look applies both kinds.

## Slices

1. **The page (built 2026-12-03, not run on a server).** `AppearanceLab`
   replaces the rows of the Appearance section. Looks in
   `lib/appearance/looks.ts`, saved looks in `ui_preferences.looks`, import
   and export as a JSON file. The background picker opens on a style switch
   in place of a row of style cards. Every control is one the app already
   had.
2. **Backgrounds (built 2026-12-03, not run on a server).** ASCII redrawn
   as scenes that stand along the bottom (mountains, sea, fields, dunes,
   city) and Dots as halftone of the same scenes, both from
   `lib/backgrounds/scenes.ts`. Plain gained four washes, a built-in style
   the picker lists under Plain. The strip is 44% of the window and fades
   over its top third. A saved setting that names a removed picture falls
   back to its collection or its style (`widen`). The contract is
   `agents/build/backgrounds.md`. Not done: a look at the phone, and the
   bundle budget.
3. **Pictures of your own.** A style that holds pictures you add. Needs an
   upload route and storage on the server, and a place for sites beside them.
4. **Accessibility.** Motion as Device, Moving or Still; Contrast; the size
   of menus and labels; line spacing.
5. **Drag to size.** Drag the background's top edge in the preview to set how
   tall it stands, and the picture itself to move it. Needs two new stored
   values.
6. **Looks by people.** The two named looks, once they are made.

## Open

- **The name.** The page is still titled Appearance. The canvas says
  Appearance lab. Renaming it means a sweep of the manual and the settings
  search.
- **Where type, glass and motion are kept.** A look saved on one device
  applies its fonts on another only when you pick it there. Moving those
  three to the profile would make a look whole everywhere.
- **Light and Dark are looks and themes.** The cards differ, the names do
  not.
- **Real names in the repo.** The two named looks would put real people's
  names in tracked code, which the repo's rules forbid. They need a decision
  before slice 6.
