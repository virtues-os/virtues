// @ts-nocheck
// Ported from the dot labs chart kit (charts/aligned.js in the design folder), then redrawn as the owner's v2 pick.
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* aligned.js: Event-aligned overlay. kind "chart", mark "aligned".

   Every occurrence of a recurring event lined up at time zero: the usual course of the measure as one line, inside
   a band from the lowest to the highest any occurrence reached at each offset. It shows the typical course of a
   measure before and after something that happens again and again (a session, a meal, a dose, a commute, a
   payday) and how much it varies from one time to the next. It describes the pattern around the event and claims
   nothing about cause.

   The call gives mark "aligned" and event_label, the event in a few words ("Rowing starts", "Payday"). The rows are
   one value for each occurrence at each offset from its start:
     event    a date (or a time) for each occurrence; every row with the same event is one occurrence
     offset   minutes from that occurrence's start, negative before it; 1,440 is a day
     value    the measure: the one other column, aliased as the owner reads it (AS "Heart rate")
   Up to 1,200 rows and 40 events. Offsets are binned by the query: to 5 minutes across a few hours, or to a day
   across a few weeks. A value of null, or a step between two offsets more than 2.5 times the usual step, breaks an
   occurrence, so a stretch with no readings draws a gap rather than a straight line across it.

   Offsets read in the unit the bins call for. When the usual step between offsets is a whole number of days, the
   words read "3 days after", "1 day before" and "On the day", and the axis never ticks between two days. Otherwise
   the words read "20 min after", "1 h 30 min before" and "At the start", with days in front past a day ("2 days
   4 h after"). The axis steps by round lengths, 30 min across a few hours, and its outermost labels say before
   and after: "1 h before", "30 min", "0", "30 min", "1 h", "1 h 30 min", "2 h after".

   What it draws:
   - The usual line, the median at each offset, solid in the primary. An offset that fewer than a quarter of the
     occurrences reach has no usual value, so the line never stands for one stray occurrence.
   - Behind it, a band in a light tint of the primary from the lowest to the highest value at each offset, labelled
     "Your range" where it covers nothing else.
   - Two dots on the line with their values: the peak after the start ("Peak, about 143"), or the low when the
     measure falls, and the point where the line has come back two thirds of the way to where it began ("89").
   - A dotted ink rule at zero carries event_label at the top, on whichever side of the rule is emptier there.
   - The unit comes from kit.unitOf: bpm, steps or any other word is written once above the y axis, hours and
     minutes read as 1 h 20 min and dollars as $45.
   - At rest the readout says where the line begins, its peak and its return: "1 h before, usually 64 bpm  peaks
     20 min in, near 143 bpm  1 h 25 min after, 89 bpm", shortening in a narrow column.
   - Resting on the chart reads the usual line at that offset, with a hairline, a ring and the range there. Resting
     nearer one occurrence's line than the usual line lifts that occurrence as a dotted ink line, dims the rest, and
     the readout gives its date and its value there.
   - Keys: left and right step through the offsets (along the lifted occurrence, or the usual line), up and down
     lift each occurrence in date order and come back to the usual line past either end, Home and End jump, Escape
     lets go.
   - The grid is dotted and the y axis is a rule of fine dots with an ink dot at each end (kit.dotGrid,
     kit.dotAxis). In the frame the band and the line draw behind the frame's sweep; under reduced motion they are
     there at once.

   Contract: see the top of kit.js. Block: readout 26 + plot 200 + foot 26 = 252px, the same as bar and line. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'aligned', kinds: ['chart'], marks: ['aligned'] });

const HEIGHT = kit.PLOT.height;
const PAD = kit.PLOT.pad;
const WORD_TOP = 24;         /* the top pad when a unit word is written above the y axis */
const LEFT_MAX = 84;
const LABEL_W = 76;          /* one offset label, such as "1 h 30 min", gets 76px */
const HIT = 7, HIT_TOUCH = 12;
const MAX_EXACT = 160, BINS = 120;
const BACK = 2 / 3;          /* how far back toward where it began the line has come at its return */
const MOVE_MIN = 0.08;       /* a peak smaller than this share of the y axis is not named */
const DOT_R = 3.2;
const UNIT_MAX = 12;
const TAU = Math.PI * 2;
const HINT = 'Use the left and right arrow keys to read the usual line at each offset, and the up and down arrow keys to lift each time on its own.';

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + HEIGHT + (options.foot === false ? 0 : kit.ROWS.foot);
}

export function box(width) {
  return kit.plotBox(width, HEIGHT, PAD);
}

/* ---------- words for values and offsets ---------- */

