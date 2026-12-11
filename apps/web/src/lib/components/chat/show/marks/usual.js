// @ts-nocheck
// Ported from the dot labs chart kit (charts/usual.js in the design folder), then redrawn as the owner's v2 pick.
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* usual.js: the baseline band. A measure as a solid line over a band for its usual range, with a dot only on the
   points outside that range, so the stretch that matters stands out from the line. A chart mark: kind "chart",
   mark "baseline".

   It fits any measure that has a usual range of its own. The query says what usual is: each row carries its own
   usual_low and usual_high, such as the middle two thirds of the 90 days before it, so the band can be one steady
   range or one that moves with the season. The band is always the owner's own usual, never a target: there is no
   mean line, no goal and no count, and nothing is colored as good or bad.
   - The band is a light solid tint of the primary. Right of the plot, at the band's end, it is named "Your usual"
     with its latest range under it ("54 to 57").
   - The line is solid in the primary. A point outside the band gets a dot; a point inside it does not. The point
     furthest outside the band in the stretch the readout names is labelled with its value and day ("64 on Oct 20").
   - At rest the readout says the usual range and the stretch outside it that matters most, by when it happened:
     "Your usual 54 to 57 bpm  above it Oct 19 to 22  up to 64 bpm". The stretch is the run of points outside the
     band, all on one side, that strays furthest in total. It never says how many points or days.
   - Rest on a point, or tab to the chart and use the left and right arrow keys (Home, End, Page Up and Page Down
     too, Escape clears): a ring grows on it, and the readout gives its x, its value and, in plain words, whether
     it is within your usual range, above it or below it, with the range itself where it fits.
   - The unit comes from kit.unitOf: bpm, steps or any other word is written once above the y axis and after each
     value in the readout, dollars read as $45, and hours and minutes, or a duration as sql_query writes an interval
     ("0 months 0 days 26100.000000 seconds"), read as 7 h 15 min with a y axis on whole minutes or hours.
   - x is spaced by time when it is dates or times, as series.js spaces a line, else evenly. A null value breaks
     the line; a null usual_low or usual_high leaves the band out there.
   - The grid is dotted and the y axis is a rule of fine dots with an ink dot at each end (kit.dotGrid,
     kit.dotAxis). In the frame the band and the line arrive behind its sweep and the dots grow as it passes them.

   Columns: the x axis first, then the value, then usual_low and usual_high (found by name, low and high work too,
   else the third and fourth columns). 2 to 199 rows.

   Contract: see the top of kit.js. Block: readout 26 + plot 200 + foot 26 = 252px, like series, so the frame holds
   it. Nothing runs while nothing moves. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'usual', kinds: ['chart'], marks: ['baseline'] });

const HEIGHT = kit.PLOT.height;
const PAD = kit.PLOT.pad;
const WORD_TOP = 24;            /* the top pad when a unit word is written above the y axis */
const LEFT_MAX = 84;
const RIGHT_MAX = 110;          /* the most the band's name and range may take right of the plot */
const NAME_GAP = 8;             /* between the plot's right edge and the band's name */
const LABEL_W = 90;
const MAX_ROWS = 199;
const HEAD = 3.2;
const UNIT_MAX = 12;
const GROW = 0.45, GROW_BOUNCE = 0.1;
const TAU = Math.PI * 2;
const WORD = 'Your usual';
const HINT = 'Use the left and right arrow keys to read each point and whether it is within your usual range.';

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + HEIGHT + (options.foot === false ? 0 : kit.ROWS.foot);
}

export function box(width) {
  return kit.plotBox(width, HEIGHT, PAD);
}

/* ---------- values: a number or a duration, as spread.js reads them ---------- */

