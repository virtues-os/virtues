// @ts-nocheck
// Ported from the dot labs chart kit (charts/series.js in the design folder), then redrawn as the owner's v4 pick.
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* series.js: the line chart. How one to three measures change over an ordered axis, each line named at its end with
   its last value, and the readout saying what is usual.

   mark "line". Bars are drawn by ShowChart.svelte and never reach this module.
   - The first column is the x axis and the next one to three columns are the series. Rows arrive as show.rs shapes
     them: numbers, or null for a gap. A null breaks a line.
   - The y axis takes the range the values span. Hours step by whole hours from a two-hour range up, read "9 h".
   - An x axis whose values are all times is spaced by time and drawn in time order, so a missing night reads as a
     longer step. It is labelled at an even step from the first row: days, weeks when the rows are a week apart, or
     months. Anything else is spaced evenly, in the order the query returned it.
   - Two series where the second is never below the first (asleep and in bed) are one quantity and its bound: the
     gap between them is a light band of the primary, the lower series a solid primary line with a dot on each row,
     and the upper edge a line of dots. Otherwise, with one series or two that cross or three, each series is a
     solid line with a dot on each row: the first in the primary, the second in ink at 60%, the third in subtle ink
     with hollow dots. The last row's dot is larger. The rows' dots show while the rows are at least 6px apart.
   - Each series is named at its end with its last value, its name over its value when one line would take more
     than an eighth of the width ("In bed / 8 h 5 min"). The names replace a legend, and move apart so none overlaps
     another. A unit word the figure already says leaves the name: "Hours asleep" is written "Asleep".
   - Values are written in the chart's unit (kit.unitOf): hours as a length ("7 h 35 min"), minutes as the axis
     counts them ("45 min"), dollars as money.
   - At rest the readout says what is usual, the median of each series: "Usually 6 h 55 min asleep  30 min awake in
     bed" for asleep and in bed, where the band's usual is the time awake in bed; "Usually 6 h 55 min asleep  7 h
     25 min in bed" for two series the words do not fit; "Your usual resting heart rate 54 bpm" for a name that is
     not a unit and a state. A narrow column drops the opening word, then the second figure.
   - Rest on the chart, or tab to it and use the arrow keys: a dotted rule marks the row, a ring grows on each
     point there, and the readout says the row the same way.
   The y axis is a rule of fine dots with an ink dot at its top and its foot, and the grid is dotted (kit.dotAxis,
   kit.dotGrid). In the frame each point grows as the frame's sweep passes it.

   Contract: see the top of kit.js. Block: readout 26 + plot 200 + foot 26 = 252px. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'series', kinds: ['chart'], marks: ['line'] });

const HEIGHT = kit.PLOT.height;
/* The right pad holds the names. Before the rows arrive it is a guess; once they have, it fits the longest line of a
   name, up to RIGHT_SHARE of the width. */