const DAY = 1440;
/* Whether offsets read in days: the bins are a whole number of days apart. */
const inDays = (step) => step >= DAY && Math.abs(step / DAY - Math.round(step / DAY)) < 1e-6;
const plural = (n, one) => `${n} ${one}${n === 1 ? '' : 's'}`;
function spanWords(min) {
  const a = Math.round(Math.abs(min));
  if (a < DAY) return kit.formatDuration(a);
  const d = Math.floor(a / DAY), h = Math.round((a - d * DAY) / 60);
  return h ? `${plural(d, 'day')} ${h} h` : plural(d, 'day');
}
/* An offset in words. In days, an offset is read to the nearest day, and zero is the day of the event itself. */
function offsetWords(o, days) {
  if (days) {
    const d = Math.round(o / DAY);
    if (!d) return 'On the day';
    return `${plural(Math.abs(d), 'day')} ${d < 0 ? 'before' : 'after'}`;
  }
  if (Math.abs(o) < 0.5) return 'At the start';
  return `${spanWords(o)} ${o < 0 ? 'before' : 'after'}`;
}
/* How far in an offset after the start is: "20 min in", or "3 days after" for offsets in days. */
const inWords = (o, days) => (days ? offsetWords(o, days).toLowerCase() : Math.abs(o) < 0.5 ? 'at the start' : `${spanWords(o)} in`);
const lower = (s) => s.charAt(0).toLowerCase() + s.slice(1);
/* An axis label: a length, with "before" on the outermost tick left of zero and "after" on the outermost right of it. */
function offsetTick(o, days, end) {
  if (Math.abs(o) < 1e-9) return '0';
  const a = Math.abs(o);
  const len = days ? plural(Math.round(a / DAY), 'day') : spanWords(a);
  return end ? `${len} ${o < 0 ? 'before' : 'after'}` : len;
}
/* Round offsets for the axis: the smallest step that keeps the labels about LABEL_W apart. Offsets binned by the day
   never get a tick between two days. */
function offsetTicks(lo, hi, max, days) {
  const steps = [1, 2, 5, 10, 15, 30, 60, 120, 180, 240, 360, 480, 720, DAY, 2 * DAY, 7 * DAY, 14 * DAY, 28 * DAY]
    .filter((s) => !days || s >= DAY);
  const span = hi - lo || 1;
  const step = steps.find((s) => span / s <= Math.max(1, max - 1)) || steps[steps.length - 1];
  const out = [];
  for (let v = Math.ceil(lo / step - 1e-9) * step; v <= hi + 1e-9; v += step) out.push(Math.round(v * 1000) / 1000);
  return out;
}
const median = (sorted) => {
  const n = sorted.length;
  if (!n) return null;
  return n % 2 ? sorted[(n - 1) / 2] : (sorted[n / 2 - 1] + sorted[n / 2]) / 2;
};
/* The word written once above the y axis: bpm, steps or the call's own unit. Hours, minutes and dollars are in
   every value already. */
function unitWord(unit) {
  if (!unit || unit === 'dollars' || unit === 'hours' || unit === 'minutes') return '';
  return String(unit).slice(0, UNIT_MAX);
}

/* ---------- the model ---------- */