/* A value as a number: a duration in seconds, so hours, minutes and intervals all draw on one axis. */
function readValue(v, kind, scale) {
  if (v === null || v === undefined || v === '') return null;
  if (kind === 'number') { const n = typeof v === 'number' ? v : Number(String(v).trim()); return Number.isFinite(n) ? n * scale : null; }
  const m = String(v).trim().match(kit.INTERVAL);
  return m ? Number(m[1]) * 30 * 86400 + Number(m[2]) * 86400 + Number(m[3]) : null;
}
/* Seconds as the one length format; rounded to a millionth of a minute first, so 26,370 s (7 h 19.5 min) reads
   7 h 20 min and not what 439.4999... would round to. */
const durationOf = (sec) => kit.formatDuration(Math.round((sec / 60) * 1e6) / 1e6);
function ticksFor(kind, lo, hi) {
  if (kind !== 'duration') {
    const t = kit.niceTicks(lo, hi);
    return t.length >= 2 ? t : [lo, hi === lo ? lo + 1 : hi];
  }
  if (!(hi > lo)) { lo -= 1800; hi += 1800; }
  /* whole hours once the span passes two hours, so a label stays short enough for the margin */
  const step = kit.DURATION_STEPS.find((s) => (hi - lo < 7200 || s >= 3600) && (hi - lo) / s <= 4) || 86400;
  const out = [];
  for (let t = Math.floor(lo / step) * step; t <= Math.ceil(hi / step) * step + 1e-9; t += step) out.push(t);
  return out;
}
/* The word written once above the y axis: bpm, steps or the call's own unit. */
function unitWord(kind, unit) {
  if (kind !== 'number' || !unit || unit === 'dollars') return '';
  return String(unit).slice(0, UNIT_MAX);
}

/* What one point is, from the first column's name: "Day" gives day and days. */
function nouns(label) {
  const w = String(label || '').trim().toLowerCase();
  if (!/^[a-z]+$/.test(w)) return ['point', 'points'];
  if (w === 'date') return ['day', 'days'];
  if (/[^aeiou]y$/.test(w)) return [w, `${w.slice(0, -1)}ies`];
  if (/(s|x|z|ch|sh)$/.test(w)) return [w, `${w}es`];
  return [w, `${w}s`];
}

/* ---------- the model ---------- */

function model(out) {
  const columns = Array.isArray(out && out.columns) ? out.columns : [];
  const rows = (Array.isArray(out && out.rows) ? out.rows : []).slice(0, MAX_ROWS);
  const named = (...want) => { for (const w of want) { const c = columns.find((k) => typeof k === 'string' && k.trim().toLowerCase() === w); if (c !== undefined) return c; } return undefined; };
  const xKey = columns[0];
  const lowKey = named('usual_low', 'low') || columns[2], highKey = named('usual_high', 'high') || columns[3];
  const vKey = columns.find((c, i) => i > 0 && c !== lowKey && c !== highKey);
  const unit = kit.unitOf(out, [xKey, vKey]);
  let kind = vKey ? kit.valueKind(rows.flatMap((r) => [r[vKey], r[lowKey], r[highKey]])) : null;
  /* numbers in hours or minutes draw as durations, in seconds */
  const scale = kind === 'number' && unit === 'hours' ? 3600 : kind === 'number' && unit === 'minutes' ? 60 : 1;
  if (scale !== 1) kind = 'duration';
  const raw = kind === 'duration' && scale !== 1 ? 'number' : kind;
  const xs = rows.map((r) => r[xKey]);
  const dates = kit.isDateColumn(xs) || kit.isTimeColumn(xs);
  let times = null;
  if (dates) {
    const ts = xs.map((v) => { const t = kit.parseTime(v); return t ? t.getTime() : undefined; });
    if (ts.every((t) => t !== undefined)) times = ts;
  }
  const order = times ? rows.map((_, i) => i).sort((a, b) => times[a] - times[b]) : rows.map((_, i) => i);
  const pts = rows.map((r, i) => {
    let lo = raw ? readValue(r[lowKey], raw, scale) : null, hi = raw ? readValue(r[highKey], raw, scale) : null;
    if (lo !== null && hi !== null && lo > hi) [lo, hi] = [hi, lo];
    if (lo === null || hi === null) lo = hi = null;
    return { i, x: xs[i], v: raw ? readValue(r[vKey], raw, scale) : null, lo, hi };
  });
  const values = pts.flatMap((p) => [p.v, p.lo, p.hi]).filter((v) => v !== null);
  const ticks = values.length ? ticksFor(kind, Math.min(...values), Math.max(...values)) : [0, 1];
  const [one, many] = nouns(kit.columnLabel(xKey || ''));
  /* a value in the readout, and as the axis and the chart's labels write it (the unit word is above the axis) */
  const format = (n) => (kind === 'duration' ? durationOf(n) : kit.formatValue(n, unit));
  const short = (n) => (kind === 'duration' ? durationOf(n) : unit === 'dollars' ? kit.formatMoney(n) : unit === 'steps' ? kit.formatValue(n, unit).replace(/ steps$/, '') : kit.formatNumber(n));
  const M = {
    columns, rows, xKey, vKey, lowKey, highKey, kind, unit, format, short, word: unitWord(kind, unit),
    xs, dates, times, order, pts, ticks, one, many,
    tLo: times ? Math.min(...times) : 0, tHi: times ? Math.max(...times) : 0,
    yMin: ticks[0], yMax: ticks[ticks.length - 1],
  };
  M.last = order.map((i) => pts[i]).filter((p) => p.lo !== null).pop() || null;
  M.stretch = stretchOf(M);
  return M;
}

