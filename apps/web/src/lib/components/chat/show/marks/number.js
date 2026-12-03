// @ts-nocheck
// Ported from the dot labs chart kit (charts/number.js in the design folder), then redrawn as the owner's v2 pick.
// Plain JavaScript drawn on a canvas; ShowSeries.svelte mounts it after the paragraph that quotes the figures.
// Type checking is off because the module is untyped JS, not because of an error.

/* number.js: the drill-down figure. A figure in a reply that opens into the rows it summarizes.

   A `numbers` result can name, for each figure, the series that figure summarizes (the `series` field below). The
   figure stays in the reply's sentence, where the model quoted it. It carries a fine dotted underline in the accent
   and it is a real button. Pressing it opens the series under the paragraph:
   - The underline turns solid while the figure is open, and the figure keeps its ink, so it reads as the pressed
     control.
   - The space opens at its final height first, so the words below glide down once and then stay put.
   - The figure's own glyphs are sampled into dots in their own font (lab 12's number tile). The dots lift off the
     line, pour down into the chart and land as the label of the line the figure stands for. The figure goes pale
     while its dots are in flight and inks in again once they have landed. The line then runs out of its label.
   - Each row is a dot. The rows the figure summarizes are in the primary and the rows shown around them in a gray,
     so you see which rows made the figure. The axis starts near the data, at a round hour below the lowest value
     for hours, because the dots carry no length.
   - The figure's level is a solid line in the primary over its rows, named with its value at its right end
     ("7 h 12 min"). A level the sentence compares it with is a dashed gray line, named with its window and value
     ("October, 6 h 48 min"). That level comes from the figure's own series when its level steps (last month's,
     then this week's), or from another series in the result that steps from it to the figure's level. It is
     drawn only over the rows of that window that this series shows.
   - When the figure's series steps, the figure is the difference: a short line in the primary joins the two levels
     at the step, and the figure is named beside it.
   Pressing it again, or Close, plays the same timeline backward: the dots pour back up into the figure, then the
   space closes. One series is open at a time, and pressing another figure folds the open one first.

   The readout names the measure and the figure's rows ("Hours asleep  ● Nov 10 to Nov 16"). Resting on a row, or
   the arrow keys on the focused chart, reads that row ("Nov 13  6 h 3 min"). Values take the unit the series'
   column names give (hours, minutes, dollars, steps) and lengths are written by kit.formatDuration.

   The contract:
     call    { kind: "numbers", sql, series: { "<figure column>": "<SELECT for its series>", ... } }
     result  the numbers result as today, plus
               series: { "<figure column>": { columns, rows, row_count, ref } }
             Each series is the x axis as its first column, one numeric column, and `figure`: the level the figure
             stands for, a number on the rows it summarizes and null on the rows shown around them. A level that
             changes (last month's level, then this week's) draws a step. A series has 2 to 199 rows, like a chart.
             Its ref is the call's ref with the figure's place as the fragment, /chat/{chat}/tool/{call}#1, and the
             model links the figure in its sentence to that ref.
     A date x axis is spaced by day, so a day with no row is an empty slot and two windows stand apart.
   The validation and its error messages are in this component's notes, charts/entries/number.json.

   mount(el, output, options) -> { update(output, patch), destroy(), plot, open(column), close(), opened, progress }
     el        an empty element right after the paragraph that holds the figures. The series opens here.
     output    the numbers result with `series`.
     options   reply      the element that holds the reply's sentence, where the figures are.
               figures    optional: which words in it are figures. Either an array of elements carrying
                          data-vk-figure="<column>" (or the figure's place, 1 to 4), or an object
                          { "<column>": "<the figure's text in the sentence>" }, whose first match is wrapped in a
                          button. Without it, every [data-vk-figure] inside the reply is used, and without those,
                          each figure is found in the reply's text by its value: "7 h 12 m" reads as 7.2 hours and
                          "24 minutes" as 24. In the app, Markdown.svelte marks the figures from the links the model
                          writes, so the value match is the fallback for a reply that did not link them.
               ...and the shared options: onOpenRows, reduced, foot.
   Heights: nothing is drawn where the call sits, so blockHeight is 0. The opened series is openHeight(): a 12px gap,
   the 26px readout, a 176px plot, the 26px foot and an 8px gap, 248px in all. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'number', kinds: ['numbers'], marks: [] });

const PLOT_H = 176;
const PAD = Object.freeze({ top: 10, right: 8, bottom: 26, left: 40 });
const GAP_TOP = 12, GAP_BOTTOM = 8;
const TICK_GAP = 8;          /* from a tick label to the y axis */
const NAME_GAP = 4;          /* from a line's end to its name */
const FIGURE_PX = 12;        /* the figure's name on its line; the other labels are kit.LABEL_PX */
const HEAD_IN = 3.6, HEAD_OUT = 2.8;
const LINE_W = 1.5, DASH = Object.freeze([4, 3]);
const PITCH = 1.2, AREA = Math.sqrt(0.866 / Math.PI) * PITCH;
/* One opening, in seconds (lab 12's number tile). Folding plays it backward, faster. */
const OPEN_S = 0.42;
const POUR = 0.55, RULE0 = 0.6, RULE1 = 1.0, CRISP0 = 0.8, CRISP1 = 0.98;
const MARK0 = 0.86, MARK_STEP = 0.018, MARK_GROW = 0.62;
const AXES0 = 0.95, AXES1 = 1.2, ROWS0 = 1.0, ROWS1 = 1.3;
const GHOST = 0.3;
const FOLD_SPEED = 1.5, SWITCH_SPEED = 1.9;
const TAU = Math.PI * 2;
/* Gridline steps for a length, in minutes. Hours never step finer than half an hour. */
const LENGTH_STEPS = Object.freeze([5, 10, 15, 20, 30, 60, 120, 180, 240, 360, 480, 720, 1440]);

export function blockHeight() {
  return 0;
}

export function openHeight(options = {}) {
  return GAP_TOP + kit.ROWS.readout + PLOT_H + (options.foot === false ? 0 : kit.ROWS.foot) + GAP_BOTTOM;
}

export function box(width) {
  return kit.plotBox(width, PLOT_H, PAD);
}

/* ---------- the series, as the `series` field shapes it ---------- */

function dayNumber(v) {
  const [y, m, d] = String(v).split('-').map(Number);
  return Math.round(Date.UTC(y, m - 1, d) / 864e5);
}

