# Prose stylesheet

How the app came to style all rendered text with one stylesheet, the values it
chose, and what constrains a change to it.

## Why there is one stylesheet

The same markdown was styled three times and the three copies disagreed:
`.markdown` in app.css for chat replies and articles, `.doc-prose` in
`lib/document/document.css` for pages, and `.composer-prose` in
`ChatInput.svelte` for the composer. A heading, a list, a quote, inline code,
a link, a table and an image each looked different in a reply and on a page.
Streamdown's default Tailwind classes also leaked through wherever app.css set
nothing for a property.

## What was built

- **One stylesheet,** `apps/web/src/lib/styles/prose.css`, for every element
  the renderers emit: p, h1-h6, strong, em, s, u, mark, inline code, links,
  lists, task lists, blockquote, hr, tables, images, callouts, code blocks and
  footnotes.
- **One class, three variants.** Every renderer puts `prose` on its root.
  `prose--article` is the serif reading text of the wiki, day articles and a
  page in Serif mode. `prose--compact` is the composer.
- **Tokens for values.** Sizes, faces, weights and line heights are the
  `--md-*` tokens in `themes.css`. Spacing is the `--prose-*` tokens declared
  at the top of prose.css (`--prose-gap`, `--prose-heading-space-1..6`,
  `--prose-after-heading`, `--prose-indent`, `--prose-item-gap`,
  `--prose-code-pad`, `--prose-link-offset`). A surface tunes its rhythm by
  setting tokens, never by rewriting a rule.
- **Shared block markup.** The code block, the callout and the task list use
  one structure in every renderer, so one stylesheet covers them.
- **Streamdown's theme is emptied,** so prose.css owns every property.
- **A test keeps it that way:** `lib/styles/prose.test.ts` fails when a
  stylesheet outside prose.css styles a text element under one of the
  renderers' roots. A rule that belongs to one surface goes in its `ALLOWED`
  list with a reason.

## What each surface keeps

- `document.css`: only the editor. Caret, selection, placeholder, find
  highlights, collaboration carets, the assistant's marks, focus mode,
  proposals, the grip, the A4 sheet, print.
- `ChatInput.svelte`: the composer's caret, placeholder and field padding.
- `Markdown.svelte`: chat-only behavior. The word fade and its reduced-motion
  override, citations, query refs.
- `app.css`: nothing for text elements. `.markdown` only fills its column.

## Values that were chosen

Each took the page's value unless noted, which is why chat's look changed when
it moved onto prose.css.

| Question | Built as | Why |
|---|---|---|
| Block rhythm | margin above each block after the first (`> * + *`, 1em) | One rule covers every element and nesting |
| h4-h6 family | the body's | A serif h5 at 15px is smaller than the body it heads |
| h6 color | muted | A size step alone does not separate it from body text |
| Blockquote | upright | The serif is never italic, and Avenir ships no italic |
| Table cells | body size; header in the body family at weight 400 | The serif header at 600 cannot render |
| Image corners | 6px (`--radius-md`) | Chat's 10px was off the radius set |
| Code block header | the page's sans label | No mono outside code |
| Links | primary, 1px underline at 0.15em, chat's hover color | Refs stay in `ref-badge.css` |
| Body line (2026-12-07) | 1.75: 16 on 28, small 15 on 26, large 18 on 32; the composer keeps 1.5 | The site's body line; 24 read dense beside it (Adam) |
| List items (2026-12-07) | a dotted line between siblings, one pixel in five, the item gap split round it; not in the composer | The site's rows (Adam) |

Two display behaviors changed with it: a page in Serif mode is
`prose--article` at 17px on a 1.65 line, because EB Garamond's x-height makes
16px read smaller than chat; and headings scale with the text size.

## Constraints on a change

- `--font-serif` ships weights up to 400. A token that asks it for 500 or 600
  draws at 400 with no warning, so the serif headings (h1-h3) ask for 400.
- `tools/design-lint.sh` exempts only `themes.css` and `app.css` from its
  color and mono rules. prose.css's mono lines carry `design-ok` comments.
- The ratchet baselines are cut from a clean clone, never from the shared
  checkout.
- `access.test.ts` reads the task list, `.tableWrapper`, `mark` and `a` rules
  from prose.css. Move its targets in the same commit as any rule it reads.
