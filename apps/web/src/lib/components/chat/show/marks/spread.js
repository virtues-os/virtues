// @ts-nocheck
// Ported from the dot labs chart kit (charts/spread.js in the design folder), then redrawn as the owner's v2 pick.
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* spread.js: a dot plot. One dot for each record, stacked in columns by value, so the shape of a distribution
   shows: what is usual, where most values fall and how far the rest reach. A chart mark: kind "chart", mark
   "dotplot".

   The value runs across. The axis is cut into equal bins, and each record is a dot in its bin's column, stacked up
   from the floor, so a column's height is how many records fall in that bin. There is no y axis and no count
   label: the height of the column is the count.
   - The value is a number, a duration or a time of day, read from what the box writes:
       a number                        7.25, or a numeric string, which show.rs makes a number
       a duration                      an interval as sql_query writes it, "0 months 0 days 2700.000000 seconds"
       a time of day                   a timestamp (its clock time is the value), or text "HH:MM" or "HH:MM:SS"
   - A time of day wraps around midnight: the axis is cut at the widest stretch of the clock with no records, so
     times from 10 PM to 1 AM run left to right across midnight rather than splitting at the two ends.
   - Your usual is the median, drawn as a solid line in the primary with its value written at its top, "Usually
     11:20 PM". A band in a tint of the primary covers the middle two thirds of the records and is labelled inside
     its top in words from the first column's name, "Most nights" for a column named Night. Two thirds, so "most"
     is true. Times are rounded to five minutes and durations to the minute for both.
   - The record furthest from your usual is named over its dot with its date and value, "Oct 25, 1:52 AM", so an
     odd one can be found. Its date is the first column's when that column holds dates, else the value's own.
   - At rest the readout says the usual and the band: "Usually 11:20 PM  most nights 10:50 PM to 12:15 AM". A
     number is written in its unit (kit.unitOf: the call's unit, else a column or title word), "Usually 7 h 15 min".
   - Rest on a dot, or tab to the chart and use the left and right arrow keys, which read across the columns and
     up each one: a ring grows on the dot, the others dim, and the readout names its date and value. Home and End
     jump to the lowest and the highest, Escape clears.
   - The bin is a round step of the axis's tick (10 minutes, 15 minutes, a fifth of a tick for a number), chosen
     so the dots are as large as the tallest column allows, up to 6px across, and the columns sit about 22px apart
     where that still fits. Nothing is colored as good or bad: every dot is the primary.

   Columns: one value column, or a first column naming each record (a date, a time or a label) and then the value.
   3 to 400 rows. A null value is left out.

   Contract: see the top of kit.js. Block: readout 26 + plot 176 + foot 26 = 228px. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'spread', kinds: ['chart'], marks: ['dotplot'] });

const HEIGHT = 176;
const PAD = Object.freeze({ top: 8, right: 22, bottom: 22, left: 22 });
const USUAL_Y = 12;          /* the usual's words, on the top line of the plot */
const BAND_TOP = 18;         /* the band starts under the usual's words */
const BAND_WORDS_Y = 32;     /* "Most nights", inside the band's top */
const STACK_TOP = 40;        /* the columns stay under the band's words */
const PITCH_MAX = 7, GAP = 1, BIN_PX = 22;
const TICK_PX = 110;         /* about one axis label per 110px */
const NAME_GAP = 7;          /* the odd one's words sit this far over the columns under them */
const MOST = Object.freeze([1 / 6, 5 / 6]);
const GROW = 0.42, GROW_BOUNCE = 0.08, LEVEL_STEP = 0.022;
const MAX_ROWS = 400;
const TAU = Math.PI * 2;
const HINT = 'Use the left and right arrow keys to read each dot, from the lowest value to the highest.';

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + HEIGHT + (options.foot === false ? 0 : kit.ROWS.foot);
}

export function box(width) {
  return kit.plotBox(width, HEIGHT, PAD);
}

/* ---------- values: a number, a duration or a time of day ---------- */