const num = (v) => (typeof v === 'number' && Number.isFinite(v) ? v : null);
const sameLevel = (a, b) => Math.abs(a - b) <= Math.max(1e-9, Math.abs(b) * 1e-6);

function seriesModel(s) {
  const columns = Array.isArray(s && s.columns) ? s.columns : [];
  const rows = Array.isArray(s && s.rows) ? s.rows : [];
  const xKey = columns[0];
  const vKey = columns.slice(1).find((c) => c !== 'figure') || null;
  const fKey = columns.includes('figure') ? 'figure' : null;
  const xs = rows.map((r) => r[xKey]);
  const dates = rows.length > 0 && kit.isDateColumn(xs) && xs.every((v) => typeof v === 'string');
  let slot, nSlots, slotOf;
  if (dates) {
    const days = xs.map(dayNumber);
    const first = Math.min(...days);
    slot = days.map((d) => d - first);
    nSlots = Math.max(...days) - first + 1;
    slotOf = (x) => { const s = typeof x === 'string' && kit.isDateColumn([x]) ? dayNumber(x) - first : -1; return s >= 0 && s < nSlots ? s : null; };
  } else {
    slot = rows.map((_, i) => i);
    nSlots = rows.length;
    slotOf = (x) => { const i = xs.indexOf(x); return i >= 0 ? i : null; };
  }
  const order = rows.map((_, i) => i).sort((a, b) => slot[a] - slot[b]);
  const values = rows.map((r) => num(r[vKey]));
  const levels = rows.map((r) => (fKey ? num(r[fKey]) : null));
  /* The levels: runs of one level in slot order. A level that changes starts a new run. */
  const runs = [];
  for (const i of order) {
    const lv = levels[i];
    if (lv === null) continue;
    const last = runs[runs.length - 1];
    if (last && sameLevel(last.level, lv)) { last.to = slot[i]; last.rows.push(i); }
    else runs.push({ level: lv, from: slot[i], to: slot[i], rows: [i] });
  }
  const marks = order.filter((i) => values[i] !== null);
  /* The usual distance between rows, in slots: 1 for days, 7 for weeks. Dots are sized to it, and a stretch of more
     than three of it is a gap the labels mark. */
  const gaps = marks.slice(1).map((i, k) => slot[i] - slot[marks[k]]).sort((a, b) => a - b);
  const gap = gaps.length ? Math.max(1, gaps[Math.floor(gaps.length / 2)]) : 1;
  /* The rows grow left to right, 18ms apart, all of them within 0.9s. */
  const stagger = Math.min(MARK_STEP, 0.9 / Math.max(1, nSlots));
  /* the figure's rows: the last run's, the window the figure stands for */
  const lastRun = runs[runs.length - 1] || null;
  const inFig = rows.map(() => false);
  if (lastRun) for (const i of lastRun.rows) inFig[i] = true;
  return { columns, rows, xKey, vKey, fKey, xs, dates, slot, nSlots, slotOf, order, values, levels, runs, lastRun, inFig, marks, gap, stagger };
}

/* The axis: for a length, gridlines on round lengths with the floor on a round hour below the lowest value (for
   hours); otherwise kit.niceTicks around the values. Neither is pinned to zero, since a dot has no length. */
function scaleFor(lo, hi, unit) {
  if (lo === null) return [0, 1];
  const perUnit = unit === 'hours' ? 60 : unit === 'minutes' ? 1 : 0;
  if (perUnit) {
    const a = lo * perUnit, b = hi * perUnit;
    const raw = Math.max(b - a, 1) / 4;
    const step = LENGTH_STEPS.find((s) => s >= raw && (perUnit === 1 || s >= 30)) || Math.ceil(raw / 1440) * 1440;
    const round = perUnit === 60 ? Math.max(60, step) : step;
    let y0 = Math.floor((a - step * 0.25) / round) * round;
    if (a >= 0) y0 = Math.max(0, y0);
    const y1 = Math.max(y0 + step, Math.ceil((b + step * 0.08) / step) * step);
    const ticks = [];
    for (let v = y0; v <= y1 + 1e-9; v += step) ticks.push(v / perUnit);
    return ticks;
  }
  const pad = (hi - lo) * 0.06 || Math.abs(hi) * 0.1 || 1;
  const from = lo >= 0 ? Math.max(0, lo - pad) : lo - pad;
  const ticks = kit.niceTicks(from, hi + pad);
  return ticks.length >= 2 ? ticks : [lo, hi === lo ? lo + 1 : hi];
}

function tickText(t, unit) {
  if (unit === 'hours') return kit.formatDuration(t * 60);
  if (unit === 'minutes') return kit.formatDuration(t);
  if (unit === 'dollars') return kit.formatMoney(t, { cents: false });
  return kit.formatNumber(t);
}

/* ---------- the figure's glyphs as dots, in a font (lab 12's sampler, from the Edge lab) ---------- */

let scratch = null, sctx = null;
function sampleGlyphs(text, font) {
  if (!scratch) { scratch = document.createElement('canvas'); sctx = scratch.getContext('2d', { willReadFrequently: true }); }
  const S = 4, pad = 3;
  sctx.setTransform(1, 0, 0, 1, 0, 0);
  sctx.font = font;
  const m = sctx.measureText(text);
  const asc = m.fontBoundingBoxAscent || m.actualBoundingBoxAscent || 12;
  const desc = m.fontBoundingBoxDescent || m.actualBoundingBoxDescent || 4;
  const w = Math.ceil(m.width) + pad * 2, hh = Math.ceil(asc + desc) + pad * 2;
  scratch.width = w * S; scratch.height = hh * S;
  sctx.setTransform(S, 0, 0, S, 0, 0);
  sctx.clearRect(0, 0, w, hh);
  /* a coverage mask that is read back and never shown, so any opaque fill will do */
  sctx.font = font; sctx.fillStyle = '#000'; sctx.textBaseline = 'alphabetic';
  sctx.fillText(text, pad, pad + asc);
  const data = sctx.getImageData(0, 0, w * S, hh * S).data, W = w * S, H = hh * S;
  const half = Math.max(1, Math.round((PITCH * S) / 2));
  const ink = (x, y) => {
    let a = 0, n = 0;
    const cx = Math.round((x + pad) * S), cy = Math.round((y + pad) * S);
    for (let j = -half; j < half; j++) for (let i = -half; i < half; i++) {
      const px = cx + i, py = cy + j;
      if (px >= 0 && py >= 0 && px < W && py < H) a += data[(py * W + px) * 4 + 3];
      n++;
    }
    return a / n / 255;
  };
  const pts = [], rowH = PITCH * 0.866;
  for (let y = -1, row = 0; y < asc + desc + 1; y += rowH, row++) {
    for (let x = (row % 2) * PITCH / 2 - 1; x < m.width + 1; x += PITCH) { const a = ink(x, y); if (a > 0.05) pts.push({ x, y, a }); }
  }
  return { pts, w: m.width, asc };
}

