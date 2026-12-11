// @ts-nocheck
// Ported from the dot labs chart kit (charts/split.js in the design folder), then redrawn as the owner's v2 pick.
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* split.js: the interrupted time series. A dot series split at a known moment, with each side's usual value drawn
   as a line and the difference between them written out beside a bracket, so a change in level at that moment
   reads without any subtraction.

   A chart mark for before and after a dated change that was known before looking at the data: a new schedule, a
   move, a new medication, a new routine. The call gives mark "interrupted", split_at (a date, or the x value the
   change falls on) and split_label (the change in a few words, such as "New schedule"). The rows are a chart's:
   the x axis first, then one numeric value column, 2 to 199 rows. A row whose x is on or after split_at is after
   the change; every other row is before it.

   What it draws:
   - One dot for each row: muted ink before the change, the primary after it, each side joined by a faint dotted
     line that breaks at the change.
   - A dotted ink rule at the change, with split_label at its top on whichever side covers fewer dots. A time in
     the label written as "8 am" or "8:30pm" reads 8 AM and 8:30 PM; the rest of the label stands as the call
     wrote it. A date axis is spaced by time; the rule sits between the last row before and the first row after,
     half a usual step before split_at, so it never runs through a dot.
   - The side after the change has a light tint of the primary behind it.
   - Each side's usual value, its median as percentile_cont reads it, is a solid line across that side: muted
     before, the primary after. The first side's line is labelled "Usually 7 h 20 min" and the second's with its
     value alone, each where it covers no dot; a label with no clear spot is left off, since the readout says it.
   - Right of the plot, a bracket joins the two usual lines with the difference beside it, "53 min" over "less".
     The words never rank the sides or give a cause: less and more are the only words for the difference.
   - The unit comes from kit.unitOf: hours and minutes read as 7 h 20 min, dollars as $1,450, and any other word
     (bpm, steps) is written once above the y axis. A duration axis ticks on whole minutes or hours.
   - At rest the readout says the two usual values and the difference, "Before Oct 30, usually 7 h 20 min  after,
     6 h 27 min  53 min less", shortening its words in a narrow column. Resting on the chart, or tabbing to it
     and using the left and right arrow keys, rings the nearest row and the readout gives its x, its value and its
     side. Home and End jump to the ends and Escape clears.
   - The grid is dotted and the y axis is a rule of fine dots with an ink dot at each end (kit.dotGrid,
     kit.dotAxis). In the frame the dots grow behind its dot, and the lines and labels fade in once it has passed
     them. Under reduced motion everything is there at once.

   Contract: see the top of kit.js. Block: readout 26 + plot 200 + foot 26 = 252px, the same as bar and line. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'split', kinds: ['chart'], marks: ['interrupted'] });

const HEIGHT = kit.PLOT.height;
const PAD = kit.PLOT.pad;
const WORD_TOP = 24;               /* the top pad when a unit word is written above the y axis */
const LEFT_MAX = 84;
const LABEL_W = 80;                /* the room one x label gets, so the dates keep an even, open rhythm */
const INSET_L = 10, INSET_R = 6;   /* the first and last dots stand clear of the y axis and the edge */
const BRACKET = Object.freeze({ gap: 16, arm: 6, text: 6 });   /* right of the plot: to the bracket, its arms, to its words */
const HEAD = 3.2;
const GROW = 0.45, GROW_BOUNCE = 0.1;
const TAU = Math.PI * 2;
const UNIT_MAX = 12;
const MINUTE_STEPS = [1, 2, 5, 10, 15, 20, 30, 60, 120, 180, 240, 360, 720, 1440];

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + HEIGHT + (options.foot === false ? 0 : kit.ROWS.foot);
}

export function box(width) {
  return kit.plotBox(width, HEIGHT, PAD);
}

/* percentile_cont's interpolation, on sorted values */
function quantile(sorted, p) {
  if (!sorted.length) return null;
  const at = (sorted.length - 1) * p, a = Math.floor(at), b = Math.ceil(at);
  return sorted[a] + (sorted[b] - sorted[a]) * (at - a);
}
/* Round minutes for a duration axis: the smallest step that covers the values in three steps or fewer. */
function minuteTicks(lo, hi) {
  if (!(hi > lo)) { lo -= 30; hi += 30; }
  const step = MINUTE_STEPS.find((s) => Math.ceil(hi / s - 1e-9) - Math.floor(lo / s + 1e-9) <= 3) || 1440;
  const out = [];
  for (let t = Math.floor(lo / step + 1e-9) * step; t <= Math.ceil(hi / step - 1e-9) * step + 1e-9; t += step) out.push(t);
  return out;
}
/* A time written as "8 am", "8am" or "8:30 p.m." reads 8 AM or 8:30 PM, as on every axis. */
const CLOCK = /\b(\d{1,2})(?::([0-5]\d))?\s?([ap])\.?\s?m\b\.?/gi;
function clockWords(text) {
  return text.replace(CLOCK, (all, h, m, ap) => (Number(h) >= 1 && Number(h) <= 12 ? `${Number(h)}${m ? `:${m}` : ''} ${ap.toUpperCase()}M` : all));
}
/* The word written once above the y axis: bpm, steps or the call's own unit. Hours, minutes and dollars are in
   every tick label already. */
