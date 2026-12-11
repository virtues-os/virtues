// @ts-nocheck
// Ported from the dot labs chart kit (charts/area.js in the design folder), then redrawn as the owner's v4 pick.
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* area.js: the stacked area chart. Amounts that build up or flow over time, with up to three series stacked into
   one shape, so the reader sees each part and the total, and the week a part had nothing.

   mark "area".
   - The first column is the x axis and the next one to three columns are the series. Rows arrive as show.rs shapes
     them: numbers, or null where the record has no value. 2 to 199 rows.
   - The fill starts at zero, because the area under the line is the amount. Two or three series stack into one
     shape, the first at the bottom, so the top edge is the total.
   - An x axis whose values are all times is spaced by time and drawn in time order, so a missing week reads as a
     longer step. It is labelled at an even step from the first row: days, weeks when the rows are a week apart,
     or months. Anything else is spaced evenly, in the order the query returned it.
   - A layer is drawn where it and every layer under it have a value, because its place in the stack depends on
     them. A null breaks that layer and the ones above it. A value below zero is drawn as zero; show.rs refuses one
     before it gets here.
   - Each band is solid, in one of three strengths of the primary: full at the bottom, then about half, then a
     quarter, each mixed with the page so the bands stay opaque over the grid. A dot marks each row on the top edge
     of every band under the top one: page colored on the full band, hollow on the half one. The top edge is the
     total, drawn as a line of ink dots with a larger ink dot on each row and the largest on the latest row. One
     series is a light band under a solid primary line with a dot on each row. The rows' dots show while the rows
     are at least 12px apart.
   - Each band is named at the right edge with its latest value ("Walking 226"), and the total above them ("360 in
     all"). The names replace a legend. They move apart so none overlaps another, and go onto two lines when one
     line would take more than a quarter of the width.
   - Where a band has nothing in a row, a short tick and a remark say so, "No rowing", inside the band under it, or
     above the total when that band has no room. A band that is empty in every row gets no remark.
   - Values are written in the chart's unit (kit.unitOf): minutes as the axis counts them ("360 min"), hours as a
     length ("6 h 55 min"), dollars as money. The axis counts in the same unit.
   - At rest the readout says the latest row and its total, and how it compares with the first row: "Week of Nov 9
     360 min in all  down from 538 the week of Sep 7". It never says better or worse. A narrow column keeps the
     figures and shortens the words.
   - Rest on the chart, or tab to it and use the arrow keys: a dotted rule marks the row, a ring grows on each dot
     there, and the readout says the row's total and each band.
   The y axis is a rule of fine dots with an ink dot at its top and its foot, and the grid is dotted (kit.dotAxis,
   kit.dotGrid). In the frame the shape draws in as the frame's sweep passes.

   Contract: see the top of kit.js. Block: readout 26 + plot 200 + foot 26 = 252px. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'area', kinds: ['chart'], marks: ['area'] });

const HEIGHT = kit.PLOT.height;
/* The right pad holds the names. Before the rows arrive it is a guess; once they have, it fits the longest name, up
   to RIGHT_SHARE of the width. */