const sideOf = (p) => (p.v === null || p.lo === null ? null : p.v < p.lo ? 'below' : p.v > p.hi ? 'above' : 'within');
const outside = (p) => { const s = sideOf(p); return s === 'above' || s === 'below'; };
const range = (M, p) => `${M.short(p.lo)} to ${M.format(p.hi)}`;

/* The stretch outside your usual that matters most: the run of consecutive points outside the band, all on one
   side, that strays furthest from it in total. { side, from, to, far }: its first and last points and the one
   furthest out. */
function stretchOf(M) {
  let best = null, run = null;
  const close = () => { if (run && (!best || run.sum > best.sum)) best = run; run = null; };
  for (const i of M.order) {
    const p = M.pts[i], side = sideOf(p);
    if (side !== 'above' && side !== 'below') { close(); continue; }
    if (run && run.side !== side) close();
    const by = side === 'above' ? p.v - p.hi : p.lo - p.v;
    if (!run) run = { side, from: p, to: p, far: p, farBy: by, sum: 0 };
    run.to = p; run.sum += by;
    if (by > run.farBy) { run.far = p; run.farBy = by; }
  }
  close();
  return best;
}
/* When a stretch happened, in words: "Oct 19 to 22", "Oct 29 to Nov 2", or one day. */
function whenWords(M, S) {
  const a = kit.formatX(S.from.x, M.dates), b = kit.formatX(S.to.x, M.dates);
  if (S.from === S.to || a === b) return a;
  const ma = a.split(' '), mb = b.split(' ');
  if (M.dates && ma.length === 2 && mb.length === 2 && ma[0] === mb[0]) return `${a} to ${mb[1]}`;
  return `${a} to ${b}`;
}

function ariaLabel(M) {
  const what = kit.columnLabel(M.vKey || 'value');
  if (!M.kind || !M.pts.some((p) => p.v !== null)) return `${what}, with no values to draw.`;
  let s = `Line chart of ${what} by ${kit.columnLabel(M.xKey || 'row')}`;
  if (M.order.length > 1) s += `, from ${kit.formatX(M.xs[M.order[0]], M.dates)} to ${kit.formatX(M.xs[M.order[M.order.length - 1]], M.dates)}`;
  const banded = M.order.map((i) => M.pts[i]).filter((p) => sideOf(p));
  if (!banded.length) return `${s}.`;
  s += `, over a band for your usual range${M.last ? `, lately ${range(M, M.last)}` : ''}.`;
  const inside = banded.filter((p) => sideOf(p) === 'within').length, share = inside / banded.length;
  s += share === 1 ? ` Every ${M.one} sits within it.`
    : share >= 2 / 3 ? ` Most ${M.many} sit within it.`
      : share >= 0.4 ? ` About half of the ${M.many} sit within it.`
        : ` Most ${M.many} sit outside it.`;
  if (M.stretch) s += ` It is ${M.stretch.side} it ${M.stretch.from === M.stretch.to ? 'on' : 'from'} ${whenWords(M, M.stretch)}, ${M.stretch.side === 'above' ? 'up' : 'down'} to ${M.format(M.stretch.far.v)}.`;
  return s;
}