function mkRand(seed) {
  let s = seed >>> 0;
  return () => { s = (s + 0x6D2B79F5) >>> 0; let t = s; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
}

const bez3 = (a, b, c, d, t) => { const s = 1 - t; return s * s * s * a + 3 * s * s * t * b + 3 * s * t * t * c + t * t * t * d; };

/* ---------- the figure's underline: a button in the prose, outside any .vk root ---------- */

/* The figure sits in the reply's prose, outside the component's root, so it carries the --vk-* variables it uses,
   mapped from the app's tokens the way kit.css maps them. Closed, its underline is dotted; open, it is solid and
   1.5px, and the figure keeps the sentence's ink. */
function figureCss() {
  const v = (key) => `${kit.TOKENS[key][0]}:var(${kit.TOKENS[key][1]},${kit.TOKENS[key][2]});`;
  return `
.vk-figure{${v('primary')}${v('focus')}
  display:inline;margin:0;padding:0;border:0;border-radius:3px;font:inherit;line-height:inherit;letter-spacing:inherit;
  color:inherit;text-align:inherit;vertical-align:baseline;white-space:nowrap;cursor:pointer;-webkit-tap-highlight-color:transparent;
  background-color:transparent;background-image:linear-gradient(90deg,var(--vk-primary) 1px,transparent 1px);
  background-size:3px 1px;background-repeat:repeat-x;background-position:0 calc(100% - 3px)}
.vk-figure[aria-expanded="true"]{background-image:linear-gradient(var(--vk-primary),var(--vk-primary));background-size:100% 1.5px}
.vk-figure:hover{background-color:color-mix(in srgb,var(--vk-primary) 8%,transparent)}
.vk-figure:focus{outline:none}
.vk-figure:focus-visible{outline:2px solid var(--vk-focus);outline-offset:2px}
.vk-number-plot{user-select:none;-webkit-user-select:none}
.vk-number .vk-readout{padding-right:56px}
.vk-number .vk-number-close{all:unset;position:absolute;top:0;right:0;height:20px;font-size:13px;line-height:20px;color:var(--vk-primary);cursor:pointer;border-radius:var(--radius-xs,2px)}
.vk-number .vk-number-close:hover{text-decoration:underline;text-underline-offset:3px;text-decoration-thickness:1px}
.vk-number .vk-number-close:focus-visible{outline:2px solid var(--vk-focus);outline-offset:2px}`;
}

/* The readout's mark for the figure's rows: one dot in the primary. */
const FIG_SWATCH = '<svg class="vk-sw" width="8" height="8" viewBox="0 0 8 8" aria-hidden="true"><circle cx="4" cy="4" r="3.5" style="fill:var(--vk-s0)"/></svg>';

/* ---------- figures in plain prose, found by their value ---------- */

/* ---------- the component ---------- */

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  kit.ensureCss('number', figureCss());
  let opts = { ...options };
  let out = output || {};
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());

  const root = kit.h('div', 'vk vk-number');
  root.style.position = 'relative';
  root.style.height = '0px';
  /* The open space clips its block while it opens and closes. It reaches 8px past the column on each side so the
     plot's focus ring, drawn 4px outside it, is not cut. */
  const clip = kit.h('div', 'vk-number-open', { id: kit.uid('vk-number') });
  clip.style.cssText = 'position:absolute;left:-8px;right:-8px;top:0;bottom:0;overflow:hidden;visibility:hidden';
  clip.inert = true;
  const inner = kit.h('div');
  inner.style.padding = `${GAP_TOP}px 8px 0`;
  clip.appendChild(inner);
  root.appendChild(clip);
  el.appendChild(root);
  const parts = kit.block(inner, { plotHeight: PLOT_H, readout: true, foot: opts.foot !== false, hint: 'Use the left and right arrow keys to read each row.' });
  parts.plot.classList.add('vk-number-plot');
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  parts.plot.appendChild(canvas);
  const closer = kit.h('button', 'vk-number-close', { type: 'button' });
  closer.textContent = 'Close';
  parts.root.appendChild(closer);
  let pourCv = null;

  let tokens = kit.readTokens(root);
  let width = 0;
  let figs = [];                    /* { el, column, made, onClick, onKey } */
  let models = {};                  /* column -> series model */
  let want = null, cur = null, u = 0;
  let prep = null;                  /* the open figure's geometry and its glyph dots */
  const fh = { x: 0, v: 0 };
  let hover = null, hoverFrom = null;
  const ring = { x: 1, v: 0 }, dim = { x: 0, v: 0 };
  const loop = kit.loop(step);

  /* ---------- the figures in the sentence ---------- */
  const seriesOf = (column) => (out && out.series && out.series[column]) || null;
  function resolveColumn(v) {
    if (typeof v !== 'string' || !v) return null;
    if (seriesOf(v)) return v;
    if (/^\d+$/.test(v)) { const c = (out.columns || [])[Number(v) - 1]; return c && seriesOf(c) ? c : null; }
    return null;
  }
  function wrapText(container, text, node, offset) {
    if (!container || !text) return null;
    const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
    for (let n = node || walker.nextNode(); n; n = node ? null : walker.nextNode()) {
      if (n.parentElement && n.parentElement.closest('.vk-figure')) continue;
      const at = node ? offset : n.data.indexOf(text);
      if (at < 0) continue;
      const hit = n.splitText(at);
      hit.splitText(text.length);
      const b = kit.h('button', null, { type: 'button' });
      hit.parentNode.insertBefore(b, hit);
      b.appendChild(hit);
      return b;
    }
    return null;
  }
  const prose = () => (opts.reply && opts.reply.nodeType === 1 ? opts.reply : null);
  /* The first unclaimed number in the reply's text whose value is the figure's. */
  function wrapValue(container, value) {
    if (!container || typeof value !== 'number') return null;
    const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      if (n.parentElement && n.parentElement.closest('.vk-figure')) continue;
      const hit = kit.figureCandidates(n.data).find((c) => c.values.some((v) => kit.sameValue(v, value)));
      if (!hit) continue;
      return wrapText(n.parentNode, n.data.slice(hit.at, hit.end), n, hit.at);
    }
    return null;
  }
  function linkFigures() {
    unlinkFigures();
    const list = [];
    const f = opts.figures, reply = prose();
    const marked = reply ? [...reply.querySelectorAll('[data-vk-figure]')] : [];
    if (Array.isArray(f)) {
      for (const e of f) if (e && e.nodeType === 1) list.push({ el: e, column: resolveColumn(e.getAttribute('data-vk-figure')), made: false });
    } else if (f && typeof f === 'object') {
      for (const column of Object.keys(f)) {
        if (!seriesOf(column)) continue;
        const b = wrapText(reply, String(f[column]));
        if (b) list.push({ el: b, column, made: true });
      }
    } else if (marked.length) {
      for (const e of marked) list.push({ el: e, column: resolveColumn(e.getAttribute('data-vk-figure')), made: false });
    } else if (reply) {
      const row = (out.rows || [])[0] || {};
      for (const column of out.columns || []) {
        if (!seriesOf(column)) continue;
        const b = wrapValue(reply, row[column]);
        if (b) list.push({ el: b, column, made: true });
      }
    }
    for (const g of list) {
      if (!g.column) continue;
      const e = g.el;
      e.classList.add('vk-figure');
      e.setAttribute('data-vk-figure', g.column);
      e.setAttribute('aria-expanded', 'false');
      e.setAttribute('aria-controls', clip.id);
      if (e.tagName !== 'BUTTON') {
        e.setAttribute('role', 'button');
        if (!e.hasAttribute('tabindex')) { e.tabIndex = 0; g.tabbed = true; }
        g.onKey = (ev) => { if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); press(g.column); } };
        e.addEventListener('keydown', g.onKey);
      }
      g.onClick = (ev) => { ev.preventDefault(); press(g.column); };
      e.addEventListener('click', g.onClick);
      figs.push(g);
    }
  }
  function unlinkFigures() {
    for (const g of figs) {
      const e = g.el;
      e.removeEventListener('click', g.onClick);
      if (g.onKey) e.removeEventListener('keydown', g.onKey);
      e.style.color = '';
      if (!e.getAttribute('style')) e.removeAttribute('style');
      if (g.made && e.parentNode) {
        const text = document.createTextNode(e.textContent);
        e.parentNode.replaceChild(text, e);
        if (text.parentNode) text.parentNode.normalize();
        continue;
      }
      e.classList.remove('vk-figure');
      e.removeAttribute('aria-expanded');
      e.removeAttribute('aria-controls');
      if (e.tagName !== 'BUTTON') { e.removeAttribute('role'); if (g.tabbed) e.removeAttribute('tabindex'); }
    }
    figs = [];
  }
  const figFor = (column) => figs.find((g) => g.column === column) || null;
  function syncExpanded() {
    for (const g of figs) {
      const v = String(g.column === want);
      if (g.el.getAttribute('aria-expanded') !== v) g.el.setAttribute('aria-expanded', v);
    }
  }

  function press(column) {
    if (!models[column]) return;
    want = want === column ? null : column;
    syncExpanded();
    loop.wake();
  }

  /* ---------- the levels the figure is compared with ---------- */

  /* For a figure with one level: another series in the result, on the same x and value columns, that steps from
     some level to this figure's. Each of its other levels is drawn over the rows of its window that this series
     shows, and nowhere else. */
  function comparedLevels(column, M) {
    if (M.runs.length !== 1) return [];
    const level = M.runs[0].level;
    const found = [];
    for (const c of Object.keys(models)) {
      const N = models[c];
      if (c === column || N.runs.length < 2 || N.xKey !== M.xKey || N.vKey !== M.vKey || N.dates !== M.dates) continue;
      if (!N.runs.some((r) => sameLevel(r.level, level))) continue;
      for (const r of N.runs) {
        if (sameLevel(r.level, level) || found.some((f) => sameLevel(f.level, r.level))) continue;
        const slots = r.rows.map((i) => M.slotOf(N.xs[i])).filter((s) => s !== null);
        if (!slots.length) continue;
        found.push({ level: r.level, from: Math.min(...slots), to: Math.max(...slots), name: kit.windowName(r.rows.map((i) => N.xs[i]), N.dates) });
      }
    }
    return found;
  }

  /* ---------- geometry of the open series ---------- */
  function geometry(M, column) {
    const T = tokens;
    const g = figFor(column);
    const text = g ? g.el.textContent.trim() : '';
    let font = `16px ${T.sans}`;
    if (g) { const cs = getComputedStyle(g.el); font = `${cs.fontStyle === 'italic' ? 'normal' : cs.fontStyle} ${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`; }
    const figValue = num(((out.rows || [])[0] || {})[column]);
    const tUnit = kit.figureUnit(text, figValue);
    const single = M.runs.length <= 1;
    /* A level is on the rows' scale, so it takes the series' unit; a figure that is a difference takes its own. */
    const unit = kit.unitOf(null, M.columns) || (single ? tUnit || null : null);
    const last = M.lastRun;
    const others = M.runs.slice(0, -1).map((r) => ({ level: r.level, from: r.from, to: r.to, name: kit.windowName(r.rows.map((i) => M.xs[i]), M.dates) }))
      .concat(comparedLevels(column, M));

    /* the scale covers the rows and every level drawn */
    const all = M.marks.map((i) => M.values[i]).concat(M.runs.map((r) => r.level), others.map((o) => o.level));
    const ticks = scaleFor(all.length ? Math.min(...all) : null, all.length ? Math.max(...all) : null, unit);
    const yMin = ticks[0], yMax = ticks[ticks.length - 1];
    const every = ticks.length > 4 ? 2 : 1;
    const labelled = ticks.filter((_, k) => k % every === 0);

    const mctx = canvas.getContext('2d');
    mctx.font = kit.labelFont(T);
    const tickW = Math.max(0, ...labelled.map((t) => mctx.measureText(tickText(t, unit)).width));
    const figFont = kit.labelFont(T, FIGURE_PX);
    mctx.font = figFont;
    const levelText = last ? kit.formatValue(last.level, unit) : '';
    const levelW = mctx.measureText(levelText).width;
    const diffText = !single && figValue !== null ? kit.formatValue(figValue, tUnit || unit) : '';
    const diffW = mctx.measureText(diffText).width;
    const fm = mctx.measureText('0');
    const figAsc = fm.actualBoundingBoxAscent || FIGURE_PX * 0.7;

    const lastSlot = M.marks.length ? M.slot[M.marks[M.marks.length - 1]] : 0;
    const atEnd = !!last && last.to >= lastSlot;
    const left = Math.max(PAD.left - 12, Math.ceil(tickW) + TICK_GAP + 4);
    const rightPad = atEnd && levelText ? Math.ceil(levelW) + NAME_GAP + 2 : PAD.right;
    const b = { left, right: Math.max(left + 10, width - rightPad), top: PAD.top, bottom: PLOT_H - PAD.bottom };
    const slotW = (b.right - b.left) / Math.max(1, M.nSlots);
    const X = (s) => b.left + (s + 0.5) * slotW;
    const Y = (v) => b.bottom - ((v - yMin) / (yMax - yMin || 1)) * (b.bottom - b.top);
    const ext = kit.clamp(slotW / 2, 3, 8);
    const span = (from, to) => [Math.max(b.left, X(from) - ext), Math.min(b.right, X(to) + ext)];

    /* The compared levels: dashed, each named just under or over its line, at the place along it that covers the
       fewest dots. Under is tried first when the level is below the figure's, over when it is above. */
    mctx.font = kit.labelFont(T);
    const dots = M.marks.map((i) => [X(M.slot[i]), Y(M.values[i])]);
    const covered = (x, base, w) => dots.filter(([dx, dy]) => dx > x - 5 && dx < x + w + 5 && dy > base - 13 && dy < base + 6).length;
    const dashed = others.map((o) => {
      const [x1, x2] = span(o.from, o.to);
      const y = Y(o.level);
      const name = o.name ? `${o.name}, ${kit.formatValue(o.level, unit)}` : kit.formatValue(o.level, unit);
      const w = mctx.measureText(name).width;
      const sides = !last || o.level <= last.level ? [y + 15, y - 7] : [y - 7, y + 15];
      let best = null;
      for (const ny of sides) {
        for (let nx = x1 + 4; nx === x1 + 4 || nx + w <= x2; nx += Math.max(4, slotW)) {
          const x = kit.clamp(nx, 2, Math.max(2, width - w - 2));
          const n = covered(x, ny, w);
          if (!best || n < best.n) best = { n, nx: x, ny };
          if (!n) break;
        }
        if (best && !best.n) break;
      }
      return { x1, x2, y, name, nx: best.nx, ny: best.ny };
    });

    /* the figure's level: solid, named at its right end, or above its middle when rows follow it */
    let line = null, levelLabel = null;
    if (last) {
      const [x1, x2] = span(last.from, last.to);
      const y = Y(last.level);
      line = { x1, x2, y };
      levelLabel = atEnd
        ? { x: x2 + NAME_GAP, base: y + figAsc / 2, text: levelText }
        : { x: kit.clamp((x1 + x2) / 2 - levelW / 2, 2, Math.max(2, width - levelW - 2)), base: y - 7, text: levelText };
    }

    /* a stepped figure is the difference: a joint at the step, named beside it */
    let joint = null, diffLabel = null;
    if (!single && last) {
      const prev = M.runs[M.runs.length - 2];
      const sx = (X(prev.to) + X(last.from)) / 2;
      const y1 = Y(prev.level), y2 = Y(last.level);
      /* dotted guides carry each level across the empty slots to the joint */
      joint = { x: sx, y1, y2, from: span(prev.from, prev.to)[1], to: line.x1 };
      if (diffText) {
        const lx = sx - 6 - diffW >= b.left + 2 ? sx - 6 - diffW : sx + 6;
        diffLabel = { x: lx, base: (y1 + y2) / 2 + figAsc / 2, text: diffText };
      }
    }
    /* the dots pour into the label the figure stands for */
    const target = diffLabel || levelLabel;
    const origin = joint ? joint.x : line ? (atEnd ? line.x2 : (line.x1 + line.x2) / 2) : b.right;
    return { b, slotW, X, Y, ticks, labelled, unit, dashed, line, levelLabel, joint, diffLabel, target, origin, text, font, figFont, single };
  }

  /* Glyph dots: from the figure in the sentence to its label in the chart, in root coordinates. The figure's dots
     and the label's are paired in order from left to right, so every dot of both has a partner. */
  function preparePour(column) {
    const M = models[column];
    const G = geometry(M, column);
    const g = figFor(column);
    const p = { column, M, G, dots: [], top: 0, height: 0, uEnd: MARK0 + M.stagger * M.nSlots + MARK_GROW };
    if (!g || !G.text || !G.target) return p;
    const rr = root.getBoundingClientRect();
    const range = document.createRange();
    range.selectNodeContents(g.el);
    const rect = range.getClientRects()[0] || g.el.getBoundingClientRect();
    if (!rect || !rect.width) return p;
    const src = sampleGlyphs(G.text, G.font);
    const dst = sampleGlyphs(G.target.text, G.figFont);
    if (!src.pts.length || !dst.pts.length) return p;
    const x0 = rect.left - rr.left, y0 = rect.top - rr.top;
    const plotTop = GAP_TOP + kit.ROWS.readout;
    const lx = G.target.x, ly = plotTop + G.target.base - dst.asc;
    const byX = (pts) => pts.map((_, i) => i).sort((a, b) => pts[a].x - pts[b].x);
    const os = byX(src.pts), od = byX(dst.pts);
    const n = Math.max(os.length, od.length);
    const rnd = mkRand(column.length * 97 + n);
    for (let k = 0; k < n; k++) {
      const f = n > 1 ? k / (n - 1) : 0;
      const a = src.pts[os[Math.round(f * (os.length - 1))]], z = dst.pts[od[Math.round(f * (od.length - 1))]];
      p.dots.push({
        sx: x0 + a.x, sy: y0 + a.y, tx: lx + z.x, ty: ly + z.y, r0: AREA * Math.sqrt(a.a), r1: AREA * Math.sqrt(z.a),
        s0: 0.1 + 0.2 * f + (rnd() - 0.5) * 0.04, bx: (rnd() - 0.5) * 14, drop: 34 + rnd() * 26,
      });
    }
    p.top = Math.floor(Math.min(y0, plotTop) - 12);
    p.height = Math.ceil(plotTop + PLOT_H - p.top);
    return p;
  }

  /* ---------- drawing ---------- */
  const disc = (path, x, y, r) => { path.moveTo(x + r, y); path.arc(x, y, r, 0, TAU); };
  /* A label on a page-colored halo, so a dot or a line under it does not cut through the words. */
  function halo(ctx, text, x, y) {
    ctx.save();
    ctx.lineJoin = 'round'; ctx.lineWidth = 4; ctx.strokeStyle = tokens.page;
    ctx.strokeText(text, x, y);
    ctx.restore();
    ctx.fillText(text, x, y);
  }

  function drawChart() {
    if (!width) return;
    const ctx = kit.fitCanvas(canvas, width, PLOT_H);
    if (!cur || !prep) return;
    const T = tokens, M = prep.M, G = prep.G, b = G.b;
    const L = b.left, R = b.right, top = b.top, floor = b.bottom;
    const ax = kit.seg(u, AXES0, AXES1);

    /* the grid, the floor and the labels come in once the line is drawn */
    if (ax > 0) {
      ctx.save();
      ctx.globalAlpha = ax;
      kit.dotGrid(ctx, T, L, R, G.ticks.map((t) => G.Y(t)).filter((y) => Math.abs(y - floor) >= 1));
      ctx.fillStyle = T.borderStrong;
      ctx.fillRect(L, floor, R - L, 1);
      ctx.font = kit.labelFont(T);
      ctx.fillStyle = T.muted;
      ctx.textAlign = 'right'; ctx.textBaseline = 'middle';
      for (const t of G.labelled) ctx.fillText(tickText(t, G.unit), L - TICK_GAP, G.Y(t));
      ctx.textBaseline = 'alphabetic';
      xLabels(ctx, M, G).forEach(([text, x, align]) => { ctx.textAlign = align; ctx.fillText(text, x, PLOT_H - 8); });
      kit.dotAxis(ctx, T, L, top, floor);
      ctx.restore();
    }

    /* Each row is a dot that grows in place, left to right: the figure's rows in the primary, the rest in gray. */
    const hv = hover;
    const dimA = hv !== null ? kit.lerp(1, 0.45, dim.x) : 1;
    const groups = new Map();
    const group = (key) => { if (!groups.has(key)) groups.set(key, new Path2D()); return groups.get(key); };
    const rings = [];
    for (const i of M.marks) {
      const s = M.slot[i];
      const p = reduced() ? (u >= prep.uEnd ? 1 : 0) : kit.stepSpring(u - (MARK0 + M.stagger * s), 0.45, 0.1);
      if (p <= 0.002) continue;
      const x = G.X(s), y = G.Y(M.values[i]);
      const inFig = M.inFig[i];
      const r0 = kit.clamp(Math.min(inFig ? HEAD_IN : HEAD_OUT, (G.slotW * M.gap) / 2 - 0.4), 1, HEAD_IN);
      disc(group(`${inFig ? 'in' : 'out'}${hv !== null && hv !== i ? '-dim' : ''}`), x, y, r0 * Math.max(0, p) + (hv === i ? 0.6 : 0));
      if (hv === i) rings.push([x, y, r0, inFig]);
    }
    for (const [key, path] of groups) {
      const inFig = key.startsWith('in');
      const a = key.endsWith('-dim') ? dimA : 1;
      const col = inFig ? T.rgb.primary : T.rgb.subtle;
      ctx.fillStyle = kit.rgba(col, col[3] * (inFig ? 1 : 0.72) * a);
      ctx.fill(path);
    }
    if (rings.length) {
      ctx.save();
      ctx.lineWidth = 1;
      for (const [x, y, r, inFig] of rings) {
        const col = inFig ? T.rgb.primary : T.rgb.subtle;
        ctx.strokeStyle = kit.rgba(col, col[3] * 0.9);
        ctx.beginPath(); ctx.arc(x, y, r + 1.5 + 3.5 * ring.x, 0, TAU); ctx.stroke();
      }
      ctx.restore();
    }

    /* The lines run out from the label the dots poured into. */
    const fr = kit.seg(u, RULE0, RULE1);
    if (fr > 0) {
      const reach = Math.max(G.origin - L, R + 8 - G.origin) * kit.ease.out(fr) + 1;
      ctx.save();
      ctx.beginPath(); ctx.rect(G.origin - reach, 0, reach * 2, PLOT_H); ctx.clip();
      ctx.lineWidth = LINE_W; ctx.lineCap = 'butt';
      ctx.strokeStyle = T.subtle;
      ctx.setLineDash(DASH);
      for (const d of G.dashed) { ctx.beginPath(); ctx.moveTo(d.x1, d.y); ctx.lineTo(d.x2, d.y); ctx.stroke(); }
      ctx.setLineDash([]);
      ctx.strokeStyle = T.primary;
      if (G.line) { ctx.beginPath(); ctx.moveTo(G.line.x1, G.line.y); ctx.lineTo(G.line.x2, G.line.y); ctx.stroke(); }
      if (G.joint) {
        const J = G.joint;
        ctx.beginPath(); ctx.moveTo(J.x, J.y1); ctx.lineTo(J.x, J.y2); ctx.stroke();
        if (J.x - J.from > 6) kit.dotted(ctx, J.from + 3, J.y1, J.x - 2, J.y1, { gap: 3, width: 1.1, color: T.subtle });
        if (J.to - J.x > 6) kit.dotted(ctx, J.x + 2, J.y2, J.to - 3, J.y2, { gap: 3, width: 1.1, color: T.primary });
      }
      ctx.restore();
    }
    /* the compared levels' names, with the axes; the label the figure stands for, crisp once the dots have landed */
    ctx.textAlign = 'left'; ctx.textBaseline = 'alphabetic';
    if (ax > 0 && G.dashed.length) {
      ctx.save();
      ctx.globalAlpha = ax;
      ctx.font = kit.labelFont(T);
      ctx.fillStyle = T.muted;
      for (const d of G.dashed) halo(ctx, d.name, d.nx, d.ny);
      ctx.restore();
    }
    const crisp = kit.seg(u, CRISP0, CRISP1);
    const named = [[G.diffLabel, crisp], [G.levelLabel, G.diffLabel ? ax : crisp]];
    ctx.font = G.figFont;
    ctx.fillStyle = T.primary;
    for (const [lab, a] of named) {
      if (!lab || a <= 0) continue;
      ctx.save();
      ctx.globalAlpha = a;
      halo(ctx, lab.text, lab.x, lab.base);
      ctx.restore();
    }
  }

  /* Dates: the first, where the figure's rows begin, the first row after a stretch with no rows, and the last,
     where there is room. Categories: spread evenly, about one per 52px, as series.js labels them. */
  function xLabels(ctx, M, G) {
    if (!M.marks.length) return [];
    const at = [];
    const first = M.marks[0], last = M.marks[M.marks.length - 1];
    if (!M.dates) {
      const b = G.b, room = Math.max(2, Math.floor((b.right - b.left) / 52));
      for (const k of kit.labelIndices(M.marks.length, room)) at.push([M.marks[k], 'center']);
    } else {
      at.push([first, 'left']);
      const start = M.lastRun ? M.lastRun.rows.find((i) => M.values[i] !== null) : undefined;
      for (let k = 1; k < M.marks.length - 1; k++) {
        const i = M.marks[k], prev = M.marks[k - 1];
        if (i === start || M.slot[i] - M.slot[prev] > 3 * M.gap) at.push([i, 'center']);
      }
      if (last !== first) at.push([last, 'right']);
    }
    const out = [];
    let edge = -Infinity;
    at.forEach(([i, align], k) => {
      const text = kit.formatX(M.xs[i], M.dates);
      const w = ctx.measureText(text).width;
      let x = G.X(M.slot[i]);
      if (align === 'left') x -= Math.min(3, G.slotW / 2);
      if (align === 'right') x += Math.min(3, G.slotW / 2);
      const x0 = align === 'left' ? x : align === 'right' ? x - w : x - w / 2;
      const isLast = k === at.length - 1;
      if (x0 < edge + 8) {
        if (!isLast) return;
        while (out.length > 1 && x0 < out[out.length - 1][3] + 8) out.pop();
      }
      out.push([text, x, align, x0 + w]);
      edge = x0 + w;
    });
    return out.map(([text, x, align]) => [text, x, align]);
  }

  function drawPour() {
    const show = prep && prep.dots.length ? kit.seg(u, 0, 0.06) * (1 - kit.seg(u, CRISP0, CRISP1)) : 0;
    if (show <= 0.002) { if (pourCv) pourCv.style.visibility = 'hidden'; return; }
    if (!pourCv) {
      pourCv = kit.h('canvas', 'vk-number-pour', { 'aria-hidden': 'true' });
      pourCv.style.cssText = 'position:absolute;left:0;pointer-events:none;z-index:2';
      root.appendChild(pourCv);
    }
    pourCv.style.visibility = 'visible';
    pourCv.style.top = `${prep.top}px`;
    const ctx = kit.fitCanvas(pourCv, width, prep.height);
    const T = tokens;
    const lift = 2.5 * kit.ease.out(kit.seg(u, 0, 0.14));
    const inkPath = new Path2D(), accentPath = new Path2D();
    for (const P of prep.dots) {
      const pp = kit.seg(u, P.s0, P.s0 + POUR), e = kit.ease.inOut(pp);
      const sy = P.sy - lift;
      const x = bez3(P.sx, P.sx + P.bx, P.tx + P.bx * 0.3, P.tx, e);
      const y = bez3(sy, sy + P.drop, P.ty - 30, P.ty, e) - prep.top;
      disc(pp > 0.5 ? accentPath : inkPath, x, y, kit.lerp(P.r0, P.r1, e) * (1 + 1.1 * Math.sin(Math.PI * pp)));
    }
    ctx.globalAlpha = show;
    ctx.fillStyle = T.ink; ctx.fill(inkPath);
    ctx.fillStyle = T.primary; ctx.fill(accentPath);
  }

  /* The figure in the sentence goes pale while its dots are in flight and inks in again once they have landed, so
     at rest the open figure reads as the pressed control. */
  function ghost() {
    for (const g of figs) {
      let k = 1;
      if (g.column === cur) k = kit.lerp(kit.lerp(1, GHOST, kit.ease.out(kit.seg(u, 0.02, 0.14))), 1, kit.seg(u, CRISP0, CRISP1));
      const c = k > 0.996 ? '' : kit.rgba(tokens.rgb.ink, tokens.rgb.ink[3] * k);
      if (g.el.style.color !== c) g.el.style.color = c;
    }
  }

  /* ---------- the readout ---------- */
  const windowOf = (M) => (M.lastRun ? kit.windowName(M.lastRun.rows.map((i) => M.xs[i]), M.dates) : '');
  function readout() {
    if (!parts.readout) return;
    const M = cur ? models[cur] : null;
    if (!M || !M.vKey) { kit.setReadout(parts.readout, []); return; }
    if (hover === null) {
      const win = windowOf(M);
      kit.setReadout(parts.readout, [{ label: kit.columnLabel(M.vKey) }].concat(win ? [{ swatch: FIG_SWATCH, label: win }] : []));
      return;
    }
    const unit = prep && prep.M === M ? prep.G.unit : kit.unitOf(null, M.columns);
    kit.setReadout(parts.readout, [{ when: kit.formatX(M.xs[hover], M.dates) }, { label: '', value: kit.formatValue(M.values[hover], unit) }]);
  }

  function ariaLabel(M, G) {
    if (!M || !M.vKey) return '';
    const fx = (i) => kit.formatX(M.xs[i], M.dates);
    const val = (v) => kit.formatValue(v, G ? G.unit : null);
    let s = `${kit.columnLabel(M.vKey)} by ${kit.columnLabel(M.xKey || 'row').toLowerCase()}`;
    if (M.marks.length > 1) s += `, ${fx(M.marks[0])} to ${fx(M.marks[M.marks.length - 1])}`;
    if (M.lastRun) {
      const win = windowOf(M);
      s += `. The figure's rows, ${win}, are drawn in the accent, with a line at ${val(M.lastRun.level)}`;
      if (G && G.text) s += ` for ${G.text}`;
      if (G && G.dashed.length) s += `, and a dashed line for ${G.dashed.map((d) => d.name).join(' and ')}`;
    }
    return `${s}.`;
  }

  function setHover(i, from) {
    if (i === hover) { hoverFrom = from; return; }
    hover = i; hoverFrom = from;
    if (i !== null) { ring.x = reduced() ? 1 : 0; ring.v = 0; }
    readout();
    loop.wake();
  }

  /* ---------- the loop: runs while the space opens or closes, the dots pour, or a ring grows ---------- */
  let lastFade = -1, lastH = -1;
  function step(dt) {
    const still = reduced();
    if (cur && cur !== want) {
      u = still ? 0 : u - dt * (want ? SWITCH_SPEED : FOLD_SPEED);
      if (u <= 0) { u = 0; cur = null; prep = null; setHover(null, null); }
    }
    /* the space opens at its final height before anything moves into it, and closes once the series has folded */
    const target = want || cur ? openHeight(opts) : 0;
    if (still) { fh.x = target; fh.v = 0; } else kit.springTo(fh, target, dt, OPEN_S, 0);
    if (Math.abs(fh.x - target) < 0.25 && Math.abs(fh.v) < 2) { fh.x = target; fh.v = 0; }
    if (!cur && want && fh.x > target - 3) {
      cur = want; u = 0;
      prep = preparePour(cur);
      kit.setLabel(parts.plot, ariaLabel(prep.M, prep.G));
      kit.foot(parts.foot, seriesOf(cur), opts);
      readout();
    }
    if (cur && cur === want && prep && u < prep.uEnd) u = still ? prep.uEnd : Math.min(prep.uEnd, u + dt);
    if (still) { ring.x = 1; ring.v = 0; dim.x = hover !== null ? 1 : 0; dim.v = 0; }
    else { kit.springTo(ring, 1, dt, 0.28, 0.15); kit.springTo(dim, hover !== null ? 1 : 0, dt, 0.2, 0); }

    const h = fh.x < 0.05 ? 0 : fh.x;
    if (Math.abs(h - lastH) > 0.01) { root.style.height = `${h.toFixed(2)}px`; lastH = h; }
    const shut = h < 0.5 && !want && !cur;
    if (clip.inert !== shut) { clip.inert = shut; clip.style.visibility = shut ? 'hidden' : 'visible'; }
    const fade = cur ? kit.seg(u, ROWS0, ROWS1) : 0;
    if (Math.abs(fade - lastFade) > 0.002) {
      for (const node of [parts.readout, parts.foot, closer]) if (node) node.style.opacity = fade.toFixed(3);
      lastFade = fade;
    }
    ghost();
    drawChart();
    drawPour();
    const settled = Math.abs(fh.x - target) < 0.01 && Math.abs(fh.v) < 0.01;
    const pouring = !!(cur && prep && (cur !== want || u < prep.uEnd));
    const waiting = !cur && !!want;
    const rings = !still && (ring.x !== 1 || dim.x !== (hover !== null ? 1 : 0));
    if (settled && !pouring && !waiting && pourCv && kit.seg(u, CRISP0, CRISP1) >= 1) pourCv.style.visibility = 'hidden';
    return !settled || pouring || waiting || rings;
  }

  /* ---------- pointer and keys on the open chart ---------- */
  const readable = () => !!(cur && cur === want && prep && u >= MARK0);
  function nearest(px) {
    const M = prep.M, G = prep.G;
    let best = null, dist = Infinity;
    for (const i of M.marks) { const d = Math.abs(G.X(M.slot[i]) - px); if (d < dist) { best = i; dist = d; } }
    return best;
  }
  const onMove = (e) => {
    if (!readable()) return;
    const r = canvas.getBoundingClientRect();
    setHover(nearest(e.clientX - r.left), 'pointer');
  };
  const onLeave = () => { if (hoverFrom === 'pointer') setHover(null, null); };
  parts.plot.addEventListener('pointermove', onMove);
  parts.plot.addEventListener('pointerdown', onMove);
  parts.plot.addEventListener('pointerleave', onLeave);
  const stopKeys = kit.keyNav(parts.plot, {
    count: () => (readable() ? prep.M.marks.length : 0),
    get: () => (hover === null || !prep ? null : prep.M.marks.indexOf(hover)),
    set: (k, why) => {
      if (why === 'blur') { if (hoverFrom === 'key') setHover(null, null); return; }
      setHover(k === null || !prep ? null : prep.M.marks[k], 'key');
    },
    page: 7,
  });
  /* Close folds the open series and hands focus back to its figure in the sentence. */
  const onClose = () => {
    if (!want) return;
    const g = figFor(want);
    want = null;
    syncExpanded();
    loop.wake();
    if (g) g.el.focus({ preventScroll: true });
  };
  closer.addEventListener('click', onClose);

  /* ---------- setup and the handle ---------- */
  function apply() {
    models = {};
    const series = (out && out.series) || {};
    for (const column of Object.keys(series)) models[column] = seriesModel(series[column]);
    if (want && !models[want]) want = null;
    if (cur && !models[cur]) { cur = null; prep = null; u = 0; }
    linkFigures();
    syncExpanded();
    if (cur) {
      prep = preparePour(cur);
      kit.setLabel(parts.plot, ariaLabel(prep.M, prep.G));
      kit.foot(parts.foot, seriesOf(cur), opts);
    }
    hover = null; hoverFrom = null;
    readout();
    loop.wake();
  }
  const stopWidth = kit.observeWidth(parts.plot, (w) => {
    width = w;
    if (cur) prep = preparePour(cur);
    drawChart();
    loop.wake();
  });
  const stopTheme = kit.watchTheme(root, () => {
    const t = kit.readTokens(root);
    if (t.signature !== tokens.signature) { tokens = t; if (cur) prep = preparePour(cur); loop.wake(); }
  });
  const stopDpr = kit.watchDpr(() => loop.wake());
  const stopMotion = kit.watchReducedMotion(() => loop.wake());
  apply();

  return {
    get plot() { return parts.plot; },
    get opened() { return want; },
    /* how far the open series is along its opening, 0 to 1; it runs back to 0 as it folds */
    get progress() { return cur && prep ? Math.min(1, u / prep.uEnd) : 0; },
    open(column) { if (models[column] && want !== column) press(column); },
    close() { if (want) { want = null; syncExpanded(); loop.wake(); } },
    update(next, patch) {
      if (patch) opts = { ...opts, ...patch };
      out = next || {};
      apply();
    },
    destroy() {
      loop.stop(); stopKeys(); stopWidth(); stopTheme(); stopDpr(); stopMotion();
      parts.plot.removeEventListener('pointermove', onMove);
      parts.plot.removeEventListener('pointerdown', onMove);
      parts.plot.removeEventListener('pointerleave', onLeave);
      closer.removeEventListener('click', onClose);
      unlinkFigures();
      root.remove();
    },
  };
}