const PAD = Object.freeze({ top: 8, right: 92, bottom: 22, left: 40 });
const RIGHT_MIN = 12, RIGHT_SHARE = 0.25;
const LEFT_MAX = 84;         /* the left pad grows to fit the y axis's widest label, up to this */
const NAME_GAP = 6;          /* between the plot's right edge and a name */
const LINE_H = 13;           /* one line of a name */
const NAME_SEP = 2;          /* between two names */
const LABEL_SPACE = 110;     /* the least room between two date labels on the x axis */
const LABEL_W = 52;          /* the least room for any other x label */
const DAY = 864e5;
const DAY_STEPS = Object.freeze([1, 2, 3, 5, 7, 10, 14, 21, 28]);
const WEEK_STEPS = Object.freeze([7, 14, 21, 28, 56, 91, 182, 364]);
const MONTH_STEPS = Object.freeze([1, 2, 3, 6, 12]);
const MAX_SERIES = 3;
const DOTS_FROM = 12;        /* the rows' own dots show while the rows are at least this far apart */
const STRENGTH = Object.freeze([1, 0.55, 0.24]);   /* each band's share of the primary over the page, bottom up */
const SINGLE = 0.24;         /* one series' band */
const EDGE = Object.freeze({ r: 2.4, lw: 1.2 });
const TOTAL = Object.freeze({ lw: 2, gap: 5, r: 3, head: 3.6 });
const LINE = Object.freeze({ lw: 1.8, r: 2.4, head: 3.4 });
/* A remark's tick starts `off` from the point and is the first of `ticks` that lets the words clear the edges. */
const REMARK = Object.freeze({ off: 6, ticks: Object.freeze([12, 28, 48, 72]), text: 11, clear: 3 });
const GROW = 0.45, GROW_BOUNCE = 0.1;
const TAU = Math.PI * 2;
const PREPOSITION = /^(at|in|on|by|near|around|outside|inside|with|from|to|for)\b/i;
/* A unit word at either end of a column's name, which the figure already says: "Hours on the boat", "Sleep (h)". */
const UNIT_WORD = /^(?:hours?|hrs?|minutes?|mins?)(?:\s+(?:of|spent))?\s+|\s+(?:\((?:h|hrs?|hours?|min|mins|minutes)\)|hours?|hrs?|minutes?|mins?)$/i;
const DURATION = (u) => u === 'hours' || u === 'minutes';

/* A figure that leads its words sits a space from them, nearer than the kit's swatch gap. */
const CSS = '.vk-area .vk-readout.vk-tight{gap:0 12px}.vk-area .vk-readout .vk-fig{gap:4px}';

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + HEIGHT + (options.foot === false ? 0 : kit.ROWS.foot);
}

export function box(width) {
  return kit.plotBox(width, HEIGHT, PAD);
}

const isNum = (v) => typeof v === 'number' && Number.isFinite(v);
/* A figure in the chart's unit: minutes as the axis counts them ("360 min"), hours as a length, dollars as money.
   `bare` leaves off a trailing unit word, for a figure beside a name or after the unit has been said. */
function fig(v, unit, bare) {
  if (!isNum(v)) return '-';
  if (unit === 'minutes') return bare ? kit.formatNumber(Math.round(v)) : `${kit.formatNumber(Math.round(v))} min`;
  if (unit === 'hours' || unit === 'dollars') return kit.formatValue(v, unit);
  return bare ? kit.formatNumber(v) : kit.formatValue(v, unit);
}
/* The y axis from zero. Hours step by whole hours from two hours up, and by round minutes under it, so no tick reads
   "2 h 30 min" where "2 h" would do. */
function yTicks(hi, unit) {
  if (unit === 'hours' && hi >= 2) {
    const step = [1, 2, 3, 4, 6, 12, 24].find((h) => Math.ceil(hi / h) <= 5) || 24;
    const ticks = [];
    for (let t = 0; t <= Math.ceil(hi / step) * step + 1e-9; t += step) ticks.push(t);
    return ticks;
  }
  if (unit === 'hours') return kit.niceTicks(0, hi * 60).map((m) => m / 60);
  return kit.niceTicks(0, hi);
}
/* A column's name as the chart writes it, without a unit word the figure already says: "Hours on the boat" -> "On
   the boat". A name that is only a unit word stays. */
function nameOf(column) {
  const label = kit.columnLabel(column);
  const bare = label.replace(UNIT_WORD, '').trim();
  return bare ? bare.charAt(0).toUpperCase() + bare.slice(1) : label;
}
/* What a band says on a row where it has nothing: "No rowing", or "No time at the allotment" for a name that is a
   place. */