const bandSwatch = '<svg class="vk-sw" width="14" height="10" viewBox="0 0 14 10" aria-hidden="true"><rect x="0" y="1" width="14" height="8" rx="1" style="fill:var(--vk-s0);opacity:.14"/></svg>';
const dotSwatch = '<svg class="vk-sw" width="8" height="8" viewBox="0 0 8 8" aria-hidden="true"><circle cx="4" cy="4" r="2.6" style="fill:var(--vk-s0)"/></svg>';

/* ---------- the component ---------- */

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-usual');
  el.appendChild(root);
  const parts = kit.block(root, { plotHeight: HEIGHT, readout: true, foot: opts.foot !== false, hint: HINT });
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

  /* ---------- geometry, as series.js spaces a line ---------- */
  /* The left pad fits the widest tick label, the right pad the band's name and range, and the top a unit word.
     Before the rows arrive they are the kit's. `nameLines` is what fits right of the plot. */
  let pad = { ...PAD };
  let nameLines = [];
  const measure = kit.h('canvas').getContext('2d');
  function fitPad() {
    pad = { ...PAD };
    nameLines = [];
    if (!measure || !M.rows.length || !M.kind) return;
    measure.font = kit.labelFont(tokens);
    const widest = Math.max(0, ...M.ticks.map((t) => measure.measureText(M.short(t)).width));
    pad.left = kit.clamp(Math.ceil(widest) + 10, PAD.left, LEFT_MAX);
    if (M.word) pad.top = WORD_TOP;
    if (M.last) {
      const lines = [WORD, `${M.short(M.last.lo)} to ${M.short(M.last.hi)}`];
      const w = lines.map((t) => measure.measureText(t).width);
      nameLines = w[1] + NAME_GAP + 4 <= RIGHT_MAX ? lines : [WORD];
      pad.right = Math.ceil(Math.max(...nameLines.map((t) => measure.measureText(t).width)) + NAME_GAP + 4);
    }
  }
  const B = () => kit.plotBox(width, HEIGHT, pad);
  const Y = (v) => { const b = B(), h = b.bottom - b.top; return b.top + h - ((v - M.yMin) / (M.yMax - M.yMin || 1)) * h; };
  function xAt(i) {
    const b = B(), w = b.right - b.left, n = M.rows.length;
    if (M.times) return b.left + (M.tHi === M.tLo ? w / 2 : ((M.times[i] - M.tLo) / (M.tHi - M.tLo)) * w);
    return b.left + (n === 1 ? w / 2 : (i / (n - 1)) * w);
  }

  /* The band: one closed shape for each run of points that have a usual range, along its top and back along its
     bottom. A run of one point is drawn a few px wide so it still shows. */
  function bandPath(ctx) {
    const seq = M.order.map((i) => M.pts[i]);
    ctx.beginPath();
    let run = [];
    const flush = () => {
      if (!run.length) return;
      const ends = run.length === 1 ? [xAt(run[0].i) - 3, xAt(run[0].i) + 3] : null;
      const xs = ends ? ends : run.map((p) => xAt(p.i));
      const ps = ends ? [run[0], run[0]] : run;
      ps.forEach((p, j) => (j ? ctx.lineTo(xs[j], Y(p.hi)) : ctx.moveTo(xs[j], Y(p.hi))));
      for (let j = ps.length - 1; j >= 0; j--) ctx.lineTo(xs[j], Y(ps[j].lo));
      ctx.closePath();
      run = [];
    };
    for (const p of seq) { if (p.lo === null) flush(); else run.push(p); }
    flush();
  }

  /* ---------- drawing ---------- */
  const disc = (p, x, y, r) => { p.moveTo(x + r, y); p.arc(x, y, r, 0, TAU); };
  function halo(ctx, text, x, y, color) {
    ctx.save();
    ctx.lineJoin = 'round'; ctx.lineWidth = 3; ctx.strokeStyle = tokens.page;
    ctx.strokeText(text, x, y);
    ctx.fillStyle = color; ctx.fillText(text, x, y);
    ctx.restore();
  }

  function growth(i) {
    if (mode === 'none') return 1;
    if (born[i] === undefined) return 0;
    if (reduced()) return 1;
    return Math.max(0, kit.stepSpring(clock - born[i], GROW, GROW_BOUNCE));
  }

  function draw() {
    if (!width) return;
    const ctx = kit.fitCanvas(canvas, width, HEIGHT);
    if (!M.rows.length || !M.kind) return;
    const T = tokens, b = B(), L = b.left, R = b.right, top = b.top, floor = b.bottom;
    const live = mode === 'live';
    const clipX = live && reveal < Infinity ? reveal + 3 : Infinity;
    const labelA = live && !reduced() ? kit.seg(clock - revealAt, 0, 0.3) : 1;
    const passed = (x) => (clipX < Infinity ? kit.seg(clipX - x, 0, 24) : 1);
    const hv = hover;

    /* the band, the grid and the floor arrive behind the sweep */
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, HEIGHT); ctx.clip(); }
    ctx.fillStyle = kit.rgba(T.rgb.s0, T.rgb.s0[3] * 0.12);
    bandPath(ctx); ctx.fill();
    kit.dotGrid(ctx, T, L, R, M.ticks.map(Y).filter((y) => Math.abs(Math.round(y) - floor) >= 1));
    ctx.fillStyle = T.borderStrong;
    ctx.fillRect(L, floor, R - L, 1);
    ctx.restore();

    /* x labels, as series.js places them on a line over times */
    ctx.save();
    ctx.font = kit.labelFont(T);
    ctx.fillStyle = T.muted;
    ctx.textBaseline = 'alphabetic';
    const n = M.rows.length;
    const labelled = kit.labelIndices(n, Math.max(2, Math.floor((R - L) / LABEL_W))).map((j) => M.order[j]);
    const placed = labelled.map((i, j) => {
      const x = xAt(i), align = j === labelled.length - 1 && labelled.length > 1 ? 'right' : j === 0 ? 'left' : 'center';
      const text = kit.formatX(M.xs[i], M.dates);
      const w = ctx.measureText(text).width;
      const x0 = align === 'left' ? x : align === 'right' ? x - w : x - w / 2;
      return { x, align, text, x0, x1: x0 + w };
    });
    const kept = [];
    placed.forEach((p, j) => {
      if (j === placed.length - 1) while (kept.length > 1 && p.x0 < kept[kept.length - 1].x1 + 6) kept.pop();
      if (!kept.length || p.x0 >= kept[kept.length - 1].x1 + 6) kept.push(p);
    });
    for (const p of kept) {
      const a = labelA * passed(p.x);
      if (a <= 0) continue;
      ctx.globalAlpha = a; ctx.textAlign = p.align;
      ctx.fillText(p.text, p.x, HEIGHT - 6);
    }
    ctx.restore();

    /* the y axis: fine dots from the foot to the top with an ink dot at each end, and its unit word above it */
    kit.dotAxis(ctx, T, L, top, floor);
    ctx.save();
    ctx.globalAlpha = labelA;
    ctx.font = kit.labelFont(T); ctx.fillStyle = T.muted; ctx.textAlign = 'right'; ctx.textBaseline = 'middle';
    for (const t of M.ticks) ctx.fillText(M.short(t), L - 6, Y(t));
    if (M.word) ctx.fillText(M.word, L - 6, top - 14);
    ctx.restore();

    /* the band's name and latest range, right of the plot at the band's end */
    if (M.last && nameLines.length) {
      const a = labelA * passed(R);
      if (a > 0) {
        ctx.save();
        ctx.globalAlpha = a;
        ctx.font = kit.labelFont(T); ctx.fillStyle = T.muted; ctx.textAlign = 'left'; ctx.textBaseline = 'middle';
        const mid = (Y(M.last.hi) + Y(M.last.lo)) / 2;
        const y = kit.clamp(mid - (nameLines.length - 1) * 7, 7, HEIGHT - 30);
        nameLines.forEach((t, k) => ctx.fillText(t, R + NAME_GAP, y + k * 14));
        ctx.restore();
      }
    }

    /* the guide at the point you rest on */
    if (hv !== null && M.pts[hv].v !== null) kit.dotted(ctx, xAt(hv), top, xAt(hv), floor, { gap: 4, width: 1, color: T.borderStrong });

    /* the line, and a dot on each point outside the band */
    const col = T.rgb.s0;
    const dimA = hv !== null ? kit.lerp(1, 0.45, dim.x) : 1;
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, HEIGHT); ctx.clip(); }
    ctx.strokeStyle = kit.rgba(col); ctx.lineWidth = 1.5; ctx.lineJoin = 'round'; ctx.lineCap = 'round';
    ctx.beginPath();
    let pen = false;
    const pts = [];
    for (const i of M.order) {
      const v = M.pts[i].v, g = growth(i);
      if (v === null || g <= 0) { pen = false; continue; }
      const x = xAt(i), y = floor + (Y(v) - floor) * g;
      if (pen) ctx.lineTo(x, y); else ctx.moveTo(x, y);
      pen = true;
      pts.push([i, x, y, g]);
    }
    ctx.stroke();
    const r0 = kit.clamp(((R - L) / Math.max(1, n)) * 0.6, 1.4, HEAD);
    const heads = [new Path2D(), new Path2D()];
    let ringAt = null;
    for (const [i, x, y, g] of pts) {
      if (!outside(M.pts[i]) && i !== hv) continue;
      const r = r0 * kit.clamp(g * 3, 0, 1) + (i === hv ? 0.6 : 0);
      disc(heads[hv !== null && i !== hv ? 1 : 0], x, y, r);
      if (i === hv) ringAt = [x, y];
    }
    ctx.fillStyle = kit.rgba(col); ctx.fill(heads[0]);
    ctx.fillStyle = kit.rgba(col, col[3] * dimA); ctx.fill(heads[1]);
    ctx.restore();
    if (ringAt) {
      ctx.save();
      ctx.lineWidth = 1;
      ctx.strokeStyle = kit.rgba(col, Math.min(1, col[3] * 1.1) * 0.9);
      ctx.beginPath(); ctx.arc(ringAt[0], ringAt[1], r0 + 1.5 + 3.5 * ring.x, 0, TAU); ctx.stroke();
      ctx.restore();
    }

    /* the point furthest out in the named stretch, with its value and day */
    const S = M.stretch;
    if (S) {
      const p = S.far, x = xAt(p.i), y = Y(p.v);
      const a = labelA * passed(x);
      if (a > 0) {
        ctx.save();
        ctx.globalAlpha = a;
        ctx.font = kit.labelFont(T); ctx.textAlign = 'left'; ctx.textBaseline = 'alphabetic';
        const when = kit.formatX(p.x, M.dates);
        const text = M.dates ? `${M.short(p.v)} on ${when}` : `${M.short(p.v)}, ${when}`;
        const w = ctx.measureText(text).width;
        let x0 = x + 6;
        if (x0 + w > R + pad.right) x0 = x - 6 - w;
        x0 = kit.clamp(x0, L + 4, width - w - 2);
        const ty = S.side === 'above' ? Math.max(top + 2, y - 10) : Math.min(floor - 4, y + 18);
        halo(ctx, text, x0, ty, T.ink);
        ctx.restore();
      }
    }
  }

  /* ---------- the readout ---------- */
  function readout() {
    if (!parts.readout) return;
    const label = kit.columnLabel(M.vKey || 'value');
    if (!M.kind) { kit.fitReadout(parts.readout, [M.vKey ? [{ label }] : []]); return; }
    if (hover === null) {
      if (!M.last) { kit.fitReadout(parts.readout, [[{ label }]]); return; }
      const usual = { label: WORD, value: range(M, M.last) };
      const S = M.stretch;
      if (!S) {
        kit.fitReadout(parts.readout, [[usual, { label: 'within it throughout' }], [usual], [{ swatch: bandSwatch, label: 'Usual', value: range(M, M.last) }]]);
        return;
      }
      const when = whenWords(M, S);
      const far = { label: S.side === 'above' ? 'up to' : 'down to', value: M.format(S.far.v) };
      kit.fitReadout(parts.readout, [
        [usual, { label: `${S.side} it`, value: when }, far],
        [usual, { label: `${S.side} it`, value: when }],
        [{ label: 'Usual', value: range(M, M.last) }, { label: S.side, value: when }],
      ]);
      return;
    }
    const p = M.pts[hover], side = sideOf(p);
    const when = { when: kit.formatX(p.x, M.dates) };
    const value = { swatch: outside(p) ? dotSwatch : '', label, value: p.v === null ? 'No value' : M.format(p.v) };
    const words = { within: 'Within your usual', above: 'Above your usual', below: 'Below your usual' }[side];
    kit.fitReadout(parts.readout, side ? [
      [when, value, { label: `${words}, ${range(M, p)}` }],
      [when, value, { label: words }],
      [when, { ...value, label: '' }, { label: words }],
    ] : [[when, value], [when, { ...value, label: '' }]]);
  }

  function setHover(i, from) {
    if (i === hover) { hoverFrom = from; return; }
    hover = i; hoverFrom = from;
    if (i !== null) { ring.x = reduced() ? 1 : 0; ring.v = 0; }
    readout();
    loop.wake();
  }

  /* ---------- the loop: runs only while a ring grows, the others dim, or the chart arrives ---------- */
  function step(dt) {
    clock += dt;
    let moving = false;
    const want = hover !== null ? 1 : 0;
    if (reduced()) { ring.x = 1; ring.v = 0; dim.x = want; dim.v = 0; }
    else {
      kit.springTo(ring, 1, dt, 0.28, 0.15);
      kit.springTo(dim, want, dt, 0.2, 0);
      moving = ring.x !== 1 || dim.x !== want;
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
    let best = null, dist = Infinity;
    for (const i of M.order) { const d = Math.abs(xAt(i) - px); if (d < dist) { best = i; dist = d; } }
    return best;
  }
  const pick = (e) => nearest(e.clientX - canvas.getBoundingClientRect().left);
  const onMove = (e) => {
    if (!width || !M.rows.length || !M.kind) return;
    if (e.pointerType === 'touch' && !e.buttons) return;
    setHover(pick(e), e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onDown = (e) => {
    if (!width || !M.rows.length || !M.kind) return;
    const i = pick(e);
    if (e.pointerType === 'touch' && hoverFrom === 'touch' && hover === i) { setHover(null, null); return; }
    setHover(i, e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onLeave = () => { if (hoverFrom === 'pointer') setHover(null, null); };
  parts.plot.addEventListener('pointermove', onMove);
  parts.plot.addEventListener('pointerdown', onDown);
  parts.plot.addEventListener('pointerleave', onLeave);
  const stopKeys = kit.keyNav(parts.plot, {
    count: () => (M.kind ? M.rows.length : 0),
    get: () => (hover === null ? null : M.order.indexOf(hover)),
    set: (k, why) => {
      if (why === 'blur') { if (hoverFrom === 'key' || hoverFrom === 'touch') setHover(null, null); return; }
      setHover(k === null ? null : M.order[k], 'key');
    },
    page: 7,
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
    loop.wake();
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