function unitWord(unit) {
  if (!unit || unit === 'dollars' || unit === 'hours' || unit === 'minutes') return '';
  return String(unit).slice(0, UNIT_MAX);
}

/* ---------- the model ---------- */

function model(out) {
  const columns = Array.isArray(out && out.columns) ? out.columns : [];
  const rows = Array.isArray(out && out.rows) ? out.rows : [];
  const xKey = columns[0];
  const vKey = columns[1] || null;
  const xs = rows.map((r) => r[xKey]);
  const dates = kit.isDateColumn(xs) || kit.isTimeColumn(xs);
  let times = null;
  if (dates) {
    const ts = xs.map((v) => { const t = kit.parseTime(v); return t ? t.getTime() : undefined; });
    if (ts.every((t) => t !== undefined)) times = ts;
  }
  const order = times ? rows.map((_, i) => i).sort((a, b) => times[a] - times[b]) : rows.map((_, i) => i);
  const rank = new Array(rows.length);
  order.forEach((i, k) => { rank[i] = k; });
  const num = (v) => (typeof v === 'number' && Number.isFinite(v) ? v : null);
  const values = rows.map((r) => (vKey ? num(r[vKey]) : null));

  /* which side each row is on */
  const at = out && out.split_at !== undefined && out.split_at !== null ? out.split_at : null;
  let tS = null;
  if (times && typeof at === 'string') { const t = kit.parseTime(at); tS = t ? t.getTime() : null; }
  const side = rows.map((r, i) => {
    if (at === null) return 0;
    if (tS !== null) return times[i] >= tS ? 1 : 0;
    const x = xs[i];
    if (typeof x === 'number' && typeof at === 'number') return x >= at ? 1 : 0;
    const k = order.findIndex((j) => String(xs[j]) === String(at));
    return k >= 0 && rank[i] >= k ? 1 : 0;
  });
  const unit = kit.unitOf(out, columns);
  const duration = unit === 'hours' || unit === 'minutes';
  /* A duration is rounded to a millionth of a minute first, so a median of 7.325 h reads 7 h 20 min and not the
     7 h 19 min that 7.325 * 60 = 439.4999... would round to. */
  const minutesOf = (v) => Math.round((unit === 'hours' ? v * 60 : v) * 1e6) / 1e6;
  const fmt = (v) => (duration ? kit.formatDuration(minutesOf(v)) : kit.formatValue(v, unit));
  const sides = [0, 1].map((s) => {
    const idx = order.filter((i) => side[i] === s && values[i] !== null);
    return { idx, mid: quantile(idx.map((i) => values[i]).sort((a, b) => a - b), 0.5) };
  });

  /* the y axis: whole minutes or hours for a duration, round numbers for anything else */
  const present = values.filter((v) => v !== null);
  let ticks = [0, 1];
  if (present.length) {
    const lo = Math.min(...present), hi = Math.max(...present);
    if (unit === 'hours') ticks = minuteTicks(lo * 60, hi * 60).map((m) => m / 60);
    else if (unit === 'minutes') ticks = minuteTicks(lo, hi);
    else {
      ticks = kit.niceTicks(lo, hi);
      if (ticks.length < 2) ticks = [lo, hi === lo ? lo + 1 : hi];
    }
  }
  const tickLabel = duration || unit === 'dollars' ? fmt : unit === 'steps' ? (v) => fmt(v).replace(/ steps$/, '') : (v) => kit.formatNumber(v);
  const label = typeof (out && out.split_label) === 'string' && out.split_label.trim() ? clockWords(out.split_label.trim()) : 'The change';
  return { columns, rows, xKey, vKey, xs, dates, times, tLo: times ? Math.min(...times) : 0, tHi: times ? Math.max(...times) : 0,
    order, rank, values, side, at, tS, sides, ticks, yMin: ticks[0], yMax: ticks[ticks.length - 1], label, unit, fmt, tickLabel,
    word: unitWord(unit), diff: difference(sides, unit, fmt, duration ? minutesOf : null), vLabel: vKey ? kit.columnLabel(vKey) : 'Value' };
}