function remarkText(name, unit) {
  const n = kit.lowerFirst(name);
  if (PREPOSITION.test(n)) return `${DURATION(unit) ? 'No time' : 'None'} ${n}`;
  return `No ${n}`;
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
  /* rows a whole number of weeks apart are weeks, written "Week of Nov 9" */
  const weekly = !!times && order.length > 1 && order.every((i, j) => {
    if (!j) return true;
    const d = Math.round((times[i] - times[order[j - 1]]) / DAY);
    return d > 0 && d % 7 === 0;
  });
  /* each row's running tops, layer by layer, up to the first series with no value */
  const tops = rows.map((r) => {
    const t = [];
    let acc = 0;
    for (const s of series) {
      const v = r[s];
      if (!isNum(v)) break;
      acc += Math.max(0, v);
      t.push(acc);
    }
    return t;
  });
  let hi = 0;
  for (const t of tops) if (t.length) hi = Math.max(hi, t[t.length - 1]);
  const unit = kit.unitOf(out, columns);
  let ticks = yTicks(hi, unit);
  if (ticks.length < 2) ticks = [0, hi || 1];
  const names = series.map(nameOf);
  /* the rows where every band has a value, in drawing order: the readout compares the last with the first */
  const full = order.filter((i) => S > 0 && tops[i].length === S);
  /* the first row where a band has nothing while every band under it has a value, for a band with a value elsewhere */
  const remarks = [];
  if (S > 1) {
    for (let s = 0; s < S; s++) {
      if (!rows.some((r) => isNum(r[series[s]]) && r[series[s]] > 0)) continue;
      const i = order.find((k) => tops[k].length > s && rows[k][series[s]] <= 0);
      if (i !== undefined) remarks.push({ s, i, text: remarkText(names[s], unit) });
    }
  }
  return {
    columns, rows, xKey, series, names, xs, dates, times, tLo, tHi, order, weekly, tops, full, remarks, unit,
    stacked: S > 1, ticks, yMin: ticks[0], yMax: ticks[ticks.length - 1],
  };
}

const total = (M, i) => M.tops[i][M.tops[i].length - 1];
/* A row as the readout names it: "Week of Nov 9" or "Nov 9" for weeks, "Nov 9" for days, else the x as written. */
function whenOf(M, i) {
  const x = kit.formatX(M.xs[i], M.dates);
  return { long: M.weekly ? `Week of ${x}` : x, short: x };
}
/* The first row, after "down from 538": "the week of Sep 7", "on Sep 7", or "for Q1". */
function sinceOf(M, i) {
  const x = kit.formatX(M.xs[i], M.dates);
  if (M.weekly) return { long: `the week of ${x}`, short: `on ${x}` };
  if (M.dates) return { long: `on ${x}`, short: `on ${x}` };
  return { long: `for ${x}`, short: `for ${x}` };
}
/* How the latest row's total compares with the first row's, in words: up from, down from, the same as. */
function change(M) {
  if (M.full.length < 2) return null;
  const first = M.full[0], last = M.full[M.full.length - 1];
  const then = fig(total(M, first), M.unit, true), now = fig(total(M, last), M.unit, true);
  const since = sinceOf(M, first);
  if (then === now) return { long: `the same as ${since.long}`, mid: `the same as ${since.short}`, short: 'the same as the first' };
  const dir = total(M, last) > total(M, first) ? 'up from' : 'down from';
  return { long: `${dir} ${then} ${since.long}`, mid: `${dir} ${then} ${since.short}`, short: `${dir} ${then}` };
}

function ariaLabel(M) {
  let label = `${M.stacked ? 'Stacked area chart' : 'Area chart'} of ${kit.listWords(M.names)} by ${kit.columnLabel(M.xKey || 'row')}`;
  if (M.stacked) label += ', from the bottom in that order';
  if (M.rows.length > 1) {
    const first = kit.formatX(M.xs[M.order[0]], M.dates), last = kit.formatX(M.xs[M.order[M.order.length - 1]], M.dates);
    if (first && last) label += `, from ${first} to ${last}`;
  }
  const last = M.full[M.full.length - 1];
  if (last !== undefined) {
    label += `. ${M.stacked ? 'The total' : M.names[0]} ${sinceOf(M, last).long} is ${fig(total(M, last), M.unit)}`;
    const c = change(M);
    if (c) label += `, ${c.long}`;
  }
  for (const rm of M.remarks) label += `. ${rm.text} ${sinceOf(M, rm.i).long}`;
  return `${label}.`;
}