function model(out) {
  const columns = Array.isArray(out && out.columns) ? out.columns : [];
  const rows = Array.isArray(out && out.rows) ? out.rows : [];
  const eKey = columns.includes('event') ? 'event' : columns[0];
  const oKey = columns.includes('offset') ? 'offset' : columns[1];
  const vKey = columns.includes('value') ? 'value' : columns.find((c) => c !== eKey && c !== oKey) || null;
  const num = (v) => (typeof v === 'number' && Number.isFinite(v) ? v : null);
  const byKey = new Map();
  for (const r of rows) {
    const raw = r[eKey];
    const o = num(r[oKey]);
    if (raw === null || raw === undefined || o === null) continue;
    const key = String(raw);
    let e = byKey.get(key);
    if (!e) { e = { key, raw, pts: [] }; byKey.set(key, e); }
    e.pts.push({ o, v: vKey ? num(r[vKey]) : null });
  }
  const events = [...byKey.values()];
  for (const e of events) {
    e.pts.sort((a, b) => a.o - b.o);
    const t = kit.parseTime(typeof e.raw === 'string' ? e.raw : '');
    e.t = t ? t.getTime() : null;
    e.label = kit.formatCell(e.raw);
  }
  if (events.length && events.every((e) => e.t !== null)) events.sort((a, b) => a.t - b.t);

  /* The usual step between two offsets of one occurrence; a step much longer than it is a gap. */
  const gaps = [];
  for (const e of events) for (let k = 1; k < e.pts.length; k++) gaps.push(e.pts[k].o - e.pts[k - 1].o);
  gaps.sort((a, b) => a - b);
  const step = median(gaps) || 1;
  for (const e of events) {
    e.vals = [];
    let prev = null;
    for (const p of e.pts) {
      if (p.v === null) { prev = null; continue; }
      e.vals.push({ o: p.o, v: p.v, cut: !prev || p.o - prev.o > 2.5 * step });
      prev = p;
    }
  }
  const pts = events.flatMap((e) => e.vals);
  const oLo = pts.length ? Math.min(...pts.map((p) => p.o)) : 0;
  const oHi = pts.length ? Math.max(...pts.map((p) => p.o)) : 1;

  /* The usual line and the band: the median, lowest and highest of every occurrence's value at each offset, or in
     each of BINS bins when the offsets do not line up (raw samples rather than binned minutes). */
  const exact = [...new Set(pts.map((p) => p.o))].sort((a, b) => a - b);
  const quorum = Math.max(1, Math.ceil(events.length * 0.25));
  let middle = [];
  let midStep = step;
  if (exact.length <= MAX_EXACT) {
    const at = new Map(exact.map((o) => [o, []]));
    for (const p of pts) at.get(p.o).push(p.v);
    middle = exact.map((o) => ({ o, vs: at.get(o) }));
  } else {
    const w = (oHi - oLo) / BINS || 1;
    midStep = w;
    const bins = Array.from({ length: BINS }, (_, i) => ({ o: oLo + w * (i + 0.5), vs: [] }));
    for (const p of pts) bins[Math.min(BINS - 1, Math.floor((p.o - oLo) / w))].vs.push(p.v);
    middle = bins;
  }
  middle = middle.filter((b) => b.vs.length >= quorum).map((b) => {
    const vs = b.vs.sort((x, y) => x - y);
    return { o: b.o, v: median(vs), lo: vs[0], hi: vs[vs.length - 1], n: vs.length };
  });
  for (let k = 0; k < middle.length; k++) middle[k].cut = k === 0 || middle[k].o - middle[k - 1].o > 2.5 * midStep;

  const values = pts.map((p) => p.v);
  let ticks = [0, 1];
  if (values.length) {
    const lo = Math.min(...values), hi = Math.max(...values);
    ticks = kit.niceTicks(lo, hi);
    if (ticks.length < 2) ticks = [lo, hi === lo ? lo + 1 : hi];
  }
  const unit = kit.unitOf(out, [eKey, vKey]);
  const fmt = (v) => kit.formatValue(v, unit);
  /* a value on the chart: the unit word is above the axis, so bpm and steps read as bare numbers there */
  const short = unit === 'hours' || unit === 'minutes' || unit === 'dollars' ? fmt
    : unit === 'steps' ? (v) => kit.formatValue(v, unit).replace(/ steps$/, '') : (v) => kit.formatNumber(Math.abs(v) >= 100 ? Math.round(v) : v);
  const label = typeof (out && out.event_label) === 'string' && out.event_label.trim() ? out.event_label.trim() : 'The start';
  const M = { columns, rows, eKey, oKey, vKey, events, step, days: inDays(step), oLo, oHi, middle, ticks, yMin: ticks[0], yMax: ticks[ticks.length - 1],
    label, vLabel: vKey ? kit.columnLabel(vKey) : 'Value', unit, fmt, short, tickLabel: short, word: unitWord(unit) };
  Object.assign(M, landmarks(M));
  return M;
}

/* Where the usual line begins, its peak (or low) after the start, and where it has come back two thirds of the way
   to where it began. The peak is left out when the line hardly moves, and the return when it never comes back. */
function landmarks(M) {
  const line = M.middle;
  if (line.length < 2) return { base: null, peak: null, back: null };
  const base = line[0];
  const after = line.filter((p) => p.o > base.o && (base.o >= 0 || p.o >= 0));
  let peak = null;
  for (const p of after) if (!peak || Math.abs(p.v - base.v) > Math.abs(peak.v - base.v)) peak = p;
  if (!peak || Math.abs(peak.v - base.v) < MOVE_MIN * (M.yMax - M.yMin)) return { base, peak: null, back: null };
  const rise = Math.abs(peak.v - base.v);
  const back = line.find((p) => p.o > peak.o && Math.abs(p.v - base.v) <= rise * (1 - BACK)) || null;
  return { base, peak, back, up: peak.v > base.v };
}