/* The after side's usual against the before side's, in words: { value: "53 min", dir: "less" }, the same when the
   two read alike, or null when a side has no rows. A duration subtracts the whole minutes as written, so the
   difference is exactly what a reader gets from the two figures. */
function difference(sides, unit, fmt, minutesOf) {
  const [b, a] = [sides[0].mid, sides[1].mid];
  if (a === null || b === null) return null;
  const d = minutesOf ? Math.round(minutesOf(a)) - Math.round(minutesOf(b)) : a - b;
  const value = minutesOf ? kit.formatDuration(Math.abs(d)) : fmt(Math.abs(d));
  if (fmt(a) === fmt(b) || /^\$?0( |$)/.test(value)) return { value: '', dir: 'the same' };
  const [less, more] = unit === 'steps' ? ['fewer', 'more'] : unit === 'hours' || unit === 'minutes' || unit === 'dollars' ? ['less', 'more'] : ['lower', 'higher'];
  return { value, dir: d < 0 ? less : more };
}
const diffText = (D) => (D.value ? `${D.value} ${D.dir}` : D.dir);
const splitWhen = (M) => (M.at === null ? '' : kit.formatX(M.at, M.dates));

function ariaLabel(M) {
  const what = M.vLabel.charAt(0).toLowerCase() + M.vLabel.slice(1);
  let label = `Dot chart of ${what} by ${kit.columnLabel(M.xKey || 'row').toLowerCase()}`;
  if (M.rows.length > 1) {
    const first = kit.formatX(M.xs[M.order[0]], M.dates), last = kit.formatX(M.xs[M.order[M.order.length - 1]], M.dates);
    label += `, from ${first} to ${last}`;
  }
  if (M.at !== null) label += `, split at ${splitWhen(M)}: ${M.label}`;
  const [b, a] = M.sides;
  label += '.';
  label += b.mid === null ? ' No rows before the change.' : ` Before it, usually ${M.fmt(b.mid)}.`;
  label += a.mid === null ? ' No rows after the change.' : ` After it, usually ${M.fmt(a.mid)}${M.diff ? `, ${diffText(M.diff)}` : ''}.`;
  return label;
}

const dotSwatch = (s) => `<svg class="vk-sw" width="8" height="8" viewBox="0 0 8 8" aria-hidden="true"><circle cx="4" cy="4" r="2.6" style="fill:var(${s ? '--vk-s0' : '--vk-muted'})"/></svg>`;