const CLOCK = /^(\d{1,2}):(\d{2})(?::(\d{2}(?:\.\d+)?))?$/;
const DATE = /^\d{4}-\d{2}-\d{2}$/;
function valueKind(values) {
  const present = values.filter((v) => v !== null && v !== undefined && v !== '');
  if (!present.length) return null;
  if (present.every((v) => (typeof v === 'number' && Number.isFinite(v)) || (typeof v === 'string' && kit.NUMERIC.test(v.trim())))) return 'number';
  if (present.every((v) => typeof v === 'string' && kit.INTERVAL.test(v.trim()))) return 'duration';
  if (present.every((v) => typeof v === 'string' && (CLOCK.test(v.trim()) || (!DATE.test(v.trim()) && kit.parseTime(v.trim()))))) return 'time';
  return null;
}

/* The value as a number in its kind's unit (seconds for a duration, minutes since midnight for a time), and the
   moment it carries, when it is a timestamp. */
function readValue(v, kind) {
  if (v === null || v === undefined || v === '') return null;
  if (kind === 'number') { const n = typeof v === 'number' ? v : Number(String(v).trim()); return Number.isFinite(n) ? { n } : null; }
  const s = String(v).trim();
  if (kind === 'duration') {
    const m = s.match(kit.INTERVAL);
    return m ? { n: Number(m[1]) * 30 * 86400 + Number(m[2]) * 86400 + Number(m[3]) } : null;
  }
  const c = s.match(CLOCK);
  if (c) {
    const h = Number(c[1]), mi = Number(c[2]), se = c[3] ? Number(c[3]) : 0;
    return h < 24 && mi < 60 ? { n: h * 60 + mi + se / 60 } : null;
  }
  const t = kit.parseTime(s);
  return t ? { n: t.getHours() * 60 + t.getMinutes() + t.getSeconds() / 60, t } : null;
}

const clockDate = (min) => { const m = ((min % 1440) + 1440) % 1440; return new Date(2000, 0, 1, Math.floor(m / 60), Math.floor(m % 60)); };
function fmtClock(min, { tick = false } = {}) {
  const d = clockDate(Math.round(min));
  return tick && d.getMinutes() === 0
    ? d.toLocaleTimeString(undefined, { hour: 'numeric' })
    : d.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
}
/* A unit written as a word after the figure (steps, bpm, km), rather than one the figure carries ($, h, min). */
const wordUnit = (u) => !!u && u !== 'dollars' && u !== 'hours' && u !== 'minutes';
/* A value as the words say it. A tick is short: money keeps its $, a word unit is left off, and hours and minutes
   are plain numbers. */
function format(M, n, { tick = false } = {}) {
  if (M.kind === 'time') return fmtClock(n, { tick });
  if (M.kind === 'duration') return kit.formatDuration(n / 60);
  if (!tick) return kit.formatValue(n, M.unit);
  if (M.unit === 'dollars') return kit.formatMoney(n);
  if (!wordUnit(M.unit)) return kit.formatNumber(n);
  const text = kit.formatValue(n, M.unit);
  return text.slice(0, text.lastIndexOf(' '));
}
/* "10:50 PM to 12:15 AM", "6,200 to 10,100 steps" with a word unit written once, or one value when both ends
   read the same. */
function range(M, a, b) {
  const lo = format(M, a), hi = format(M, b);
  if (lo === hi) return lo;
  return `${wordUnit(M.unit) ? format(M, a, { tick: true }) : lo} to ${hi}`;
}
/* The usual and the band's ends as the words say them: times to five minutes, durations to the minute, numbers to
   three figures of the span (8,700 steps across a span of 14,000). */
function roundFor(kind, n, span) {
  if (kind === 'time') return Math.round(n / 5) * 5;
  if (kind === 'duration') return Math.round(n / 60) * 60;
  if (!(span > 0)) return n;
  const step = 10 ** (Math.floor(Math.log10(span)) - 2);
  return Number((Math.round(n / step) * step).toPrecision(12));
}