const PAD = Object.freeze({ top: 8, right: 70, bottom: 22, left: 40 });
const RIGHT_MIN = 12, RIGHT_SHARE = 0.22, ONE_LINE_SHARE = 0.125;
const LEFT_MAX = 84;         /* the left pad grows to fit the y axis's widest label, up to this */
const NAME_GAP = 6;          /* between a line's end and its name */
const LINE_H = 14;           /* one line of a name */
const NAME_SEP = 3;          /* between two names */
const LABEL_SPACE = 110;     /* the least room between two date labels on the x axis */
const LABEL_W = 52;          /* the least room for any other x label */
const DAY = 864e5;
const DAY_STEPS = Object.freeze([1, 2, 3, 5, 7, 10, 14, 21, 28]);
const WEEK_STEPS = Object.freeze([7, 14, 21, 28, 56, 91, 182, 364]);
const MONTH_STEPS = Object.freeze([1, 2, 3, 6, 12]);
const MAX_SERIES = 3;
const DOTS_FROM = 6;         /* the rows' own dots show while the rows are at least this far apart */
/* Each series' line and dots. `ring` is the page-colored edge that keeps a dot apart from the line under it. */
const STYLE = Object.freeze([
  Object.freeze({ color: 's0', lw: 1.6, r: 2.2, head: 3.2, ring: 0.8, hollow: false }),
  Object.freeze({ color: 's1', lw: 1.5, r: 2.1, head: 2.9, ring: 0.8, hollow: false }),
  Object.freeze({ color: 's2', lw: 1.4, r: 2.1, head: 2.7, ring: 1, hollow: true }),
]);
/* The band between a series and its bound: its fill and its upper edge, each a share of the primary over the page. */
const BAND = Object.freeze({ fill: 0.14, edge: 0.5, lw: 2, gap: 4.5 });
const GROW = 0.45, GROW_BOUNCE = 0.1;
const TAU = Math.PI * 2;
/* A unit word at either end of a column's name, which the figure already says: "Hours asleep", "Sleep (h)". */
const UNIT_WORD = /^(?:hours?|hrs?|minutes?|mins?)(?:\s+(?:of|spent))?\s+|\s+(?:\((?:h|hrs?|hours?|min|mins|minutes)\)|hours?|hrs?|minutes?|mins?)$/i;
/* Asleep and in bed: the time between them is time awake in bed. */
const ASLEEP = /^(?:time\s+)?(?:asleep|sleep|sleeping|slept)$/i;
const IN_BED = /^(?:time\s+)?(in\s+bed)$/i;

const CSS = '.vk-series .vk-readout.vk-tight{gap:0 12px}.vk-series .vk-readout .vk-fig{gap:4px}';

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + HEIGHT + (options.foot === false ? 0 : kit.ROWS.foot);
}

export function box(width) {
  return kit.plotBox(width, HEIGHT, PAD);
}

const isNum = (v) => typeof v === 'number' && Number.isFinite(v);
function median(list) {
  if (!list.length) return null;
  const s = list.slice().sort((a, b) => a - b), m = s.length >> 1;
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
}

/* A figure in the chart's unit: hours as a length, minutes as the axis counts them ("45 min"), dollars as money,
   any other unit word after the figure. */
function fig(v, unit) {
  if (!isNum(v)) return '-';
  if (unit === 'minutes') return `${kit.formatNumber(Math.round(v))} min`;
  return kit.formatValue(v, unit);
}
/* The y axis over the range the values span. Hours step by whole hours over two hours or more, and by round
   minutes under that, so no tick reads "7 h 30 min" where "7 h" would do. */
function yTicks(lo, hi, unit) {
  if (unit === 'hours' && hi - lo >= 2) {
    const step = [1, 2, 3, 4, 6, 12, 24].find((h) => Math.ceil(hi / h) - Math.floor(lo / h) <= 5) || 24;
    const ticks = [];
    for (let t = Math.floor(lo / step) * step; t <= Math.ceil(hi / step) * step + 1e-9; t += step) ticks.push(t);
    return ticks;
  }
  if (unit === 'hours') return kit.niceTicks(lo * 60, hi * 60).map((m) => m / 60);
  return kit.niceTicks(lo, hi);
}

/* A series' names: `name` as the line's end writes it, "Hours asleep" -> "Asleep"; `words` as a sentence does,
   "asleep"; and `lead`, whether the figure reads before the words ("6 h 55 min asleep") or after a name ("resting
   heart rate 54 bpm"). A figure leads when its unit is a length or steps, or a unit word left the name. */
function namesOf(column, unit) {
  const label = kit.columnLabel(column);
  const bare = label.replace(UNIT_WORD, '').trim();
  const name = bare ? bare.charAt(0).toUpperCase() + bare.slice(1) : label;
  const lead = (bare && bare !== label) || unit === 'hours' || unit === 'minutes' || unit === 'steps';
  return { name, words: bare ? kit.lowerFirst(bare) : '', lead };
}