function ariaLabel(M) {
  const what = lower(M.vLabel);
  if (!M.events.length) return `Chart of ${what} lined up on ${M.label}, with no rows to draw`;
  const first = M.events[0].label, last = M.events[M.events.length - 1].label;
  const when = M.events.length > 1 ? `every time from ${first} to ${last}` : `on ${first}`;
  let text = `Chart of ${what}, ${when} lined up on ${M.label}, from ${lower(offsetWords(M.oLo, M.days))} to ${lower(offsetWords(M.oHi, M.days))}.`;
  if (M.middle.length > 1) {
    text += ` The usual line runs inside a band from your lowest to your highest at each offset. ${offsetWords(M.base.o, M.days)} it is ${M.fmt(M.base.v)}`;
    if (M.peak) text += `, it ${M.up ? 'peaks' : 'is lowest'} near ${M.fmt(M.peak.v)} ${inWords(M.peak.o, M.days)}`;
    if (M.back) text += `, and it is back to ${M.fmt(M.back.v)} ${lower(offsetWords(M.back.o, M.days))}`;
    text += '.';
  }
  return text;
}

const SW_LIFT = '<svg class="vk-sw" width="16" height="8" viewBox="0 0 16 8" aria-hidden="true"><line x1="1.5" y1="4" x2="14.5" y2="4" style="stroke:var(--vk-ink);stroke-width:1.8;stroke-linecap:round;stroke-dasharray:0 2.4"/></svg>';
const SW_MID = '<svg class="vk-sw" width="16" height="8" viewBox="0 0 16 8" aria-hidden="true"><line x1="1.5" y1="4" x2="14.5" y2="4" style="stroke:var(--vk-s0);stroke-width:2;stroke-linecap:round"/></svg>';