const fmtDay = (t) => t.toLocaleDateString(undefined, { weekday: 'short', month: 'short', day: 'numeric' });
const fmtDate = (t) => t.toLocaleDateString(undefined, { month: 'short', day: 'numeric' });

/* What one record is, from the first column's name: "Night" gives night and nights, so the band reads "Most
   nights". A name of more than one word, or no first column, gives record and records. */
function nouns(label) {
  const w = String(label || '').trim().toLowerCase();
  if (!/^[a-z]+$/.test(w)) return ['record', 'records'];
  if (w === 'date') return ['day', 'days'];
  if (/[^aeiou]y$/.test(w)) return [w, `${w.slice(0, -1)}ies`];
  if (/(s|x|z|ch|sh)$/.test(w)) return [w, `${w}es`];
  return [w, `${w}s`];
}

function quantile(sorted, p) {
  if (!sorted.length) return NaN;
  const at = (sorted.length - 1) * p, lo = Math.floor(at), hi = Math.ceil(at);
  return sorted[lo] + (sorted[hi] - sorted[lo]) * (at - lo);
}

/* ---------- the axis and the bins ---------- */

/* Tick steps in the kind's unit: seconds for a duration, minutes for a time. A bin is one of the same round steps
   that divides the tick, centered on its multiples, so the columns line up under the labels and a whole value sits
   exactly at its place. */
const DURATION_STEPS = [1, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1200, 1800, 3600, 7200, 10800, 14400, 21600, 43200, 86400];
const CLOCK_STEPS = [1, 2, 5, 10, 15, 20, 30, 60, 120, 180, 240, 360, 720];
const NUMBER_DIVS = [1, 2, 4, 5, 10, 20, 25, 50, 100];
/* the room either side of a run of equal values, so one column still sits inside an axis */
const SPAN_PAD = Object.freeze({ time: 30, duration: 1800 });

function tickStep(kind, lo, hi, count) {
  if (kind === 'number') {
    const t = kit.niceTicks(lo, hi, count);
    return t.length > 1 ? Number((t[1] - t[0]).toPrecision(12)) : 1;
  }
  const steps = kind === 'time' ? CLOCK_STEPS.filter((s) => s >= 5) : DURATION_STEPS;
  const span = Math.max(0, hi - lo), last = steps[steps.length - 1];
  return steps.find((s) => span / s <= count) || last * Math.ceil(span / count / last);
}
function binSteps(kind, tick) {
  if (kind === 'number') return NUMBER_DIVS.map((d) => tick / d);
  const steps = kind === 'time' ? CLOCK_STEPS : DURATION_STEPS;
  const out = steps.filter((s) => s <= tick && Math.abs(tick / s - Math.round(tick / s)) < 1e-9);
  return out.length ? out : [tick];
}

/* ---------- the model ---------- */