function model(out) {
  const columns = Array.isArray(out && out.columns) ? out.columns : [];
  const rows = Array.isArray(out && out.rows) ? out.rows : [];
  const xKey = columns[0];
  const series = columns.slice(1, 1 + MAX_SERIES);
  const S = series.length;
  const xs = rows.map((r) => r[xKey]);
  const dates = kit.isDateColumn(xs) || kit.isTimeColumn(xs);
  let times = null;
  if (dates) {
    const ts = xs.map((v) => { const t = kit.parseTime(v); return t ? t.getTime() : undefined; });
    if (ts.every((t) => t !== undefined)) times = ts;
  }
  const tLo = times ? Math.min(...times) : 0;
  const tHi = times ? Math.max(...times) : 0;
  const order = times ? rows.map((_, i) => i).sort((a, b) => times[a] - times[b]) : rows.map((_, i) => i);
  const weekly = !!times && order.length > 1 && order.every((i, j) => {
    if (!j) return true;
    const d = Math.round((times[i] - times[order[j - 1]]) / DAY);
    return d > 0 && d % 7 === 0;
  });
  const unit = kit.unitOf(out, columns);
  const named = series.map((s) => namesOf(s, unit));
  const values = series.flatMap((s) => rows.map((r) => r[s])).filter(isNum);
  let ticks = [0, 1];
  if (values.length) {
    const lo = Math.min(...values), hi = Math.max(...values);
    ticks = yTicks(lo, hi, unit);
    if (ticks.length < 2) ticks = [lo, hi === lo ? lo + 1 : hi];
  }
  /* two series where the second never falls below the first: the gap between them is a band */
  const pairs = S === 2 ? rows.filter((r) => isNum(r[series[0]]) && isNum(r[series[1]])) : [];
  const band = pairs.length >= 2 && pairs.every((r) => r[series[1]] >= r[series[0]] - 1e-9);
  const usual = series.map((s) => median(rows.map((r) => r[s]).filter(isNum)));
  const gap = band ? median(pairs.map((r) => r[series[1]] - r[series[0]])) : null;
  const awake = band && ASLEEP.test(named[0].words) && IN_BED.test(named[1].words) ? `awake ${named[1].words.match(IN_BED)[1]}` : null;
  /* each series' last row with a value, in drawing order */
  const last = series.map((s) => { for (let j = order.length - 1; j >= 0; j--) if (isNum(rows[order[j]][s])) return order[j]; return -1; });
  return {
    columns, rows, xKey, series, named, xs, dates, times, tLo, tHi, order, weekly, unit, usual, gap, awake, band, last,
    ticks, yMin: ticks[0], yMax: ticks[ticks.length - 1],
  };
}

/* The readout writes a part as swatch, name, figure. Where the figure leads its words ("6 h 55 min asleep") it goes
   in the swatch's place, so the kit's readout styles it as a figure. */
const strong = (text) => `<b>${kit.esc(text)}</b>`;
/* One figure as a readout part and as plain text: "6 h 55 min asleep" or "resting heart rate 54 bpm". `open` is
   the sentence's opening word, written before the first part. */
function phrase(M, j, v, open) {
  const value = fig(v, M.unit), N = M.named[j];
  if (N.lead) {
    const words = N.words && !value.toLowerCase().endsWith(N.words.toLowerCase()) ? N.words : '';
    const pre = open ? `<span>${kit.esc(open.lead)}</span>` : '';
    return { part: { swatch: `${pre}${strong(value)}`, label: words }, text: [open && open.lead, value, words].filter(Boolean).join(' ') };
  }
  const label = `${open ? `${open.name} ` : ''}${kit.lowerFirst(N.name)}`;
  return { part: { label, value }, text: `${label} ${value}` };
}
/* The gap's figure: "30 min awake in bed". */
function gapPhrase(M, v) {
  const value = fig(v, M.unit);
  return { part: { swatch: strong(value), label: M.awake }, text: `${value} ${M.awake}` };
}
const OPEN = Object.freeze({ lead: 'Usually', name: 'Your usual' });