/* The readout writes a part as swatch, name, figure. Where the figure leads its words ("360 min in all") it goes in
   the swatch's place, so the kit's readout styles it as a figure. */
/* The readout's mark for band s: a square in the band's strength. `sr` adds the band's name for screen readers when
   the line has no room to show it. */
function bandSwatch(s, M, sr) {
  const pct = Math.round((M.stacked ? STRENGTH[s] : SINGLE) * 100);
  return `<svg class="vk-sw" width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><rect width="10" height="10" rx="2" style="fill:color-mix(in srgb, var(--vk-s0) ${pct}%, var(--vk-page))"/></svg>${sr ? `<span class="vk-sr">${kit.esc(sr)}</span>` : ''}`;
}

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  kit.ensureCss('area', CSS);
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-area');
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
  /* The reveal: 'none' draws everything at once; 'live' raises each row as the frame's sweep passes it. */
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let born = [];
  let clock = 0, revealAt = 0;
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);

  /* ---------- geometry ---------- */
  let left = PAD.left, right = PAD.right, twoLine = false;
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

  /* The names at the right edge, without their places: the total over the bands, top band first. */
  function nameItems() {
    const last = M.full[M.full.length - 1];
    if (last === undefined) return [];
    const row = M.rows[last], items = [];
    if (M.stacked) items.push({ key: 'total', one: `${fig(total(M, last), M.unit, true)} in all`, two: null });
    for (let s = M.series.length - 1; s >= 0; s--) {
      const v = fig(row[M.series[s]], M.unit, true);
      items.push({ key: s, one: `${M.names[s]} ${v}`, two: [M.names[s], v] });
    }
    return items;
  }
  /* The pads: on the left, room for the y axis's widest label; on the right, room for the names, one line each when
     the longest fits in a quarter of the width, else a name over its value. */
  function fitPads() {
    const items = nameItems();
    if (measure) {
      measure.font = kit.labelFont(tokens);
      const w = Math.max(0, ...M.ticks.map((t) => measure.measureText(kit.formatTick(t, M.unit)).width));
      left = kit.clamp(Math.ceil(w) + 10, PAD.left, LEFT_MAX);
    }
    if (!items.length || !measure || !width) { right = items.length ? PAD.right : RIGHT_MIN; twoLine = false; return; }
    const most = Math.max(48, Math.round(width * RIGHT_SHARE));
    const wOf = (t) => measure.measureText(t).width;
    const one = Math.max(...items.map((it) => wOf(it.one)));
    twoLine = one + NAME_GAP + 4 > most;
    const w = twoLine ? Math.max(...items.flatMap((it) => (it.two || [it.one]).map(wOf))) : one;
    right = kit.clamp(Math.ceil(w) + NAME_GAP + 4, RIGHT_MIN, most);
  }

  function bandColor(T, s) {
    return kit.rgba(kit.mix(T.rgb.page, T.rgb.s0, M.stacked ? STRENGTH[s] : SINGLE), 1);
  }

  /* ---------- drawing ---------- */
  const disc = (path, x, y, r) => { path.moveTo(x + r, y); path.arc(x, y, r, 0, TAU); };

  /* The runs of rows, in drawing order, where layer s and every layer under it have a value. Each point is
     [row, x, edge y, base y]. */
  function runs(s) {
    const b = B(), floor = b.bottom;
    const list = [];
    let run = null;
    for (const i of M.order) {
      const t = M.tops[i];
      if (t.length <= s) { run = null; continue; }
      const g = growth(i);
      const x = xAt(i);
      const y = floor + (Y(t[s]) - floor) * g;
      const y0 = s ? floor + (Y(t[s - 1]) - floor) * g : floor;
      if (!run) list.push(run = []);
      run.push([i, x, y, y0]);
    }
    return list;
  }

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

    /* the grid and the floor arrive behind the sweep */
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, HEIGHT); ctx.clip(); }
    kit.dotGrid(ctx, T, L, R, M.ticks.map(Y).filter((y) => Math.abs(Math.round(y) - floor) >= 1));
    ctx.fillStyle = T.borderStrong;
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

    const layerRuns = [];
    for (let s = 0; s < S; s++) layerRuns.push(runs(s));
    const topRuns = layerRuns[S - 1] || [];

    /* the bands, bottom to top, each opaque so the grid stops at the shape's edge */
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, HEIGHT); ctx.clip(); }
    for (let s = 0; s < S; s++) {
      ctx.fillStyle = bandColor(T, s);
      for (const run of layerRuns[s]) {
        if (run.length < 2) continue;
        const path = new Path2D();
        run.forEach(([, x, y], j) => (j ? path.lineTo(x, y) : path.moveTo(x, y)));
        for (let j = run.length - 1; j >= 0; j--) path.lineTo(run[j][1], run[j][3]);
        path.closePath();
        ctx.fill(path);
      }
    }
    /* the top edge: the total as a line of ink dots, or one series' solid line */
    ctx.lineCap = 'round'; ctx.lineJoin = 'round';
    if (M.stacked) { ctx.strokeStyle = T.ink; ctx.lineWidth = TOTAL.lw; ctx.setLineDash([0, TOTAL.gap]); }
    else { ctx.strokeStyle = T.s0; ctx.lineWidth = LINE.lw; }
    ctx.beginPath();
    for (const run of topRuns) run.forEach(([, x, y], j) => (j ? ctx.lineTo(x, y) : ctx.moveTo(x, y)));
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.restore();

    /* a dot on each row: page colored on the full band's edge, hollow on the half band's, ink on the total */
    const dense = n > 1 && (R - L) / (n - 1) < DOTS_FROM;
    const last = M.full[M.full.length - 1];
    const rings = [];
    const dotsOf = (s) => {
      const path = new Path2D();
      for (const run of layerRuns[s]) {
        for (const [i, x, y] of run) {
          if (x > clipX) continue;
          const isTop = s === S - 1, head = isTop && i === last;
          if (dense && i !== hv && !head) continue;
          const base = isTop ? (M.stacked ? (head ? TOTAL.head : TOTAL.r) : (head ? LINE.head : LINE.r)) : EDGE.r;
          const r = base * kit.clamp(growth(i) * 3, 0, 1) + (i === hv ? 0.5 : 0);
          if (r <= 0) continue;
          disc(path, x, y, r);
          if (i === hv) rings.push({ x, y, r: base, s });
        }
      }
      return path;
    };
    for (let s = 0; s < S - 1; s++) {
      const path = dotsOf(s);
      ctx.fillStyle = T.page; ctx.fill(path);
      if (s > 0) { ctx.strokeStyle = T.s0; ctx.lineWidth = EDGE.lw; ctx.stroke(path); }
    }
    if (S) { ctx.fillStyle = M.stacked ? T.ink : T.s0; ctx.fill(dotsOf(S - 1)); }

    if (clipX === Infinity) {
      remarks(ctx, T, labelA);
      names(ctx, T, labelA);
    }

    /* the row you rest on: a ring on each dot, in a color that shows on what lies under it */
    if (rings.length) {
      ctx.save();
      ctx.lineWidth = 1;
      for (const g of rings) {
        const col = g.s === S - 1 ? (M.stacked ? T.ink : T.s0) : g.s === 0 ? T.page : T.s0;
        ctx.strokeStyle = col;
        const rr = g.r + 1.5 + 3.5 * ring.x;
        ctx.beginPath(); ctx.arc(g.x, g.y, rr, 0, TAU); ctx.stroke();
      }
      ctx.restore();
    }
  }

  /* Where layer s's top edge crosses x, as the rows are drawn now, or null where it has no value. The floor for the
     layer under the first. */
  function edgeAt(s, x) {
    const b = B();
    if (s < 0) return b.bottom;
    let prev = null;
    for (const i of M.order) {
      const t = M.tops[i];
      if (t.length <= s) { prev = null; continue; }
      const p = [xAt(i), b.bottom + (Y(t[s]) - b.bottom) * growth(i)];
      if (Math.abs(p[0] - x) < 0.5) return p[1];
      if (prev && prev[0] < x && x < p[0]) return kit.lerp(prev[1], p[1], (x - prev[0]) / (p[0] - prev[0]));
      prev = p;
    }
    return null;
  }

  /* "No rowing": a short tick from the point where the band has nothing, and the remark at its end. It goes inside
     the band under that point, else the band over it, else above the total; beside the tick or centered on it, the
     tick as short as lets the words clear every edge. Where none has room the remark is left out. */
  function remarks(ctx, T, alpha) {
    if (!M.remarks.length || alpha <= 0) return;
    const b = B(), S = M.series.length;
    ctx.save();
    ctx.globalAlpha = alpha;
    ctx.font = kit.labelFont(T);
    ctx.textAlign = 'left';
    ctx.textBaseline = 'alphabetic';
    ctx.lineWidth = 1;
    const placed = [];
    /* the words' box clears the edge under them and the edge over them, all along their width */
    const clears = (x0, w, top, bottom, under, over) => {
      for (let k = 0; k <= 4; k++) {
        const x = x0 + (w * k) / 4;
        const lo = edgeAt(under, x), hi = over === null ? b.top - REMARK.clear : edgeAt(over, x);
        if (lo === null || hi === null || bottom > lo - REMARK.clear || top < hi + REMARK.clear) return false;
      }
      return true;
    };
    for (const rm of M.remarks) {
      const x = xAt(rm.i), point = edgeAt(rm.s, x);
      if (point === null) continue;
      const w = ctx.measureText(rm.text).width;
      const crest = edgeAt(S - 1, x);
      /* [direction, from y, the layer under the words, the layer over them (null: the plot's top), color] */
      const spots = [];
      if (rm.s > 0) spots.push([1, point, rm.s - 2, rm.s - 1, rm.s - 1 === 0 ? T.page : T.ink]);
      if (rm.s + 1 < S) spots.push([-1, point, rm.s, rm.s + 1, T.ink]);
      spots.push([-1, crest, S - 1, null, T.muted]);
      let done = false;
      for (const [dir, from, under, over, color] of spots) for (const tick of REMARK.ticks) {
        if (done) break;
        const y0 = from + dir * REMARK.off, y1 = y0 + dir * tick;
        const ty = dir > 0 ? y1 + REMARK.text : y1 - 4;
        const top = ty - 9, bottom = ty + 3;
        for (const tx of [x + 4, x - 4 - w, x - w / 2]) {
          if (tx < b.left + 2 || tx + w > b.right) continue;
          if (!clears(tx, w, top, bottom, under, over)) continue;
          if (placed.some((p) => tx < p[2] + 6 && p[0] < tx + w + 6 && top < p[3] && p[1] < bottom)) continue;
          placed.push([tx, top, tx + w, bottom]);
          ctx.strokeStyle = color; ctx.fillStyle = color;
          ctx.beginPath(); ctx.moveTo(Math.round(x) + 0.5, y0); ctx.lineTo(Math.round(x) + 0.5, y1); ctx.stroke();
          ctx.fillText(rm.text, tx, ty);
          done = true;
          break;
        }
      }
    }
    ctx.restore();
  }

  /* The names at the right edge: the total in ink beside its last dot, each band in muted ink beside the middle of
     its last row, moved apart so none overlaps another. */
  function names(ctx, T, alpha) {
    const items = nameItems();
    const last = M.full[M.full.length - 1];
    if (!items.length || alpha <= 0 || last === undefined) return;
    const b = B(), t = M.tops[last];
    const x = b.right + NAME_GAP, room = width - x - 1;
    for (const it of items) {
      it.lines = twoLine && it.two ? it.two : [it.one];
      it.h = it.lines.length * LINE_H;
      if (it.key === 'total') it.want = Y(t[t.length - 1]) - 4;
      else it.want = M.stacked ? (Y(t[it.key]) + (it.key ? Y(t[it.key - 1]) : b.bottom)) / 2 : Y(t[0]);
    }
    kit.spreadLabels(items, 1, b.bottom + 4, NAME_SEP);
    ctx.save();
    ctx.globalAlpha = alpha;
    ctx.font = kit.labelFont(T);
    ctx.textAlign = 'left'; ctx.textBaseline = 'middle';
    for (const it of items) {
      ctx.fillStyle = it.key === 'total' || !M.stacked ? T.ink : T.muted;
      it.lines.forEach((line, j) => ctx.fillText(kit.clipText(ctx, line, room), x, it.top + LINE_H / 2 + j * LINE_H));
    }
    ctx.restore();
  }

  /* ---------- the readout ---------- */
  function readout() {
    const node = blk.readout;
    if (!node || !M.series.length) return;
    const U = M.unit;
    if (hover === null) {
      const last = M.full[M.full.length - 1];
      if (last === undefined) {
        kit.fitReadout(node, [M.names.map((nm, s) => ({ swatch: bandSwatch(s, M), label: nm }))]);
        return;
      }
      const when = whenOf(M, last), c = change(M);
      const now = fig(total(M, last), U);
      const say = M.stacked ? 'in all' : kit.lowerFirst(M.names[0]);
      const levels = [
        [{ when: when.long }, { value: now, label: say, lead: true }],
        [{ when: when.short }, { value: now, label: say, lead: true }],
        [{ when: when.short }, { value: now, label: say, lead: true }],
      ];
      if (c) { levels[0].push({ label: c.long }); levels[1].push({ label: c.mid }); levels[2].push({ label: c.short }); }
      kit.fitReadout(node, levels);
      return;
    }
    const row = M.rows[hover], t = M.tops[hover];
    const when = whenOf(M, hover);
    if (!M.stacked) {
      kit.fitReadout(node, [[{ when: when.long }, { value: fig(row[M.series[0]], U), label: kit.lowerFirst(M.names[0]), lead: true }]]);
      return;
    }
    const all = t.length === M.series.length ? fig(t[t.length - 1], U) : '-';
    const vals = M.series.map((s) => fig(row[s], U, true));
    kit.fitReadout(node, [
      [{ when: when.long }, { value: all, label: 'in all', lead: true }, ...vals.map((v, s) => ({ swatch: bandSwatch(s, M), label: M.names[s], value: v }))],
      [{ when: when.short }, { value: all, label: 'in all', lead: true }, ...vals.map((v, s) => ({ swatch: bandSwatch(s, M, M.names[s]), value: v }))],
      [{ when: when.short }, { value: all, label: '', swatch: '<span class="vk-sr">In all</span>', lead: true }, ...vals.map((v, s) => ({ swatch: bandSwatch(s, M, M.names[s]), value: v }))],
    ]);
  }

  function setHover(i, from) {
    if (i === hover) { hoverFrom = from; return; }
    hover = i; hoverFrom = from;
    if (i !== null) { ring.x = reduced() ? 1 : 0; ring.v = 0; }
    readout();
    loop.wake();
  }

  /* ---------- the loop: runs only while a ring grows or rows rise ---------- */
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
  /* A mouse reads the row under it and lets go when it leaves. A finger lifts as soon as it taps, so a tap keeps its
     row until the same row is tapped again or the chart loses focus. A drag across the chart scrubs. */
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
    set: (j, why) => {
      if (why === 'blur') { if (hoverFrom === 'key' || hoverFrom === 'touch') setHover(null, null); return; }
      setHover(j === null ? null : M.order[j], 'key');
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