function model(out) {
  const columns = Array.isArray(out && out.columns) ? out.columns : [];
  const rows = (Array.isArray(out && out.rows) ? out.rows : []).slice(0, MAX_ROWS);
  const vKey = columns.length ? columns[columns.length - 1] : null;
  const kKey = columns.length > 1 ? columns[0] : null;
  const kind = vKey ? valueKind(rows.map((r) => r[vKey])) : null;
  const keys = kKey ? rows.map((r) => r[kKey]) : [];
  const keyDates = kKey ? kit.isTimeColumn(keys) : false;
  const recs = [];
  if (kind) {
    rows.forEach((r, i) => {
      const val = readValue(r[vKey], kind);
      if (!val) return;
      /* the record's date: the first column's, which names it, else the value's own */
      const keyT = keyDates ? kit.parseTime(r[kKey]) : null;
      const t = keyT || val.t || null;
      let when = '';
      if (keyT) when = DATE.test(String(r[kKey])) || kind === 'time' ? fmtDay(keyT) : `${fmtDay(keyT)}, ${kit.formatTime(keyT)}`;
      else if (val.t) when = fmtDay(val.t);
      else if (kKey) when = kit.formatCell(r[kKey]);
      const name = t ? fmtDate(t) : kKey ? kit.formatCell(r[kKey]) : '';
      recs.push({ i, raw: val.n, v: val.n, when, name, t });
    });
  }
  /* A time of day is cut at the widest stretch of the clock that holds no record, so the records run unbroken. */
  if (kind === 'time' && recs.length > 1) {
    const ms = recs.map((r) => r.raw).sort((a, b) => a - b);
    let start = ms[0], widest = ms[0] + 1440 - ms[ms.length - 1];
    for (let k = 1; k < ms.length; k++) if (ms[k] - ms[k - 1] > widest) { widest = ms[k] - ms[k - 1]; start = ms[k]; }
    for (const r of recs) r.v = r.raw >= start ? r.raw : r.raw + 1440;
  }
  const sorted = recs.map((r) => r.v).sort((a, b) => a - b);
  const lo = sorted.length ? sorted[0] : 0, hi = sorted.length ? sorted[sorted.length - 1] : 1;
  const most = sorted.length >= 3 ? [roundFor(kind, quantile(sorted, MOST[0]), hi - lo), roundFor(kind, quantile(sorted, MOST[1]), hi - lo)] : null;
  const usual = sorted.length ? roundFor(kind, quantile(sorted, 0.5), hi - lo) : null;
  /* the odd one: the record furthest from your usual, the later row on a tie, named only when it falls outside
     where most records fall */
  let odd = -1;
  if (most) {
    let far = -1;
    recs.forEach((r, k) => { const d = Math.abs(r.v - usual); if (d >= far) { far = d; odd = k; } });
    if (recs[odd].v >= most[0] && recs[odd].v <= most[1]) odd = -1;
  }
  const [one, noun] = nouns(kKey ? kit.columnLabel(kKey) : '');
  const unit = kind === 'number' ? kit.unitOf(out, columns) : null;
  /* the window the records cover: the first column's dates when it has them, else the values' own */
  const times = (keyDates ? keys.map((k) => kit.parseTime(k)) : recs.map((r) => r.t)).filter(Boolean).sort((a, b) => a - b);
  return { columns, rows, vKey, kKey, kind, unit, recs, lo, hi, most, usual, odd, one, noun, first: times[0] || null, last: times[times.length - 1] || null };
}

function ariaLabel(M) {
  const what = kit.columnLabel(M.vKey || 'value');
  if (!M.recs.length) return `Dot plot of ${what}, with no values to draw.`;
  const span = M.first && M.last && M.first !== M.last ? `, from ${kit.formatTime(M.first, { withDate: true, withTime: false })} to ${kit.formatTime(M.last, { withDate: true, withTime: false })}` : '';
  let s = `Dot plot of ${what}, one dot for each ${M.one}${span}, stacked in columns where ${M.noun} share a value.`;
  s += ` Usually ${format(M, M.usual)}.`;
  if (M.most) s += ` Most ${M.noun} fall between ${format(M, M.most[0])} and ${format(M, M.most[1])}.`;
  const lowest = M.recs.reduce((a, b) => (b.v < a.v ? b : a)), highest = M.recs.reduce((a, b) => (b.v > a.v ? b : a));
  const [lw, hw] = M.kind === 'time' ? ['earliest', 'latest'] : M.kind === 'duration' ? ['shortest', 'longest'] : ['lowest', 'highest'];
  const at = (r) => (r.when ? ` on ${r.when}` : '');
  s += ` The ${lw} is ${format(M, lowest.v)}${at(lowest)}, and the ${hw} ${format(M, highest.v)}${at(highest)}.`;
  return s;
}