/* ---------- the component ---------- */

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-aligned');
  el.appendChild(root);
  const parts = kit.block(root, { plotHeight: HEIGHT, readout: true, foot: opts.foot !== false, hint: HINT });
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  parts.plot.appendChild(canvas);

  let out = output || {};
  let M = model(out);
  let width = 0;
  let tokens = kit.readTokens(root);
  /* hover: null, or { ev, k }: ev is an occurrence's index (null for the usual line) and k a point on it */
  let hover = null, hoverFrom = null;
  const ring = { x: 1, v: 0 }, dim = { x: 0, v: 0 };
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let clock = 0, revealAt = 0;
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);

  /* ---------- geometry ---------- */
  /* The left pad fits the widest tick label and the top a unit word. Before the rows arrive they are the kit's. */
  let pad = { ...PAD };
  const measure = kit.h('canvas').getContext('2d');
  function fitPad() {
    pad = { ...PAD };
    if (!measure || !M.events.length) return;
    measure.font = kit.labelFont(tokens);
    const widest = Math.max(0, ...M.ticks.map((t) => measure.measureText(M.tickLabel(t)).width));
    pad.left = kit.clamp(Math.ceil(widest) + 10, PAD.left, LEFT_MAX);
    if (M.word) pad.top = WORD_TOP;
  }
  const B = () => kit.plotBox(width, HEIGHT, pad);
  const X = (o) => { const b = B(); return b.left + (M.oHi === M.oLo ? 0.5 : (o - M.oLo) / (M.oHi - M.oLo)) * (b.right - b.left); };
  const Y = (v) => { const b = B(), h = b.bottom - b.top; return b.top + h - ((v - M.yMin) / (M.yMax - M.yMin || 1)) * h; };
  const list = (ev) => (ev === null ? M.middle : (M.events[ev] ? M.events[ev].vals : []));
  const pointOf = (hv) => (hv ? list(hv.ev)[hv.k] || null : null);
  function nearestK(L, o) {
    let best = null, d = Infinity;
    for (let k = 0; k < L.length; k++) { const e = Math.abs(L[k].o - o); if (e < d) { d = e; best = k; } }
    return best;
  }
  /* The value of one line at offset o, between two of its points, or null across a gap. */
  function traceAt(vals, o) {
    if (!vals.length || o < vals[0].o || o > vals[vals.length - 1].o) return null;
    let a = 0, b = vals.length - 1;
    while (b - a > 1) { const m = (a + b) >> 1; if (vals[m].o <= o) a = m; else b = m; }
    const p = vals[a], q = vals[b];
    if (p.o === o) return p.v;
    if (q.o === o) return q.v;
    if (q.cut) return null;
    return kit.lerp(p.v, q.v, (o - p.o) / (q.o - p.o || 1));
  }

  /* ---------- drawing ---------- */
  function tracePath(ctx, vals) {
    ctx.beginPath();
    for (const p of vals) { if (p.cut) ctx.moveTo(X(p.o), Y(p.v)); else ctx.lineTo(X(p.o), Y(p.v)); }
  }
  /* The band: one closed shape for each unbroken run of the usual line, along the highest values and back along
     the lowest. */
  function bandPath(ctx) {
    ctx.beginPath();
    const line = M.middle;
    let start = 0;
    for (let k = 1; k <= line.length; k++) {
      if (k < line.length && !line[k].cut) continue;
      const run = line.slice(start, k);
      run.forEach((p, j) => (j ? ctx.lineTo(X(p.o), Y(p.hi)) : ctx.moveTo(X(p.o), Y(p.hi))));
      for (let j = run.length - 1; j >= 0; j--) ctx.lineTo(X(run[j].o), Y(run[j].lo));
      ctx.closePath();
      start = k;
    }
  }
  function halo(ctx, text, x, y, color) {
    ctx.save();
    ctx.lineJoin = 'round'; ctx.lineWidth = 3; ctx.strokeStyle = tokens.page;
    ctx.strokeText(text, x, y);
    ctx.fillStyle = color; ctx.fillText(text, x, y);
    ctx.restore();
  }
  const overlap = (a, c) => a.x0 < c.x1 + 4 && c.x0 < a.x1 + 4 && a.y0 < c.y1 + 2 && c.y0 < a.y1 + 2;

  /* The offsets along the floor, with before and after on the outermost labels; the ends are kept first. */
  function xLabels(ctx, L, R) {
    const ticks = offsetTicks(M.oLo, M.oHi, Math.max(2, Math.floor((R - L) / LABEL_W)), M.days);
    const neg = ticks.filter((o) => o < -1e-9), pos = ticks.filter((o) => o > 1e-9);
    const ends = new Set([neg[0], pos[pos.length - 1]].filter((o) => o !== undefined));
    const placed = ticks.map((o) => {
      const x = X(o), text = offsetTick(o, M.days, ends.has(o)), w = ctx.measureText(text).width;
      const x0 = kit.clamp(x - w / 2, L - 4, R + pad.right - w);
      return { o, x, text, x0, x1: x0 + w };
    });
    const order = [...placed].sort((a, c) => (ends.has(c.o) ? 1 : 0) - (ends.has(a.o) ? 1 : 0) || (Math.abs(a.o) < 1e-9 ? -1 : 0) - (Math.abs(c.o) < 1e-9 ? -1 : 0));
    const kept = [];
    for (const p of order) if (!kept.some((q) => p.x0 < q.x1 + 8 && q.x0 < p.x1 + 8)) kept.push(p);
    return kept;
  }

  function draw() {
    if (!width) return;
    const ctx = kit.fitCanvas(canvas, width, HEIGHT);
    const T = tokens, b = B();
    const L = b.left, R = b.right, top = b.top, floor = b.bottom;
    const live = mode === 'live';
    const clipX = live && reveal < Infinity ? reveal + 3 : Infinity;
    const labelA = live && !reduced() ? kit.seg(clock - revealAt, 0, 0.3) : 1;
    const passed = (x) => (clipX < Infinity ? kit.seg(clipX - x, 0, 24) : 1);

    /* the grid and the floor */
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, HEIGHT); ctx.clip(); }
    kit.dotGrid(ctx, T, L, R, M.ticks.map(Y).filter((y) => Math.abs(Math.round(y) - floor) >= 1));
    ctx.fillStyle = T.borderStrong;
    ctx.fillRect(L, floor, R - L, 1);
    ctx.restore();

    /* the offsets along the floor */
    ctx.save();
    ctx.font = kit.labelFont(T); ctx.fillStyle = T.muted; ctx.textBaseline = 'alphabetic'; ctx.textAlign = 'left';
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

    if (!M.events.length) return;
    const hv = hover, hp = pointOf(hv);
    const lifted = hv && hv.ev !== null ? hv.ev : null;
    const dimA = kit.lerp(1, lifted !== null ? 0.45 : 1, dim.x);

    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, HEIGHT); ctx.clip(); }

    /* the band from the lowest to the highest */
    ctx.fillStyle = kit.rgba(T.rgb.s0, T.rgb.s0[3] * 0.12 * (lifted !== null ? kit.lerp(1, 0.6, dim.x) : 1));
    bandPath(ctx); ctx.fill();

    /* the rule at zero */
    const x0 = M.oLo <= 0 && M.oHi >= 0 ? Math.round(X(0)) + 0.5 : null;
    if (x0 !== null) kit.dotted(ctx, x0, top, x0, floor, { gap: 3, width: 1.25, color: T.ink });

    /* a hairline at the offset you read, when you read the usual line */
    if (hp && lifted === null) kit.dotted(ctx, X(hp.o), top, X(hp.o), floor, { gap: 4, width: 1, color: T.borderStrong });

    /* the usual line, in the primary */
    ctx.lineCap = 'round'; ctx.lineJoin = 'round'; ctx.lineWidth = 2;
    ctx.strokeStyle = kit.rgba(T.rgb.s0, T.rgb.s0[3] * dimA);
    tracePath(ctx, M.middle); ctx.stroke();

    /* the occurrence you rest on, lifted in ink above the rest */
    if (lifted !== null) {
      ctx.setLineDash([0, 2.4]); ctx.lineWidth = 1.8;
      ctx.strokeStyle = kit.rgba(T.rgb.ink, T.rgb.ink[3] * 0.9);
      tracePath(ctx, M.events[lifted].vals); ctx.stroke();
      ctx.setLineDash([]);
    }

    /* the peak and the return, a dot each on the line */
    ctx.fillStyle = kit.rgba(T.rgb.s0, T.rgb.s0[3] * dimA);
    ctx.beginPath();
    for (const p of [M.peak, M.back]) if (p) { const x = X(p.o), y = Y(p.v); ctx.moveTo(x + DOT_R, y); ctx.arc(x, y, DOT_R, 0, TAU); }
    ctx.fill();
    ctx.restore();

    /* the ring on the point you read */
    if (hp) {
      const col = lifted !== null ? T.rgb.ink : T.rgb.s0;
      const x = X(hp.o), y = Y(hp.v);
      ctx.fillStyle = kit.rgba(col);
      ctx.beginPath(); ctx.arc(x, y, 2.4, 0, TAU); ctx.fill();
      ctx.lineWidth = 1; ctx.strokeStyle = kit.rgba(col, col[3] * 0.9);
      ctx.beginPath(); ctx.arc(x, y, 3.9 + 3.5 * ring.x, 0, TAU); ctx.stroke();
    }

    labels(ctx, T, b, x0, labelA, passed);
  }

  /* The words on the chart: the peak's and the return's values by their dots, the event at the top of the rule on
     its emptier side, and "Your range" by the band where it covers neither the line nor another label. */
  function labels(ctx, T, b, x0, labelA, passed) {
    const L = b.left, R = b.right, top = b.top, floor = b.bottom;
    ctx.save();
    ctx.font = kit.labelFont(T); ctx.textBaseline = 'alphabetic'; ctx.textAlign = 'left';
    const taken = [];
    const boxAt = (x, y, w) => ({ x0: x, x1: x + w, y0: y - 9, y1: y + 3 });
    const inside = (bx) => bx.x0 >= L + 2 && bx.x1 <= R + pad.right && bx.y0 >= top - 6 && bx.y1 <= floor - 2;
    const put = (text, x, y, color, alpha) => {
      const w = ctx.measureText(text).width;
      const bx = boxAt(kit.clamp(x, L + 2, R + pad.right - w), y, w);
      taken.push(bx);
      if (alpha > 0) { ctx.globalAlpha = alpha; halo(ctx, text, bx.x0, y, color); }
    };

    if (M.peak) {
      const x = X(M.peak.o), y = Y(M.peak.v);
      const text = `${M.up ? 'Peak' : 'Low'}, about ${M.short(M.peak.v)}`;
      put(text, x + 7, M.up ? Math.max(top + 4, y - 12) : Math.min(floor - 6, y + 20), T.ink, labelA * passed(x));
    }
    if (M.back) {
      const x = X(M.back.o), y = Y(M.back.v);
      put(M.short(M.back.v), x + 5, M.up ? y - 9 : y + 17, T.muted, labelA * passed(x));
    }

    if (x0 !== null) {
      const w = ctx.measureText(M.label).width, y = top + 10;
      const crowd = (a, z) => {
        let c = 0;
        for (const p of M.middle) { const px = X(p.o); if (px >= a && px <= z && Math.min(Y(p.hi), Y(p.v)) <= y + 5) c += 1; }
        return c + (taken.some((o) => overlap(o, boxAt(a, y, z - a))) ? 1000 : 0);
      };
      const right = x0 + 6 + w <= R + pad.right, left = x0 - 6 - w >= L + 4;
      let side = right ? 'right' : 'left';
      if (right && left && crowd(x0 - 6 - w, x0 - 2) < crowd(x0 + 2, x0 + 6 + w)) side = 'left';
      const tx = side === 'right' ? x0 + 6 : x0 - 6 - w;
      taken.push(boxAt(tx, y, w));
      const a = labelA * passed(x0);
      if (a > 0) { ctx.globalAlpha = a; halo(ctx, M.label, tx, y, T.ink); }
    }

    /* "Your range": just above or below the band, at the first spot from the left where it clears the band, the
       line, the rule and the other words */
    const word = 'Your range', w = ctx.measureText(word).width;
    const bandAt = (x1, x2) => {
      let hi = Infinity, lo = -Infinity;
      for (const p of M.middle) { const px = X(p.o); if (px >= x1 - 4 && px <= x2 + 4) { hi = Math.min(hi, Y(p.hi)); lo = Math.max(lo, Y(p.lo)); } }
      return { hi, lo };
    };
    let spot = null;
    for (let k = 0; k <= 16 && !spot; k++) {
      const x = L + 6 + ((R - L - w - 12) * k) / 16;
      const { hi, lo } = bandAt(x, x + w);
      if (!Number.isFinite(hi)) continue;
      for (const y of [hi - 6, lo + 14]) {
        const bx = boxAt(x, y, w);
        if (!inside(bx) || taken.some((o) => overlap(o, bx))) continue;
        if (x0 !== null && bx.x0 < x0 + 4 && bx.x1 > x0 - 4) continue;
        spot = bx;
        break;
      }
    }
    if (spot) {
      const a = labelA * passed(spot.x1);
      if (a > 0) { ctx.globalAlpha = a; halo(ctx, word, spot.x0, spot.y1 - 3, T.muted); }
    }
    ctx.restore();
  }

  /* ---------- the readout ---------- */
  function readout() {
    if (!parts.readout) return;
    const p = pointOf(hover);
    if (!p) {
      const { base, peak, back } = M;
      if (!base) { kit.fitReadout(parts.readout, [[{ label: M.vLabel }]]); return; }
      const start = { label: `${offsetWords(base.o, M.days)}, usually`, value: M.fmt(base.v) };
      if (!peak) { kit.fitReadout(parts.readout, [[start]]); return; }
      const when = inWords(peak.o, M.days);
      const top = { label: `${M.up ? 'peaks' : 'lowest'} ${when}, near`, value: M.fmt(peak.v) };
      const ret = back ? [{ label: `${lower(offsetWords(back.o, M.days))},`, value: M.fmt(back.v) }] : [];
      kit.fitReadout(parts.readout, [
        [start, top, ...ret],
        [start, top],
        [{ label: `${M.up ? 'Peaks' : 'Lowest'} ${when}, near`, value: M.fmt(peak.v) }],
      ]);
      return;
    }
    if (hover.ev === null) {
      const when = { when: offsetWords(p.o, M.days) };
      const usual = { swatch: SW_MID, label: 'Usually', value: M.fmt(p.v) };
      kit.fitReadout(parts.readout, [
        [when, usual, { label: 'your range', value: `${M.short(p.lo)} to ${M.fmt(p.hi)}` }],
        [when, usual],
      ]);
      return;
    }
    const e = M.events[hover.ev];
    const at = lower(offsetWords(p.o, M.days));
    kit.fitReadout(parts.readout, [
      [{ when: `${e.label}, ${at}` }, { swatch: SW_LIFT, label: M.vLabel, value: M.fmt(p.v) }],
      [{ when: `${e.label}, ${at}` }, { swatch: SW_LIFT, label: '', value: M.fmt(p.v) }],
    ]);
  }

  function setHover(next, from) {
    const same = (a, b) => (a === b) || (a && b && a.ev === b.ev && a.k === b.k);
    if (same(next, hover)) { hoverFrom = from; return; }
    const moved = !hover || !next || hover.ev !== next.ev;
    hover = next; hoverFrom = next ? from : null;
    if (next && moved) { ring.x = reduced() ? 1 : 0; ring.v = 0; }
    readout();
    loop.wake();
  }

  /* ---------- the loop: runs only while a ring grows, an occurrence lifts or the chart is revealed ---------- */
  function step(dt) {
    clock += dt;
    let moving = false;
    const lifting = hover && hover.ev !== null ? 1 : 0;
    if (reduced()) { ring.x = 1; ring.v = 0; dim.x = lifting; dim.v = 0; }
    else {
      kit.springTo(ring, 1, dt, 0.28, 0.15);
      kit.springTo(dim, lifting, dt, 0.2, 0);
      moving = ring.x !== 1 || dim.x !== lifting;
    }
    if (mode === 'live' && !reduced() && (clock - revealAt < 0.35 || reveal < Infinity)) moving = true;
    draw();
    return moving;
  }

  /* ---------- the reveal the frame drives ---------- */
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
    rowsWait(reveal < Infinity);
    loop.wake();
  }

  /* ---------- pointer ---------- */
  /* An occurrence whose line is nearer the pointer than the usual line, and within a few pixels, is lifted;
     anywhere else reads the usual line at that offset. */
  function pick(e) {
    const r = canvas.getBoundingClientRect(), b = B();
    const px = e.clientX - r.left, py = e.clientY - r.top;
    const o = M.oLo + kit.clamp((px - b.left) / Math.max(1, b.right - b.left), 0, 1) * (M.oHi - M.oLo);
    const usual = traceAt(M.middle, o);
    let d = Math.min(e.pointerType === 'touch' ? HIT_TOUCH : HIT, usual === null ? Infinity : Math.abs(Y(usual) - py));
    let best = null;
    M.events.forEach((ev, i) => {
      const v = traceAt(ev.vals, o);
      if (v === null) return;
      const dy = Math.abs(Y(v) - py);
      if (dy < d) { d = dy; best = i; }
    });
    if (best !== null) return { ev: best, k: nearestK(M.events[best].vals, o) };
    const k = nearestK(M.middle, o);
    return k === null ? null : { ev: null, k };
  }
  const ready = () => width && M.events.length;
  const onMove = (e) => {
    if (!ready()) return;
    if (e.pointerType === 'touch' && !e.buttons) return;
    setHover(pick(e), e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onDown = (e) => {
    if (!ready()) return;
    const next = pick(e);
    if (e.pointerType === 'touch' && hoverFrom === 'touch' && hover && next && hover.ev === next.ev && hover.k === next.k) { setHover(null, null); return; }
    setHover(next, e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onLeave = () => { if (hoverFrom === 'pointer') setHover(null, null); };

  /* ---------- keys: left and right along the offsets, up and down through the occurrences ---------- */
  const onKey = (e) => {
    if (e.altKey || e.ctrlKey || e.metaKey || !M.events.length) return;
    const ev = hover ? hover.ev : null;
    const at = pointOf(hover);
    const o = at ? at.o : 0;
    let next;
    switch (e.key) {
      case 'ArrowRight': case 'ArrowLeft': case 'Home': case 'End': case 'PageUp': case 'PageDown': {
        const L = list(ev), n = L.length;
        if (!n) return;
        const k = hover ? hover.k : null;
        let j;
        if (e.key === 'Home') j = 0;
        else if (e.key === 'End') j = n - 1;
        else if (k === null) j = e.key === 'ArrowLeft' || e.key === 'PageUp' ? n - 1 : 0;
        else if (e.key === 'ArrowRight') j = Math.min(n - 1, k + 1);
        else if (e.key === 'ArrowLeft') j = Math.max(0, k - 1);
        else if (e.key === 'PageDown') j = Math.min(n - 1, k + 10);
        else j = Math.max(0, k - 10);
        next = { ev, k: j };
        break;
      }
      case 'ArrowDown': case 'ArrowUp': {
        const n = M.events.length, down = e.key === 'ArrowDown';
        let to;
        if (ev === null) to = down ? 0 : n - 1;
        else { to = ev + (down ? 1 : -1); if (to < 0 || to >= n) to = null; }
        const k = nearestK(list(to), o);
        next = k === null ? null : { ev: to, k };
        break;
      }
      case 'Escape': {
        if (!hover) return;
        if (ev !== null) { const k = nearestK(M.middle, o); next = k === null ? null : { ev: null, k }; }
        else next = null;
        break;
      }
      default: return;
    }
    e.preventDefault();
    setHover(next, 'key');
  };
  const onBlur = () => { if (hoverFrom === 'key' || hoverFrom === 'touch') setHover(null, null); };
  parts.plot.addEventListener('pointermove', onMove);
  parts.plot.addEventListener('pointerdown', onDown);
  parts.plot.addEventListener('pointerleave', onLeave);
  parts.plot.addEventListener('keydown', onKey);
  parts.plot.addEventListener('blur', onBlur);

  /* ---------- setup and the handle ---------- */
  function apply() {
    M = model(out);
    fitPad();
    hover = null; hoverFrom = null;
    kit.setLabel(parts.plot, ariaLabel(M));
    readout();
    kit.foot(parts.foot, out, opts);
    if (mode === 'live') rowsWait(reveal < Infinity);
    draw();
  }
  const stopWidth = kit.observeWidth(parts.plot, (w) => { width = w; readout(); draw(); });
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
      loop.stop(); stopWidth(); stopTheme(); stopDpr(); stopMotion();
      parts.plot.removeEventListener('pointermove', onMove);
      parts.plot.removeEventListener('pointerdown', onDown);
      parts.plot.removeEventListener('pointerleave', onLeave);
      parts.plot.removeEventListener('keydown', onKey);
      parts.plot.removeEventListener('blur', onBlur);
      root.remove();
    },
  };
}