/* The readout's levels for a set of values, one per series (null where a row has none), and the gap: each figure in
   words, the first opened by `open`; then without the opening; then the first figure alone. */
function sayLevels(M, vals, gap, open, when) {
  const head = when ? [{ when }] : [];
  const build = (withOpen) => {
    const list = [];
    vals.forEach((v, j) => {
      if (!isNum(v) || (M.awake && j === 1)) return;
      list.push(phrase(M, j, v, withOpen && !list.length ? open : null));
    });
    if (M.awake && isNum(gap)) list.push(gapPhrase(M, gap));
    return list;
  };
  const full = build(!!open), plain = build(false);
  const levels = [head.concat(full.map((p) => p.part))];
  if (open) levels.push(head.concat(plain.map((p) => p.part)));
  if (plain.length > 1) levels.push(head.concat(plain.slice(0, 1).map((p) => p.part)));
  return { levels, text: full.map((p) => p.text).join(' and ') };
}

function ariaLabel(M) {
  let label = `Line chart of ${kit.listWords(M.series.map(kit.columnLabel))} by ${kit.columnLabel(M.xKey || 'row')}`;
  if (M.rows.length > 1) {
    const first = kit.formatX(M.xs[M.order[0]], M.dates), last = kit.formatX(M.xs[M.order[M.order.length - 1]], M.dates);
    if (first && last) label += `, from ${first} to ${last}`;
  }
  if (M.band) label += `, with the gap between ${M.named[0].words || M.named[0].name} and ${M.named[1].words || M.named[1].name} shaded`;
  const usual = sayLevels(M, M.usual, M.gap, OPEN, null).text;
  if (usual) label += `. ${usual.charAt(0).toUpperCase()}${usual.slice(1)}`;
  return `${label}.`;
}

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  kit.ensureCss('series', CSS);
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-series');
  el.appendChild(root);
  const blk = kit.block(root, { plotHeight: HEIGHT, readout: true, foot: opts.foot !== false });
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  blk.plot.appendChild(canvas);

  let out = output || {};
  let M = model(out);
  let width = 0;
  let tokens = kit.readTokens(root);
  let hover = null, hoverFrom = null;
  const ring = { x: 1, v: 0 };
  /* The reveal: 'none' draws everything at once; 'live' grows each point as the frame's sweep passes it. */
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let born = [];
  let clock = 0, revealAt = 0;
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);

  /* ---------- geometry ---------- */
  let left = PAD.left, right = PAD.right, twoLine = true;
  const measure = kit.h('canvas').getContext('2d');
  const B = () => kit.plotBox(width, HEIGHT, { ...PAD, left, right });
  const Y = (v) => {
    const b = B(), plotH = b.bottom - b.top;
    return b.top + plotH - ((v - M.yMin) / (M.yMax - M.yMin || 1)) * plotH;
  };
  function xAt(i) {
    const b = B(), plotW = b.right - b.left, n = M.rows.length;
    if (M.times) return b.left + (M.tHi === M.tLo ? plotW / 2 : ((M.times[i] - M.tLo) / (M.tHi - M.tLo)) * plotW);
    return b.left + (n === 1 ? plotW / 2 : (i / (n - 1)) * plotW);
  }

  function growth(i) {
    if (mode === 'none') return 1;
    if (born[i] === undefined) return 0;
    if (reduced()) return 1;
    return Math.max(0, kit.stepSpring(clock - born[i], GROW, GROW_BOUNCE));
  }

  /* The names at the line ends, without their places. */
  function nameItems() {
    const items = [];
    M.series.forEach((s, j) => {
      const i = M.last[j];
      if (i < 0) return;
      const name = M.named[j].name, value = fig(M.rows[i][s], M.unit);
      /* a name the figure already says, "Steps" beside "7,863 steps", is left to the figure */
      if (value.toLowerCase().endsWith(` ${name.toLowerCase()}`)) items.push({ j, i, one: value, two: [value] });
      else items.push({ j, i, one: `${name} ${value}`, two: [name, value] });
    });
    return items;
  }
  /* The pads: on the left, room for the y axis's widest label; on the right, room for the names, one line each when
     the longest fits in an eighth of the width, else a name over its value. */
  function fitPads() {
    if (!measure) return;
    measure.font = kit.labelFont(tokens);
    const wOf = (t) => measure.measureText(t).width;
    left = kit.clamp(Math.ceil(Math.max(0, ...M.ticks.map((t) => wOf(kit.formatTick(t, M.unit))))) + 10, PAD.left, LEFT_MAX);
    const items = nameItems();
    if (!items.length || !width) { right = items.length ? PAD.right : RIGHT_MIN; return; }
    const one = Math.max(...items.map((it) => wOf(it.one)));
    twoLine = one + NAME_GAP + 4 > width * ONE_LINE_SHARE;
    const w = twoLine ? Math.max(...items.flatMap((it) => it.two.map(wOf))) : one;
    right = kit.clamp(Math.ceil(w) + NAME_GAP + 4, RIGHT_MIN, Math.max(48, Math.round(width * RIGHT_SHARE)));
  }

  const tint = (T, share) => kit.rgba(kit.mix(T.rgb.page, T.rgb.s0, share), 1);

  /* ---------- drawing ---------- */
  /* Each series' points in drawing order as [row, x, y], with null where a row has no value. */
  function points(j) {
    const b = B(), key = M.series[j];
    return M.order.map((i) => {
      const v = M.rows[i][key], g = growth(i);
      if (!isNum(v) || g <= 0) return null;
      return [i, xAt(i), b.bottom + (Y(v) - b.bottom) * g];
    });
  }
  const trace = (ctx, pts) => {
    let pen = false;
    for (const p of pts) {
      if (!p) { pen = false; continue; }
      if (pen) ctx.lineTo(p[1], p[2]); else ctx.moveTo(p[1], p[2]);
      pen = true;
    }
  };

  /* The x axis's labels as [{ x, text }]. A time axis is labelled at an even step from the first row: days, or
     weeks when the rows are a week apart, or months, the shortest step that leaves LABEL_SPACE between labels.
     Anything else is labelled at every k-th row, k as small as leaves LABEL_W for each label. */
  function xLabels(L, R) {
    const plotW = R - L, list = [];
    if (M.times && M.tHi > M.tLo && (M.dates || M.tHi - M.tLo >= 3 * DAY)) {
      const span = (M.tHi - M.tLo) / DAY;
      const roomy = (days) => (plotW * days) / span >= LABEL_SPACE;
      const days = (M.weekly ? WEEK_STEPS : DAY_STEPS).find(roomy) || 0;
      const months = days ? 0 : MONTH_STEPS.find((m) => roomy(m * 30.44)) || 12;
      const f = new Date(M.tLo);
      for (let k = 0; k < 400; k++) {
        const d = new Date(f.getFullYear(), f.getMonth() + k * months, f.getDate() + k * days, f.getHours(), f.getMinutes());
        const t = d.getTime();
        if (t > M.tHi + 3600e3) break;
        list.push({ x: L + ((t - M.tLo) / (M.tHi - M.tLo)) * plotW, text: kit.formatTime(d, { withDate: true, withTime: false }) });
      }
      return list;
    }
    const n = M.rows.length;
    const per = n > 1 ? plotW / (n - 1) : plotW;
    const k = Math.max(1, Math.ceil(LABEL_W / per));
    const room = Math.max(4, Math.floor((k * per) / 6) - 1);
    const fit = (text) => (text.length > room ? `${text.slice(0, room - 1)}…` : text);
    for (let j = 0; j < n; j += k) {
      const i = M.order[j];
      list.push({ x: xAt(i), text: M.dates ? kit.formatX(M.xs[i], true) : fit(kit.formatX(M.xs[i], false)) });
    }
    return list;
  }

  function draw() {
    if (!width || !M.rows.length) return;
    const ctx = kit.fitCanvas(canvas, width, HEIGHT);
    const T = tokens, b = B();
    const L = b.left, R = b.right, top = b.top, floor = b.bottom;
    const n = M.rows.length, S = M.series.length;
    const live = mode === 'live';
    const clipX = live && reveal < Infinity ? reveal + 3 : Infinity;
    const labelA = live && !reduced() ? kit.seg(clock - revealAt, 0, 0.3) : 1;

    /* the grid and the floor arrive behind the sweep; zero, when the range crosses it, is a solid rule */
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, HEIGHT); ctx.clip(); }
    const grid = M.ticks.filter((t) => t !== 0 && Math.abs(Math.round(Y(t)) - floor) >= 1);
    kit.dotGrid(ctx, T, L, R, grid.map(Y));
    ctx.fillStyle = T.borderStrong;
    if (M.ticks.includes(0) && Math.abs(Math.round(Y(0)) - floor) >= 1) ctx.fillRect(L, Math.round(Y(0)), R - L, 1);
    ctx.fillRect(L, floor, R - L, 1);
    ctx.restore();

    /* x labels, centered on their place, any that would touch the one before left out */
    ctx.save();
    ctx.font = kit.labelFont(T);
    ctx.fillStyle = T.muted;
    ctx.textAlign = 'left';
    ctx.textBaseline = 'alphabetic';
    let edge = -Infinity;
    for (const p of xLabels(L, R)) {
      const w = ctx.measureText(p.text).width;
      const x0 = kit.clamp(p.x - w / 2, 1, width - w - 1);
      if (x0 < edge + 8) continue;
      edge = x0 + w;
      const a = labelA * (clipX < Infinity ? kit.seg(clipX - p.x, 0, 24) : 1);
      if (a <= 0) continue;
      ctx.globalAlpha = a;
      ctx.fillText(p.text, x0, HEIGHT - 6);
    }
    ctx.restore();

    /* the y axis: fine dots from the foot to the top with an ink dot at each end */
    kit.dotAxis(ctx, T, L, top, floor);
    ctx.save();
    ctx.globalAlpha = labelA;
    ctx.font = kit.labelFont(T); ctx.fillStyle = T.muted; ctx.textAlign = 'right'; ctx.textBaseline = 'middle';
    for (const t of M.ticks) ctx.fillText(kit.formatTick(t, M.unit), L - 6, Y(t));
    ctx.restore();

    const hv = hover;
    if (hv !== null) kit.dotted(ctx, xAt(hv), top, xAt(hv), floor, { gap: 4, width: 1, color: T.borderStrong });

    const pts = M.series.map((_, j) => points(j));
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, HEIGHT); ctx.clip(); }
    ctx.lineCap = 'round'; ctx.lineJoin = 'round';

    /* the band: the gap between the two series, its upper edge a line of dots */
    if (M.band) {
      ctx.fillStyle = tint(T, BAND.fill);
      let run = [];
      const fillRun = () => {
        if (run.length > 1) {
          ctx.beginPath();
          run.forEach(([x, , hi], k) => (k ? ctx.lineTo(x, hi) : ctx.moveTo(x, hi)));
          for (let k = run.length - 1; k >= 0; k--) ctx.lineTo(run[k][0], run[k][1]);
          ctx.closePath();
          ctx.fill();
        }
        run = [];
      };
      pts[0].forEach((p, k) => {
        const q = pts[1][k];
        if (p && q) run.push([p[1], p[2], q[2]]); else fillRun();
      });
      fillRun();
      ctx.strokeStyle = tint(T, BAND.edge); ctx.lineWidth = BAND.lw; ctx.setLineDash([0, BAND.gap]);
      ctx.beginPath(); trace(ctx, pts[1]); ctx.stroke();
      ctx.setLineDash([]);
    }

    /* the lines, last series first so the primary lies on top */
    for (let j = S - 1; j >= 0; j--) {
      if (M.band && j === 1) continue;
      const st = STYLE[j];
      ctx.strokeStyle = T[st.color]; ctx.lineWidth = st.lw;
      ctx.beginPath(); trace(ctx, pts[j]); ctx.stroke();
    }

    /* a dot on each row, each ringed in the page color so it stands off the line; the last row's dot is larger */
    const dense = n > 1 && (R - L) / (n - 1) < DOTS_FROM;
    const rings = [];
    for (let j = S - 1; j >= 0; j--) {
      const st = STYLE[j], edgeOnly = M.band && j === 1;
      const dots = new Path2D();
      for (const p of pts[j]) {
        if (!p) continue;
        const [i, x, y] = p;
        const head = i === M.last[j];
        if (edgeOnly ? i !== hv : dense && i !== hv && !head) continue;
        const base = head && !edgeOnly ? st.head : st.r;
        const r = base * kit.clamp(growth(i) * 3, 0, 1) + (i === hv ? 0.5 : 0);
        if (r <= 0) continue;
        dots.moveTo(x + r, y); dots.arc(x, y, r, 0, TAU);
        if (i === hv) rings.push({ x, y, r: base, color: edgeOnly ? tint(T, BAND.edge) : T[st.color] });
      }
      ctx.lineWidth = st.ring * 2; ctx.strokeStyle = T.page; ctx.stroke(dots);
      ctx.fillStyle = st.hollow ? T.page : edgeOnly ? tint(T, BAND.edge) : T[st.color];
      ctx.fill(dots);
      if (st.hollow) { ctx.lineWidth = 1; ctx.strokeStyle = T[st.color]; ctx.stroke(dots); }
    }
    ctx.restore();

    if (clipX === Infinity) names(ctx, T, labelA);

    /* the row you rest on: a ring grows on each point, in its series' own ink */
    if (rings.length) {
      ctx.save();
      ctx.lineWidth = 1;
      for (const g of rings) {
        ctx.strokeStyle = g.color;
        const rr = g.r + 1.5 + 3.5 * ring.x;
        ctx.beginPath(); ctx.arc(g.x, g.y, rr, 0, TAU); ctx.stroke();
      }
      ctx.restore();
    }
  }

  /* The names at the line ends: the first series in ink, the others muted, each beside its last point, moved apart
     so none overlaps another. */
  function names(ctx, T, alpha) {
    const items = nameItems();
    if (!items.length || alpha <= 0) return;
    const b = B();
    const x = b.right + NAME_GAP, room = width - x - 1;
    for (const it of items) {
      it.lines = twoLine ? it.two : [it.one];
      it.h = it.lines.length * LINE_H;
      it.want = Y(M.rows[it.i][M.series[it.j]]);
    }
    kit.spreadLabels(items, 1, b.bottom + 4, NAME_SEP);
    ctx.save();
    ctx.globalAlpha = alpha;
    ctx.font = kit.labelFont(T);
    ctx.textAlign = 'left'; ctx.textBaseline = 'middle';
    for (const it of items) {
      ctx.fillStyle = it.j === 0 ? T.ink : T.muted;
      it.lines.forEach((line, k) => ctx.fillText(kit.clipText(ctx, line, room), x, it.top + LINE_H / 2 + k * LINE_H));
    }
    ctx.restore();
  }

  /* ---------- the readout ---------- */
  function readout() {
    const node = blk.readout;
    if (!node || !M.series.length) return;
    if (hover === null) {
      kit.fitReadout(node, sayLevels(M, M.usual, M.gap, OPEN, null).levels);
      return;
    }
    const row = M.rows[hover];
    const vals = M.series.map((s) => row[s]);
    const gap = M.awake && isNum(vals[0]) && isNum(vals[1]) ? vals[1] - vals[0] : null;
    kit.fitReadout(node, sayLevels(M, vals, gap, null, kit.formatX(M.xs[hover], M.dates)).levels);
  }

  function setHover(i, from) {
    if (i === hover) { hoverFrom = from; return; }
    hover = i; hoverFrom = from;
    if (i !== null) { ring.x = reduced() ? 1 : 0; ring.v = 0; }
    readout();
    loop.wake();
  }

  /* ---------- the loop: runs only while a ring grows or points grow ---------- */
  function step(dt) {
    clock += dt;
    let moving = false;
    if (reduced()) { ring.x = 1; ring.v = 0; }
    else {
      kit.springTo(ring, 1, dt, 0.28, 0.15);
      moving = ring.x !== 1;
    }
    if (mode === 'live' && !reduced()) {
      if (clock - revealAt < 0.35) moving = true;
      for (let i = 0; i < born.length; i++) if (born[i] !== undefined && clock - born[i] < 1.2) { moving = true; break; }
      if (reveal < Infinity) moving = true;
    }
    draw();
    return moving;
  }

  /* ---------- the reveal the frame drives ---------- */
  function markBorn() {
    for (let i = 0; i < M.rows.length; i++) {
      if (born[i] === undefined && (reveal === Infinity || xAt(i) <= reveal)) born[i] = clock;
    }
  }
  function rowsWait(on) {
    for (const node of [blk.readout, blk.foot]) {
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
    let best = 0, dist = Infinity;
    for (let i = 0; i < M.rows.length; i++) { const d = Math.abs(xAt(i) - px); if (d < dist) { best = i; dist = d; } }
    return best;
  }
  /* A mouse reads the point under it and lets go when it leaves. A finger lifts as soon as it taps, so a tap keeps
     its point until the same point is tapped again or the chart loses focus. A drag across the chart scrubs. */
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
  blk.plot.addEventListener('pointermove', onMove);
  blk.plot.addEventListener('pointerdown', onDown);
  blk.plot.addEventListener('pointerleave', onLeave);
  const stopKeys = kit.keyNav(blk.plot, {
    count: () => M.rows.length,
    get: () => (hover === null ? null : M.order.indexOf(hover)),
    set: (k, why) => {
      if (why === 'blur') { if (hoverFrom === 'key' || hoverFrom === 'touch') setHover(null, null); return; }
      setHover(k === null ? null : M.order[k], 'key');
    },
  });

  /* ---------- setup and the handle ---------- */
  function apply() {
    M = model(out);
    fitPads();
    born = [];
    hover = null; hoverFrom = null;
    kit.setLabel(blk.plot, ariaLabel(M));
    readout();
    kit.foot(blk.foot, out, opts);
    if (mode === 'live') { if (width) markBorn(); rowsWait(reveal < Infinity); }
    draw();
  }
  const stopWidth = kit.observeWidth(blk.plot, (w) => {
    width = w;
    fitPads();
    if (mode === 'live') markBorn();
    readout();
    draw();
  });
  const stopTheme = kit.watchTheme(root, () => {
    const t = kit.readTokens(root);
    if (t.signature !== tokens.signature) { tokens = t; fitPads(); draw(); }
  });
  const stopDpr = kit.watchDpr(() => draw());
  const stopMotion = kit.watchReducedMotion(() => { rowsWait(mode === 'live' && reveal < Infinity); loop.wake(); });
  apply();
  if (mode === 'live') { revealAt = clock; loop.wake(); }

  return {
    plot: blk.plot,
    update(next, patch) {
      if (patch) opts = { ...opts, ...patch };
      out = next || {};
      apply();
    },
    setReveal,
    destroy() {
      loop.stop(); stopKeys(); stopWidth(); stopTheme(); stopDpr(); stopMotion();
      blk.plot.removeEventListener('pointermove', onMove);
      blk.plot.removeEventListener('pointerdown', onDown);
      blk.plot.removeEventListener('pointerleave', onLeave);
      root.remove();
    },
  };
}