/* ---------- the component ---------- */

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-spread');
  el.appendChild(root);
  const parts = kit.block(root, { plotHeight: HEIGHT, readout: true, foot: opts.foot !== false, hint: HINT });
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  parts.plot.appendChild(canvas);

  let out = output || {};
  let M = model(out);
  let width = 0;
  let G = null;                       /* the layout at this width: x, the bins, the dots, the ticks */
  let tokens = kit.readTokens(root);
  let hover = null, hoverFrom = null; /* an index into G.dots, which run across the columns and up each one */
  const ring = { x: 1, v: 0 }, dim = { x: 0, v: 0 };
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let born = [];
  let clock = 0, revealAt = 0;
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);

  /* ---------- layout ---------- */
  function layout() {
    G = null;
    if (!width || !M.recs.length) return;
    const b = box(width), L = b.left, R = b.right, floor = b.bottom;
    let lo = M.lo, hi = M.hi;
    if (!(hi > lo)) { const pad = SPAN_PAD[M.kind] || Math.abs(lo) * 0.1 || 1; lo -= pad; hi += pad; }
    /* the axis runs from tick to tick, so a label stands at each end */
    const tick = tickStep(M.kind, lo, hi, Math.max(2, Math.floor((R - L) / TICK_PX)));
    const lo0 = Math.floor(lo / tick + 1e-9) * tick;
    const hi0 = Math.max(lo0 + tick, Math.ceil(hi / tick - 1e-9) * tick);
    const X = (v) => L + ((v - lo0) / (hi0 - lo0)) * (R - L);
    const room = floor - 1.5 - STACK_TOP;
    const binOf = (v, s) => kit.clamp(Math.round((v - lo0) / s), 0, Math.round((hi0 - lo0) / s));
    /* the bin: the largest dots the tallest column allows, then columns nearest BIN_PX apart */
    let best = null;
    for (const s of binSteps(M.kind, tick)) {
      const counts = new Map();
      let tallest = 0;
      for (const r of M.recs) { const k = binOf(r.v, s), c = (counts.get(k) || 0) + 1; counts.set(k, c); tallest = Math.max(tallest, c); }
      const binPx = (s / (hi0 - lo0)) * (R - L);
      const pitch = Math.min(PITCH_MAX, binPx, room / tallest);
      const size = Math.round(pitch * 4) / 4, near = -Math.abs(Math.log(binPx / BIN_PX));
      if (!best || size > best.size || (size === best.size && near > best.near)) best = { s, pitch, size, near };
    }
    const s = best.s, pitch = best.pitch;
    const r = Math.max(0.75, (pitch - Math.min(GAP, pitch * 0.2)) / 2);
    /* the dots in reading order: across the columns, then up each one from its lowest value */
    const order = M.recs.map((_, k) => k).sort((a, c) => M.recs[a].v - M.recs[c].v);
    const levels = new Map();
    const dots = order.map((k) => {
      const bin = binOf(M.recs[k].v, s), level = levels.get(bin) || 0;
      levels.set(bin, level + 1);
      const lift = level * pitch;
      return { k, bin, x: X(lo0 + bin * s), y: floor - 1.5 - r - lift, lift, level };
    });
    const ticks = [];
    const n = Math.round((hi0 - lo0) / tick);
    for (let j = 0; j <= n; j++) ticks.push(Number((lo0 + j * tick).toPrecision(12)));
    G = { b, X, r, pitch, dots, ticks };
  }

  function growth(o) {
    if (mode === 'none') return 1;
    if (born[o] === undefined) return 0;
    if (reduced()) return 1;
    return Math.max(0, kit.stepSpring(clock - born[o] - G.dots[o].level * LEVEL_STEP, GROW, GROW_BOUNCE));
  }

  /* ---------- drawing ---------- */
  const disc = (p, x, y, r) => { p.moveTo(x + r, y); p.arc(x, y, r, 0, TAU); };
  const overlaps = (a, c) => a && c && a.x0 < c.x1 && c.x0 < a.x1 && a.y0 < c.y1 && c.y0 < a.y1;

  function draw() {
    if (!width) return;
    const ctx = kit.fitCanvas(canvas, width, HEIGHT);
    if (!G) return;
    const T = tokens, b = G.b, L = b.left, R = b.right, floor = b.bottom;
    const live = mode === 'live';
    const clipX = live && reveal < Infinity ? reveal + 3 : Infinity;
    const labelA = live && !reduced() ? kit.seg(clock - revealAt, 0, 0.3) : 1;
    const bandA = live && !reduced() ? (reveal < Infinity ? 0 : kit.seg(clock - revealAt - 0.15, 0, 0.35)) : 1;
    const s0 = T.rgb.s0;
    const usualX = M.usual === null ? null : G.X(M.usual);
    ctx.font = kit.labelFont(T);
    ctx.textBaseline = 'alphabetic';

    /* the words over the plot, placed first so the odd one's name can keep clear of them */
    let usualWords = null, bandWords = null;
    if (usualX !== null) {
      const text = `Usually ${format(M, M.usual)}`, w = ctx.measureText(text).width;
      const x0 = usualX + 5 + w <= width - 2 ? usualX + 5 : Math.max(2, usualX - 5 - w);
      usualWords = { text, x0, x1: x0 + w, y0: USUAL_Y - 10, y1: USUAL_Y + 3 };
    }
    if (M.most) {
      const xa = G.X(M.most[0]), xb = Math.max(G.X(M.most[1]), xa + 1);
      const text = `Most ${M.noun}`, w = ctx.measureText(text).width;
      const clear = (x) => usualX === null || usualX < x - 4 || usualX > x + w + 4;
      /* inside the band's top left, else its top right, else centered, whichever the usual's line does not cross */
      const tries = xb - xa >= w + 12 ? [xa + 6, xb - 6 - w] : [(xa + xb) / 2 - w / 2];
      let x0 = tries.find(clear);
      if (x0 === undefined) x0 = usualX - 5 - w >= L ? usualX - 5 - w : usualX + 5;
      x0 = kit.clamp(x0, 2, width - 2 - w);
      bandWords = { xa, xb, text, x0, x1: x0 + w, y0: BAND_WORDS_Y - 10, y1: BAND_WORDS_Y + 3 };
    }

    /* where most records fall: a tint of the primary */
    if (bandWords && bandA > 0) {
      ctx.save();
      ctx.globalAlpha = bandA;
      ctx.fillStyle = kit.rgba(s0, s0[3] * 0.12);
      ctx.fillRect(bandWords.xa, BAND_TOP, bandWords.xb - bandWords.xa, floor - BAND_TOP);
      ctx.globalAlpha = bandA * labelA;
      ctx.fillStyle = T.muted;
      ctx.textAlign = 'left';
      ctx.fillText(bandWords.text, bandWords.x0, BAND_WORDS_Y);
      ctx.restore();
    }

    /* the floor and the value axis arrive behind the sweep */
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, HEIGHT); ctx.clip(); }
    ctx.fillStyle = T.borderStrong;
    ctx.fillRect(L, floor, R - L, 1);
    let edge = -Infinity;
    for (const t of G.ticks) {
      const text = format(M, t, { tick: true });
      const w = ctx.measureText(text).width, x = G.X(t), x0 = kit.clamp(x - w / 2, 0, width - w);
      ctx.fillStyle = T.borderStrong;
      ctx.beginPath(); disc(ctx, x, floor + 4, 0.9); ctx.fill();
      if (x0 < edge + 8) continue;
      edge = x0 + w;
      const a = labelA * (clipX < Infinity ? kit.seg(clipX - x, 0, 24) : 1);
      if (a <= 0) continue;
      ctx.globalAlpha = a;
      ctx.fillStyle = T.muted;
      ctx.textAlign = 'left';
      ctx.fillText(text, x0, HEIGHT - 6);
      ctx.globalAlpha = 1;
    }
    ctx.restore();

    /* your usual: a solid line in the primary, its value written at its top. It stops over a column it would
       cross, so every dot in that column still shows. */
    if (usualWords && bandA > 0) {
      let end = floor;
      for (const d of G.dots) if (Math.abs(d.x - usualX) < G.r + 1) end = Math.min(end, d.y - G.r - 3);
      ctx.save();
      ctx.globalAlpha = bandA;
      ctx.fillStyle = T.s0;
      ctx.fillRect(Math.round(usualX) - 0.75, USUAL_Y + 4, 1.5, Math.max(0, end - USUAL_Y - 4));
      ctx.globalAlpha = bandA * labelA;
      ctx.textAlign = 'left';
      ctx.fillText(usualWords.text, usualWords.x0, USUAL_Y);
      ctx.restore();
    }

    /* the dots */
    const hv = hover;
    const dimA = hv !== null ? kit.lerp(1, 0.4, dim.x) : 1;
    const heads = [new Path2D(), new Path2D()];
    for (let o = 0; o < G.dots.length; o++) {
      const d = G.dots[o];
      const g = growth(o);
      if (g <= 0) continue;
      const y = floor - 1.5 - G.r - d.lift * g;
      const r = G.r * kit.clamp(g * 3, 0, 1) + (o === hv ? 0.5 : 0);
      disc(heads[hv !== null && o !== hv ? 1 : 0], d.x, y, r);
    }
    ctx.fillStyle = kit.rgba(s0); ctx.fill(heads[0]);
    ctx.fillStyle = kit.rgba(s0, s0[3] * dimA); ctx.fill(heads[1]);
    if (hv !== null) {
      const d = G.dots[hv];
      ctx.save();
      ctx.lineWidth = 1;
      ctx.strokeStyle = kit.rgba(s0, Math.min(1, s0[3] * 1.1) * 0.9);
      ctx.beginPath(); ctx.arc(d.x, d.y, G.r + 1.5 + 3 * ring.x, 0, TAU); ctx.stroke();
      ctx.restore();
    }

    /* the odd one, named over its dot with its date and value, once every dot has arrived */
    const oddAt = M.odd < 0 ? -1 : G.dots.findIndex((d) => d.k === M.odd);
    if (oddAt >= 0 && clipX === Infinity && growth(oddAt) >= 1) {
      const d = G.dots[oddAt], rec = M.recs[d.k];
      const text = rec.name ? `${rec.name}, ${format(M, rec.v)}` : format(M, rec.v);
      const w = ctx.measureText(text).width;
      let x0 = kit.clamp(d.x - w / 2, 2, width - 2 - w);
      if (usualX !== null && usualX > x0 - 4 && usualX < x0 + w + 4) x0 = kit.clamp(d.x > usualX ? usualX + 6 : usualX - 6 - w, 2, width - 2 - w);
      let top = d.y - G.r;
      for (const e of G.dots) if (e.x + G.r >= x0 - 2 && e.x - G.r <= x0 + w + 2) top = Math.min(top, e.y - G.r);
      const y = top - NAME_GAP;
      const area = { x0, x1: x0 + w, y0: y - 10, y1: y + 3 };
      const crossed = usualX !== null && usualX > x0 - 3 && usualX < x0 + w + 3;
      if (y - 10 >= 0 && !crossed && !overlaps(area, usualWords) && !overlaps(area, bandWords)) {
        ctx.save();
        ctx.globalAlpha = labelA * (hv !== null && hv !== oddAt ? dimA : 1);
        ctx.fillStyle = T.ink;
        ctx.textAlign = 'left';
        ctx.fillText(text, x0, y);
        ctx.restore();
      }
    }
  }

  /* ---------- the readout ---------- */
  function readout() {
    if (!parts.readout) return;
    const label = kit.columnLabel(M.vKey || 'value');
    if (!M.recs.length) { kit.setReadout(parts.readout, M.vKey ? [{ label }] : []); return; }
    if (hover === null || !G) {
      const usual = { label: 'Usually', value: format(M, M.usual) };
      if (!M.most) { kit.fitReadout(parts.readout, [[usual]]); return; }
      const most = range(M, M.most[0], M.most[1]);
      kit.fitReadout(parts.readout, [[usual, { label: `most ${M.noun}`, value: most }], [usual, { label: 'most', value: most }], [usual]]);
      return;
    }
    const rec = M.recs[G.dots[hover].k];
    const bits = rec.when ? [{ when: rec.when }] : [];
    kit.fitReadout(parts.readout, [bits.concat([{ label, value: format(M, rec.v) }]), bits.concat([{ value: format(M, rec.v) }])]);
  }

  function setHover(i, from) {
    if (i === hover) { hoverFrom = from; return; }
    hover = i; hoverFrom = from;
    if (i !== null) { ring.x = reduced() ? 1 : 0; ring.v = 0; }
    readout();
    loop.wake();
  }

  /* ---------- the loop: runs only while a ring grows, the others dim, or the dots arrive ---------- */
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
      if (clock - revealAt < 0.6 || reveal < Infinity) moving = true;
      for (let o = 0; o < born.length; o++) if (born[o] !== undefined && clock - born[o] < 1.4) { moving = true; break; }
    }
    draw();
    return moving;
  }

  /* ---------- the reveal the frame drives ---------- */
  function markBorn() {
    if (!G) return;
    for (let o = 0; o < G.dots.length; o++) if (born[o] === undefined && (reveal === Infinity || G.dots[o].x <= reveal)) born[o] = clock;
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
    if (reveal === Infinity) revealAt = clock;
    markBorn();
    rowsWait(reveal < Infinity);
    loop.wake();
  }

  /* ---------- pointer and keys ---------- */
  function nearest(px, py) {
    if (!G) return null;
    let best = null, dist = Infinity;
    G.dots.forEach((d, n) => {
      const dx = d.x - px, dy = (d.y - py) * 0.5;
      const dd = dx * dx + dy * dy;
      if (dd < dist) { dist = dd; best = n; }
    });
    return best;
  }
  const pick = (e) => { const r = canvas.getBoundingClientRect(); return nearest(e.clientX - r.left, e.clientY - r.top); };
  const onMove = (e) => {
    if (!G) return;
    if (e.pointerType === 'touch' && !e.buttons) return;
    setHover(pick(e), e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onDown = (e) => {
    if (!G) return;
    const i = pick(e);
    if (e.pointerType === 'touch' && hoverFrom === 'touch' && hover === i) { setHover(null, null); return; }
    setHover(i, e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onLeave = () => { if (hoverFrom === 'pointer') setHover(null, null); };
  parts.plot.addEventListener('pointermove', onMove);
  parts.plot.addEventListener('pointerdown', onDown);
  parts.plot.addEventListener('pointerleave', onLeave);
  const stopKeys = kit.keyNav(parts.plot, {
    count: () => (G ? G.dots.length : 0),
    get: () => hover,
    set: (k, why) => {
      if (why === 'blur') { if (hoverFrom === 'key' || hoverFrom === 'touch') setHover(null, null); return; }
      setHover(k, 'key');
    },
  });

  /* ---------- setup and the handle ---------- */
  function apply() {
    M = model(out);
    born = [];
    hover = null; hoverFrom = null;
    layout();
    kit.setLabel(parts.plot, ariaLabel(M));
    readout();
    kit.foot(parts.foot, out, opts);
    if (mode === 'live') { markBorn(); rowsWait(reveal < Infinity); loop.wake(); }
    draw();
  }
  const stopWidth = kit.observeWidth(parts.plot, (w) => {
    width = w;
    const was = hover;
    layout();
    if (was !== null && G && was >= G.dots.length) hover = null;
    if (mode === 'live') markBorn();
    readout();
    draw();
  });
  const stopTheme = kit.watchTheme(root, () => {
    const t = kit.readTokens(root);
    if (t.signature !== tokens.signature) { tokens = t; draw(); }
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