/* ---------- the component ---------- */

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-split');
  el.appendChild(root);
  const parts = kit.block(root, { plotHeight: HEIGHT, readout: true, foot: opts.foot !== false });
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  parts.plot.appendChild(canvas);

  let out = output || {};
  let M = model(out);
  let width = 0;
  let tokens = kit.readTokens(root);
  let hover = null, hoverFrom = null;
  const ring = { x: 1, v: 0 }, dim = { x: 0, v: 0 };
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let born = [];
  let clock = 0, revealAt = 0;
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);

  /* ---------- geometry ---------- */
  /* The left pad fits the widest tick label, the right pad the bracket's words, and the top a unit word. Before
     the rows arrive they are the kit's. */
  let pad = { ...PAD };
  const measure = kit.h('canvas').getContext('2d');
  function fitPad() {
    pad = { ...PAD };
    if (!measure || !M.rows.length) return;
    measure.font = kit.labelFont(tokens);
    const widest = Math.max(0, ...M.ticks.map((t) => measure.measureText(M.tickLabel(t)).width));
    pad.left = kit.clamp(Math.ceil(widest) + 10, PAD.left, LEFT_MAX);
    if (M.word) pad.top = WORD_TOP;
    if (M.diff) {
      const words = bracketWords();
      measure.font = `500 ${kit.labelFont(tokens)}`;
      const w0 = measure.measureText(words[0]).width;
      measure.font = kit.labelFont(tokens);
      const w = Math.max(w0, words[1] ? measure.measureText(words[1]).width : 0);
      pad.right = Math.ceil(BRACKET.gap + BRACKET.text + w + 4);
    }
  }
  const bracketWords = () => (M.diff.value ? [M.diff.value, M.diff.dir] : [M.diff.dir, '']);
  const B = () => kit.plotBox(width, HEIGHT, pad);
  const Y = (v) => { const b = B(), h = b.bottom - b.top; return b.top + h - ((v - M.yMin) / (M.yMax - M.yMin || 1)) * h; };
  const xOfTime = (t) => { const b = B(); return b.left + INSET_L + (M.tHi === M.tLo ? 0.5 : (t - M.tLo) / (M.tHi - M.tLo)) * (b.right - b.left - INSET_L - INSET_R); };
  function xAt(i) {
    const b = B(), n = M.rows.length;
    if (M.times) return xOfTime(M.times[i]);
    return b.left + INSET_L + (n === 1 ? 0.5 : M.rank[i] / (n - 1)) * (b.right - b.left - INSET_L - INSET_R);
  }
  /* The rule: between the last row before and the first row after, half a usual step before split_at. */
  function ruleX() {
    const b = B();
    const before = M.order.filter((i) => M.side[i] === 0), after = M.order.filter((i) => M.side[i] === 1);
    const xs = M.order.map(xAt), gaps = [];
    for (let k = 1; k < xs.length; k++) gaps.push(xs[k] - xs[k - 1]);
    gaps.sort((a, c) => a - c);
    const half = gaps.length ? gaps[Math.floor(gaps.length / 2)] / 2 : 0;
    const xa = before.length ? xAt(before[before.length - 1]) : b.left;
    const xb = after.length ? xAt(after[0]) : b.right;
    if (!after.length) return M.tS !== null ? kit.clamp(xOfTime(M.tS), xa, b.right) : b.right;
    if (!before.length) return M.tS !== null ? kit.clamp(xOfTime(M.tS) - half, b.left, xb) : b.left;
    if (M.tS !== null) return kit.clamp(xOfTime(M.tS) - half, xa + (xb - xa) * 0.25, xb - (xb - xa) * 0.25);
    return (xa + xb) / 2;
  }

  function growth(i) {
    if (mode === 'none') return 1;
    if (born[i] === undefined) return 0;
    if (reduced()) return 1;
    return Math.max(0, kit.stepSpring(clock - born[i], GROW, GROW_BOUNCE));
  }

  /* ---------- drawing ---------- */
  function halo(ctx, text, x, y, color) {
    ctx.save();
    ctx.lineJoin = 'round'; ctx.lineWidth = 3; ctx.strokeStyle = tokens.page;
    ctx.strokeText(text, x, y);
    ctx.fillStyle = color; ctx.fillText(text, x, y);
    ctx.restore();
  }
  const overlap = (a, c) => a.x0 < c.x1 + 4 && c.x0 < a.x1 + 4 && a.y0 < c.y1 + 2 && c.y0 < a.y1 + 2;

  /* The x labels: the first row, the first row after the change and the last, then every k-th row where they fit. */
  function xLabels(ctx, L, R) {
    const n = M.rows.length;
    const most = Math.max(2, Math.floor((R - L) / LABEL_W));
    const every = Math.max(1, Math.ceil((n - 1) / (most - 1)));
    const firstAfter = M.order.find((i) => M.side[i] === 1);
    const want = [M.order[0]];
    if (firstAfter !== undefined) want.push(firstAfter);
    want.push(M.order[n - 1]);
    for (let k = every; k < n - 1; k += every) want.push(M.order[k]);
    const kept = [];
    for (const i of want) {
      if (kept.some((p) => p.i === i)) continue;
      const x = xAt(i), text = kit.formatX(M.xs[i], M.dates), w = ctx.measureText(text).width;
      const x0 = kit.clamp(x - w / 2, L, R + pad.right - w);
      const p = { i, x, text, x0, x1: x0 + w };
      if (!kept.some((q) => p.x0 < q.x1 + 10 && q.x0 < p.x1 + 10)) kept.push(p);
    }
    return kept;
  }

  function draw() {
    if (!width || !M.rows.length) return;
    const ctx = kit.fitCanvas(canvas, width, HEIGHT);
    const T = tokens, b = B();
    const L = b.left, R = b.right, top = b.top, floor = b.bottom;
    const live = mode === 'live';
    const clipX = live && reveal < Infinity ? reveal + 3 : Infinity;
    const labelA = live && !reduced() ? kit.seg(clock - revealAt, 0, 0.3) : 1;
    const passed = (x) => (clipX < Infinity ? kit.seg(clipX - x, 0, 24) : 1);
    const rx = Math.round(ruleX()) + 0.5;
    const hasAfter = M.sides[1].idx.length > 0 && M.at !== null;

    /* the side after the change, tinted, then the grid and the floor */
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, HEIGHT); ctx.clip(); }
    if (hasAfter && R - rx > 1) {
      ctx.fillStyle = kit.rgba(T.rgb.s0, T.rgb.s0[3] * 0.08);
      ctx.fillRect(rx, top, R - rx, floor - top);
    }
    kit.dotGrid(ctx, T, L, R, M.ticks.map(Y).filter((y) => Math.abs(Math.round(y) - floor) >= 1));
    ctx.fillStyle = T.borderStrong;
    ctx.fillRect(L, floor, R - L, 1);
    ctx.restore();

    /* x labels, each fading in once the dot has passed it */
    ctx.save();
    ctx.font = kit.labelFont(T); ctx.fillStyle = T.muted; ctx.textBaseline = 'alphabetic';
    for (const p of xLabels(ctx, L, R)) {
      const a = labelA * passed(p.x);
      if (a <= 0) continue;
      ctx.globalAlpha = a;
      ctx.fillText(p.text, p.x0, HEIGHT - 6);
    }
    ctx.restore();

    /* the y axis: fine dots from the foot to the top with an ink dot at each end, and its unit word above it */
    kit.dotAxis(ctx, T, L, top, floor);
    ctx.save();
    ctx.globalAlpha = labelA;
    ctx.font = kit.labelFont(T); ctx.fillStyle = T.muted; ctx.textAlign = 'right'; ctx.textBaseline = 'middle';
    for (const t of M.ticks) ctx.fillText(M.tickLabel(t), L - 6, Y(t));
    if (M.word) ctx.fillText(M.word, L - 6, top - 14);
    ctx.restore();

    /* the rule at the change */
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, HEIGHT); ctx.clip(); }
    if (M.at !== null) kit.dotted(ctx, rx, top, rx, floor, { gap: 3, width: 1.25, color: T.ink });
    ctx.restore();

    /* each side's usual value as a solid line across it: muted before, the primary after */
    const spans = [[L + 1, rx - 6], [rx + 6, R]];
    const lineColor = (s) => (s ? T.s0 : kit.rgba(T.rgb.muted, T.rgb.muted[3] * 0.55));
    for (const s of [0, 1]) {
      const S = M.sides[s];
      if (S.mid === null) continue;
      const [a, z] = spans[s];
      if (z - a < 2) continue;
      const fade = labelA * passed(s ? z : a + (z - a) * 0.5);
      if (fade <= 0) continue;
      ctx.save();
      ctx.globalAlpha = fade;
      ctx.strokeStyle = lineColor(s); ctx.lineWidth = 1.5; ctx.lineCap = 'butt';
      const y = Math.round(Y(S.mid)) + 0.5;
      ctx.beginPath(); ctx.moveTo(a, y); ctx.lineTo(z, y); ctx.stroke();
      ctx.restore();
    }

    /* the dots joined faintly on each side, never across the change */
    const hv = hover;
    const dimA = hv !== null ? kit.lerp(1, 0.45, dim.x) : 1;
    const color = (s) => (s ? T.rgb.s0 : T.rgb.muted);
    const n = M.rows.length;
    const spacing = (R - L) / Math.max(1, n - 1);
    const headR = kit.clamp(spacing * 0.36, 1.2, HEAD);
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, HEIGHT); ctx.clip(); }
    if (spacing >= 7) {
      ctx.lineWidth = 1.1; ctx.lineCap = 'round'; ctx.lineJoin = 'round'; ctx.setLineDash([0, 3]);
      for (const s of [0, 1]) {
        const c = color(s);
        ctx.strokeStyle = kit.rgba(c, c[3] * (s ? 0.32 : 0.45) * dimA);
        ctx.beginPath();
        let pen = false;
        for (const i of M.sides[s].idx) {
          const g = growth(i);
          if (g <= 0) { pen = false; continue; }
          const x = xAt(i), y = floor + (Y(M.values[i]) - floor) * g;
          if (pen) ctx.lineTo(x, y); else ctx.moveTo(x, y);
          pen = true;
        }
        ctx.stroke();
      }
      ctx.setLineDash([]);
    }
    ctx.restore();

    /* the bracket right of the plot, from one usual line to the other, with the difference beside it */
    const taken = [];
    const [S0, S1] = M.sides;
    if (M.diff && S0.mid !== null && S1.mid !== null) {
      const fade = labelA * passed(R);
      const ya = Math.round(Y(S0.mid)) + 0.5, yb = Math.round(Y(S1.mid)) + 0.5;
      const bx = Math.round(R + BRACKET.gap) + 0.5;
      const words = bracketWords();
      const mid = (ya + yb) / 2;
      const y0 = words[1] ? mid - 2 : mid + 4;
      if (fade > 0) {
        ctx.save();
        ctx.globalAlpha = fade;
        if (Math.abs(yb - ya) >= 3) {
          ctx.strokeStyle = T.ink; ctx.lineWidth = 1;
          ctx.beginPath(); ctx.moveTo(bx - BRACKET.arm, ya); ctx.lineTo(bx, ya); ctx.lineTo(bx, yb); ctx.lineTo(bx - BRACKET.arm, yb); ctx.stroke();
        }
        ctx.fillStyle = T.ink; ctx.textAlign = 'left'; ctx.textBaseline = 'alphabetic';
        ctx.font = `500 ${kit.labelFont(T)}`;
        ctx.fillText(words[0], bx + BRACKET.text, y0);
        ctx.font = kit.labelFont(T);
        if (words[1]) ctx.fillText(words[1], bx + BRACKET.text, y0 + 14);
        ctx.restore();
      }
      taken.push({ x0: bx - BRACKET.arm, x1: width, y0: y0 - 10, y1: y0 + 18 });
    }

    /* the words: the change at the top of its rule, and each side's usual by its line, each placed where it
       covers the fewest dots */
    ctx.save();
    ctx.font = kit.labelFont(T); ctx.textBaseline = 'alphabetic';
    const dots = [];
    for (let i = 0; i < n; i++) if (M.values[i] !== null) dots.push({ x: xAt(i), y: Y(M.values[i]) });
    const covers = (bx) => dots.reduce((c, d) => c + (d.x + headR + 2 > bx.x0 && d.x - headR - 2 < bx.x1 && d.y + headR + 1 > bx.y0 && d.y - headR - 1 < bx.y1 ? 1 : 0), 0);
    /* points every 4px along the faint lines that join the dots, so a label prefers a spot clear of them too */
    const trail = [];
    if (spacing >= 7) for (const s of [0, 1]) {
      const idx = M.sides[s].idx;
      for (let k = 1; k < idx.length; k++) {
        const x1 = xAt(idx[k - 1]), y1 = Y(M.values[idx[k - 1]]), x2 = xAt(idx[k]), y2 = Y(M.values[idx[k]]);
        const steps = Math.max(1, Math.ceil(Math.hypot(x2 - x1, y2 - y1) / 4));
        for (let j = 1; j < steps; j++) trail.push({ x: kit.lerp(x1, x2, j / steps), y: kit.lerp(y1, y2, j / steps) });
      }
    }
    const crosses = (bx) => trail.reduce((c, d) => c + (d.x > bx.x0 - 2 && d.x < bx.x1 + 2 && d.y > bx.y0 - 1 && d.y < bx.y1 + 1 ? 1 : 0), 0);
    /* no words across the rule at the change: a line through text reads as struck through */
    const fitsIn = (bx) => bx.x0 >= L + 2 && bx.x1 <= R + pad.right && bx.y0 >= top - 4 && bx.y1 <= floor - 2 && !(bx.x0 < rx + 5 && bx.x1 > rx - 5);
    const at = (x0, y, w, cost) => ({ x0, x1: x0 + w, y0: y - 9, y1: y + 3, y, cost });
    function choose(cands) {
      let best = null, score = Infinity;
      cands.forEach((c, k) => {
        if (!fitsIn(c)) return;
        const sc = covers(c) * 10 + crosses(c) * 0.5 + (taken.some((o) => overlap(o, c)) ? 1000 : 0) + c.cost + k * 0.01;
        if (sc < score) { score = sc; best = c; }
      });
      if (best) taken.push(best);
      return best;
    }
    if (M.at !== null) {
      const ruleW = ctx.measureText(M.label).width;
      const rb = choose([at(rx - 6 - ruleW, top + 12, ruleW, 0), at(rx + 6, top + 12, ruleW, 0.05)]);
      const ruleA = labelA * passed(rx);
      if (rb && ruleA > 0) { ctx.globalAlpha = ruleA; halo(ctx, M.label, rb.x0, rb.y, T.ink); }
    }

    /* A side's label sits by its line where it covers no dot, inside its own side, and away from the other side's
       line, so the space the bracket spans stays clear. One with no such spot is left off, since the readout says
       every figure the labels do. */
    const firstSide = S0.mid !== null ? 0 : 1;
    for (const s of [0, 1]) {
      const S = M.sides[s];
      if (S.mid === null) continue;
      const text = s === firstSide ? `Usually ${M.fmt(S.mid)}` : M.fmt(S.mid);
      const w = ctx.measureText(text).width;
      const [a, z] = spans[s];
      const y = Y(S.mid);
      const other = M.sides[1 - s].mid;
      const up = other === null || Y(other) >= y;
      const away = up ? [y - 7, y - 21, y - 35] : [y + 15, y + 29, y + 43];
      const toward = up ? [y + 15, y + 29] : [y - 7, y - 21];
      const xs = s ? [(a + z - w) / 2, a + 4, z - 4 - w] : [a + 8, (a + z - w) / 2, z - 4 - w];
      const cands = [];
      [...away.map((yy, k) => [yy, k * 0.2]), ...toward.map((yy, k) => [yy, 0.7 + k * 0.2])].forEach(([yy, cost]) => {
        for (const x0 of xs) if (x0 >= a - 1 && x0 + w <= z + 1) cands.push(at(x0, yy, w, cost));
      });
      const bx = choose(cands);
      if (!bx || covers(bx) > 0 || taken.some((o) => o !== bx && overlap(o, bx))) continue;
      const fade = labelA * passed(s ? z : bx.x1);
      if (fade <= 0) continue;
      ctx.globalAlpha = fade;
      halo(ctx, text, bx.x0, bx.y, s ? T.s0 : T.muted);
    }
    ctx.restore();

    /* the dots last, so a label never hides one */
    let ringAt = null;
    for (const s of [0, 1]) {
      const c = color(s);
      const heads = [new Path2D(), new Path2D()];
      for (const i of M.sides[s].idx) {
        const g = growth(i);
        if (g <= 0) continue;
        const x = xAt(i), y = floor + (Y(M.values[i]) - floor) * g;
        const r = headR * kit.clamp(g * 3, 0, 1) + (hv === i ? 0.6 : 0);
        const k = hv !== null && hv !== i ? 1 : 0;
        heads[k].moveTo(x + r, y); heads[k].arc(x, y, r, 0, TAU);
        if (hv === i) ringAt = [x, y, c];
      }
      ctx.fillStyle = kit.rgba(c); ctx.fill(heads[0]);
      ctx.fillStyle = kit.rgba(c, c[3] * dimA); ctx.fill(heads[1]);
    }
    if (ringAt) {
      const c = ringAt[2];
      ctx.lineWidth = 1; ctx.strokeStyle = kit.rgba(c, Math.min(1, c[3] * 1.1) * 0.9);
      ctx.beginPath(); ctx.arc(ringAt[0], ringAt[1], headR + 1.5 + 3.5 * ring.x, 0, TAU); ctx.stroke();
    }
  }

  /* ---------- the readout ---------- */
  function readout() {
    if (!parts.readout) return;
    if (hover === null) {
      const [b, a] = M.sides;
      const when = splitWhen(M);
      if (b.mid === null && a.mid === null) { kit.fitReadout(parts.readout, [[{ label: M.vLabel }]]); return; }
      if (a.mid === null || M.at === null) {
        kit.fitReadout(parts.readout, [[{ label: when ? `Before ${when}, usually` : 'Usually', value: M.fmt(b.mid) }, ...(when ? [{ label: 'Nothing after it yet' }] : [])], [{ label: 'Usually', value: M.fmt(b.mid) }]]);
        return;
      }
      if (b.mid === null) { kit.fitReadout(parts.readout, [[{ label: `From ${when}, usually`, value: M.fmt(a.mid) }], [{ label: 'Usually', value: M.fmt(a.mid) }]]); return; }
      const diff = { label: '', value: diffText(M.diff) };
      kit.fitReadout(parts.readout, [
        [{ label: `Before ${when}, usually`, value: M.fmt(b.mid) }, { label: 'after,', value: M.fmt(a.mid) }, diff],
        [{ label: 'Usually', value: M.fmt(b.mid) }, { label: 'after,', value: M.fmt(a.mid) }, diff],
        [{ label: 'Before', value: M.fmt(b.mid) }, { label: 'after', value: M.fmt(a.mid) }, diff],
      ]);
      return;
    }
    const v = M.values[hover];
    const s = M.side[hover];
    const when = { when: kit.formatX(M.xs[hover], M.dates) };
    const value = { swatch: dotSwatch(s), label: '', value: v === null ? '-' : M.fmt(v) };
    kit.fitReadout(parts.readout, [
      [when, value, { label: s ? 'After the change' : 'Before the change' }],
      [when, value, { label: s ? 'After' : 'Before' }],
    ]);
  }

  function setHover(i, from) {
    if (i === hover) { hoverFrom = from; return; }
    hover = i; hoverFrom = from;
    if (i !== null) { ring.x = reduced() ? 1 : 0; ring.v = 0; }
    readout();
    loop.wake();
  }

  /* ---------- the loop ---------- */
  function step(dt) {
    clock += dt;
    let moving = false;
    if (reduced()) { ring.x = 1; ring.v = 0; dim.x = hover !== null ? 1 : 0; dim.v = 0; }
    else {
      kit.springTo(ring, 1, dt, 0.28, 0.15);
      kit.springTo(dim, hover !== null ? 1 : 0, dt, 0.2, 0);
      moving = ring.x !== 1 || dim.x !== (hover !== null ? 1 : 0);
    }
    if (mode === 'live' && !reduced()) {
      if (clock - revealAt < 0.35 || reveal < Infinity) moving = true;
      for (let i = 0; i < born.length; i++) if (born[i] !== undefined && clock - born[i] < 1.2) { moving = true; break; }
    }
    draw();
    return moving;
  }

  /* ---------- the reveal the frame drives ---------- */
  function markBorn() {
    for (let i = 0; i < M.rows.length; i++) if (born[i] === undefined && (reveal === Infinity || xAt(i) <= reveal)) born[i] = clock;
  }
  function rowsWait(on) {
    for (const node of [parts.readout, parts.foot]) {
      if (!node) continue;
      node.classList.toggle('vk-fade', !on && !reduced());
      node.classList.toggle('vk-wait', on);
    }
  }
  function setReveal(x) {
    if (mode === 'none' && x === Infinity) return;
    if (mode === 'none') { mode = 'live'; revealAt = clock; }
    reveal = x;
    if (width) markBorn();
    rowsWait(reveal < Infinity);
    loop.wake();
  }

  /* ---------- pointer and keys ---------- */
  function nearest(px) {
    let best = null, d = Infinity;
    for (let i = 0; i < M.rows.length; i++) { if (M.values[i] === null) continue; const e = Math.abs(xAt(i) - px); if (e < d) { d = e; best = i; } }
    return best;
  }
  const pick = (e) => nearest(e.clientX - canvas.getBoundingClientRect().left);
  const onMove = (e) => {
    if (!width || !M.rows.length) return;
    if (e.pointerType === 'touch' && !e.buttons) return;
    setHover(pick(e), e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onDown = (e) => {
    if (!width || !M.rows.length) return;
    const i = pick(e);
    if (e.pointerType === 'touch' && hoverFrom === 'touch' && hover === i) { setHover(null, null); return; }
    setHover(i, e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onLeave = () => { if (hoverFrom === 'pointer') setHover(null, null); };
  parts.plot.addEventListener('pointermove', onMove);
  parts.plot.addEventListener('pointerdown', onDown);
  parts.plot.addEventListener('pointerleave', onLeave);
  const drawn = () => M.order.filter((i) => M.values[i] !== null);
  const stopKeys = kit.keyNav(parts.plot, {
    count: () => drawn().length,
    get: () => (hover === null ? null : drawn().indexOf(hover)),
    set: (k, why) => {
      if (why === 'blur') { if (hoverFrom === 'key' || hoverFrom === 'touch') setHover(null, null); return; }
      setHover(k === null ? null : drawn()[k], 'key');
    },
  });

  /* ---------- setup and the handle ---------- */
  function apply() {
    M = model(out);
    fitPad();
    born = [];
    hover = null; hoverFrom = null;
    kit.setLabel(parts.plot, ariaLabel(M));
    readout();
    kit.foot(parts.foot, out, opts);
    if (mode === 'live') { if (width) markBorn(); rowsWait(reveal < Infinity); }
    draw();
  }
  const stopWidth = kit.observeWidth(parts.plot, (w) => {
    width = w;
    if (mode === 'live') markBorn();
    readout();
    draw();
  });
  const stopTheme = kit.watchTheme(root, () => {
    const t = kit.readTokens(root);
    if (t.signature !== tokens.signature) { tokens = t; fitPad(); draw(); }
  });
  const stopDpr = kit.watchDpr(() => draw());
  const stopMotion = kit.watchReducedMotion(() => { rowsWait(mode === 'live' && reveal < Infinity); loop.wake(); });
  apply();
  if (mode === 'live') { revealAt = clock; loop.wake(); }

  return {
    plot: parts.plot,
    update(next, patch) {
      if (patch) opts = { ...opts, ...patch };
      out = next || {};
      apply();
    },
    setReveal,
    destroy() {
      loop.stop(); stopKeys(); stopWidth(); stopTheme(); stopDpr(); stopMotion();
      parts.plot.removeEventListener('pointermove', onMove);
      parts.plot.removeEventListener('pointerdown', onDown);
      parts.plot.removeEventListener('pointerleave', onLeave);
      root.remove();
    },
  };
}
