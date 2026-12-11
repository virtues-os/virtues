// @ts-nocheck
// Ported from the dot labs chart kit (charts/stack.js in the design folder), then redrawn as the owner's v4 pick.
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* stack.js: the stacked bar chart. One bar per period split into its parts, each part named at the right edge in
   its own row, and the readout saying what a usual bar is made of.

   mark "stack". It keeps ShowChart's bar rules (apps/web/src/lib/components/chat/show/) and adds the parts:
   - The first column is the x axis and the next two to five columns are the parts, stacked in column order from the
     bottom. Rows arrive as show.rs shapes them: numbers, or null where the record has no value. 2 to 199 rows.
   - Bars start at zero and keep the order the query returned, one band each, as ShowChart lays out its bars.
   - A part is drawn where it and every part under it have a value, because its place in the bar depends on them.
     A part below zero is drawn as zero; show.rs refuses one before it gets here.
   - The unit comes from kit.unitOf: the call's unit, then the part columns' names, then the title. Minutes become
     hours on the axis once the tallest bar passes 120 minutes, so a night reads 9 h and not 540; the ticks fall on
     whole hours (3 h, 6 h, 9 h). Hours are read the same way. Dollars write money. Every length is written by
     kit.formatDuration, as 1 h 16 min.
   - The parts are solid strengths of the primary, mixed toward the page, from the bottom: the primary, then light
     and darker strengths in turn, so two neighbors are never close. The top part, when its name says it is a
     leftover (Awake, Other, Unknown, the rest), is a dot screen of subtle ink (kit.dotScreen) instead.
   - Each part is named at the right edge, level with its middle in the last full bar, in ink for the first part,
     muted for the others and subtle for a leftover. The names are spread to stay apart and replace a legend.
   - At rest the readout says the usual bar: the median of each part, and their sum, as "Usually 7 h 20 min
     asleep: 1 h 16 min deep, 4 h 26 min core, 1 h 38 min REM". The sum of the medians is written, so the sentence
     adds up. "Asleep" is written, and the top part left out, only when the top part's name says awake; otherwise
     the total reads "in all" and every part is listed. With fewer than three full bars it reads the latest bar.
   - Rest on a bar, or tab to the chart and use the arrow keys: the other bars dim, a hairline ring grows around
     the bar, and the readout says its period, its total and each part, as "Oct 17  7 h 37 min asleep: 1 h 20 min
     deep, 4 h 42 min core, 1 h 35 min REM, 23 min awake". A total of zero is a dot on the floor, so a quiet period
     still has its place.
   - Daily dates are labelled once a week (Oct 17, Oct 24), or every day or every other day when the bars are
     wide; other x values are thinned to one label per 52px.
   The y axis is a rule of fine dots with an ink dot at its top and its foot, and the grid is dotted (kit.dotAxis,
   kit.dotGrid). In the frame each bar grows from the floor as the frame's sweep passes.

   Contract: see the top of kit.js. Block: readout 26 + plot 200 + foot 26 = 252px. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'stack', kinds: ['chart'], marks: ['stack'] });

const HEIGHT = kit.PLOT.height;
/* The left pad holds the tick labels and the right pad the part names. Before the rows arrive they are a guess;
   once they have, each fits its longest label, between its least and its most. */
const PAD = Object.freeze({ top: 8, right: 56, bottom: 22, left: 40 });
const LEFT_MIN = 28, LEFT_MAX = 72, RIGHT_MIN = 10, RIGHT_MAX = 96;
const NAME_GAP = 8;          /* between the last bar and the names */
const NAME_SPACE = 13;       /* the least distance between two names' middles */
const LABEL_W = 52;          /* each x label gets at least this much room */
const DAY_STEPS = Object.freeze([1, 2, 7, 14, 28]);
const HOUR_STEPS = Object.freeze([0.5, 1, 2, 3, 4, 6, 8, 12, 24]);
const MAX_PARTS = 5;
const BAR = 0.7;             /* a bar's share of its band */
/* each part's strength toward the page, from the bottom: dark and light in turn */
const TINTS = Object.freeze([0, 0.75, 0.45, 0.88, 0.2]);
/* the leftover's screen: subtle ink at 70% on a ground three quarters of the way from the page to the subtle border */
const DOT_INK = 0.7, GROUND = 0.75;
const GROW = 0.45, GROW_BOUNCE = 0.1;
const TAU = Math.PI * 2;
const DAY_MS = 86400000;
/* the names a leftover top part goes by */
const LEFTOVER = /^(awake|time awake|awake time|other|others|everything else|the rest|rest|unknown|uncategori[sz]ed|unassigned|unaccounted( for)?|elsewhere|misc|miscellaneous)$/;
const AWAKE = /\bawake\b/;

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + HEIGHT + (options.foot === false ? 0 : kit.ROWS.foot);
}

export function box(width) {
  return kit.plotBox(width, HEIGHT, PAD);
}

const isNum = (v) => typeof v === 'number' && Number.isFinite(v);
const median = (xs) => {
  const s = xs.slice().sort((a, b) => a - b), n = s.length;
  return n ? (n % 2 ? s[(n - 1) / 2] : (s[n / 2 - 1] + s[n / 2]) / 2) : null;
};

/* Whether the x values are dates one day apart, so the axis can label them by the week. */
function daily(xs) {
  if (xs.length < 2) return false;
  const ts = xs.map((v) => kit.parseTime(v));
  if (ts.some((t) => !t)) return false;
  for (let i = 1; i < ts.length; i++) if (Math.round((ts[i] - ts[i - 1]) / DAY_MS) !== 1) return false;
  return true;
}

function model(out) {
  const columns = Array.isArray(out && out.columns) ? out.columns : [];
  const rows = Array.isArray(out && out.rows) ? out.rows : [];
  const xKey = columns[0];
  const parts = columns.slice(1, 1 + MAX_PARTS);
  const names = parts.map(kit.columnLabel);
  const xs = rows.map((r) => r[xKey]);
  const dates = kit.isDateColumn(xs) || kit.isTimeColumn(xs);
  const unit = kit.unitOf(out, columns);
  /* a length is held in minutes, whichever unit the rows are in */
  const time = unit === 'minutes' || unit === 'hours';
  const k = unit === 'hours' ? 60 : 1;
  const topName = names.length > 1 ? names[names.length - 1].trim().toLowerCase() : '';
  const leftover = LEFTOVER.test(topName) ? parts.length - 1 : -1;
  const awake = leftover >= 0 && AWAKE.test(topName);
  /* each bar's running tops, part by part, up to the first part with no value */
  const values = rows.map((r) => parts.map((p) => (isNum(r[p]) ? Math.max(0, r[p]) * k : null)));
  const stacks = values.map((vs) => {
    const tops = [];
    let acc = 0;
    for (const v of vs) {
      if (v === null) break;
      acc += v;
      tops.push(acc);
    }
    return tops;
  });
  let hi = 0;
  for (const t of stacks) if (t.length) hi = Math.max(hi, t[t.length - 1]);
  const hours = time && hi > 120;
  let ticks;
  if (hours) {
    const step = HOUR_STEPS.find((s) => Math.ceil(hi / 60 / s) <= 4) || 24;
    const n = Math.max(1, Math.ceil(hi / 60 / step));
    ticks = Array.from({ length: n + 1 }, (_, i) => i * step * 60);
  } else {
    ticks = kit.niceTicks(0, hi);
    if (ticks.length < 2) ticks = [0, hi || 1];
  }
  const fills = parts.map((p, i) => (i === leftover ? null : TINTS[Math.min(i, TINTS.length - 1)]));
  return {
    columns, rows, xKey, parts, names, xs, dates, daily: daily(xs), unit, time, values, stacks, ticks,
    yMin: ticks[0], yMax: ticks[ticks.length - 1], hours, leftover, awake, fills,
  };
}

/* A value as the readout and the axis write it. */
function valueText(M, v) {
  if (v === null || v === undefined) return '-';
  if (M.time) return kit.formatDuration(v);
  return kit.formatValue(v, M.unit);
}
/* An axis in hours reads 3 h, 6 h; an axis under two hours reads in minutes, 20 min, 40 min, 60 min. */
function tickText(M, t) {
  if (t === 0) return M.unit === 'dollars' ? '$0' : '0';
  if (M.time) return M.hours ? kit.formatDuration(t) : `${kit.formatNumber(t)} min`;
  if (M.unit === 'dollars') return kit.formatMoney(t);
  return kit.formatNumber(t);
}

/* A part's name mid-sentence: "Deep" becomes "deep"; a name with capitals inside, such as REM, stays. */
const lower = (s) => (/^[A-Z][a-z' ]*$/.test(s) ? s.charAt(0).toLowerCase() + s.slice(1) : s);
const listText = (names) => (names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}` : names[0] || '');

/* The parts a total adds up: all of them, or all but the top part when it is time awake. */
const counted = (M) => M.parts.map((p, i) => i).filter((i) => !(M.awake && i === M.leftover));
const totalWord = (M) => (M.awake ? 'asleep' : 'in all');

/* A value rounded the way it is written, so a sum of written values matches the written sum. */
function shown(M, v) {
  if (M.time) return Math.round(v);
  if (M.unit === 'dollars') return Math.abs(v) >= 100 ? Math.round(v) : Math.round(v * 100) / 100;
  return v;
}

/* The usual bar: each counted part's median over the full bars, and their sum. Null with fewer than three. */
function usual(M) {
  const idx = counted(M);
  const full = M.values.filter((vs) => idx.every((i) => vs[i] !== null));
  if (full.length < 3 || !idx.length) return null;
  const parts = idx.map((i) => ({ i, v: shown(M, median(full.map((vs) => vs[i]))) }));
  return { total: parts.reduce((a, p) => a + p.v, 0), parts };
}

/* A bar's sentence: its total, if every counted part has a value, then each part that has one. */
function barBits(M, r, withParts) {
  const vs = M.values[r], idx = counted(M);
  const total = idx.every((i) => vs[i] !== null) ? idx.reduce((a, i) => a + shown(M, vs[i]), 0) : null;
  const list = M.parts.map((p, i) => i).filter((i) => vs[i] !== null).map((i) => `${valueText(M, vs[i])} ${lower(M.names[i])}`);
  if (total === null) return [list.join(', ')];
  return withParts && list.length ? [{ b: valueText(M, total) }, ` ${totalWord(M)}: ${list.join(', ')}`] : [{ b: valueText(M, total) }, ` ${totalWord(M)}`];
}

function ariaLabel(M) {
  let label = `Stacked bar chart of ${listText(M.names)} by ${kit.columnLabel(M.xKey || 'row').toLowerCase()}`;
  if (M.rows.length > 1) {
    const first = kit.formatX(M.xs[0], M.dates), last = kit.formatX(M.xs[M.xs.length - 1], M.dates);
    if (first && last) label += `, from ${first} to ${last}`;
  }
  label += '. Each bar stacks its parts from the bottom in that order';
  if (M.leftover >= 0) label += `, with ${M.names[M.leftover]} on top as a screen of dots`;
  const u = usual(M);
  if (u) label += `. Usually ${valueText(M, u.total)} ${totalWord(M)}: ${u.parts.map((p) => `${valueText(M, p.v)} ${lower(M.names[p.i])}`).join(', ')}`;
  return `${label}.`;
}

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-stack');
  el.appendChild(root);
  const blk = kit.block(root, {
    plotHeight: HEIGHT, readout: true, foot: opts.foot !== false,
    hint: 'Use the left and right arrow keys to read each bar.',
  });
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  blk.plot.appendChild(canvas);

  let out = output || {};
  let M = model(out);
  let width = 0;
  let tokens = kit.readTokens(root);
  let hover = null, hoverFrom = null;
  const ring = { x: 1, v: 0 }, dim = { x: 0, v: 0 };
  /* The reveal: 'none' draws everything at once; 'live' grows each bar as the frame's sweep passes it. */
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let born = [];
  let clock = 0, revealAt = 0;
  let screen = null, screenKey = '';
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);

  /* ---------- geometry, as ShowChart lays out bars ---------- */
  let left = PAD.left, right = PAD.right;
  const measure = kit.h('canvas').getContext('2d');
  /* The room the tick labels take left of the plot and the part names right of it. */
  function fitPads() {
    if (!measure) return;
    measure.font = kit.labelFont(tokens);
    const widest = (texts) => Math.max(0, ...texts.map((t) => measure.measureText(t).width));
    left = kit.clamp(Math.ceil(widest(M.ticks.map((t) => tickText(M, t)))) + 10, LEFT_MIN, LEFT_MAX);
    right = M.names.length ? kit.clamp(Math.ceil(widest(M.names)) + NAME_GAP + 2, RIGHT_MIN, RIGHT_MAX) : RIGHT_MIN;
  }
  const B = () => kit.plotBox(width, HEIGHT, { ...PAD, left, right });
  const Y = (v) => {
    const b = B(), plotH = b.bottom - b.top;
    return b.top + plotH - ((v - M.yMin) / (M.yMax - M.yMin || 1)) * plotH;
  };
  const band = () => (B().right - B().left) / Math.max(1, M.rows.length);
  const xAt = (i) => B().left + band() * (i + 0.5);
  const barWidth = () => kit.clamp(band() * BAR, 2, 28);

  function growth(i) {
    if (mode === 'none') return 1;
    if (born[i] === undefined) return 0;
    if (reduced()) return 1;
    return Math.max(0, kit.stepSpring(clock - born[i], GROW, GROW_BOUNCE));
  }

  const fillOf = (p) => kit.rgba(kit.mix(tokens.rgb.s0, tokens.rgb.page, M.fills[p]));
  function dots(ctx) {
    const key = `${tokens.signature}|${kit.dpr()}`;
    if (!screen || screenKey !== key) {
      screen = kit.dotScreen(ctx, kit.rgba(tokens.rgb.subtle, tokens.rgb.subtle[3] * DOT_INK), { pitch: 3, r: 0.95, ground: kit.rgba(kit.mix(tokens.rgb.page, tokens.rgb.borderSubtle, GROUND)) });
      screenKey = key;
    }
    return screen;
  }

  /* The x labels: daily dates once a week, or more often when the bars are wide; anything else thinned evenly. */
  function labelled(n, L, R) {
    if (M.daily) {
      const every = DAY_STEPS.find((s) => s * band() >= LABEL_W) || DAY_STEPS[DAY_STEPS.length - 1];
      const list = [];
      for (let i = 0; i < n; i += every) list.push(i);
      return list;
    }
    return kit.labelIndices(n, Math.max(2, Math.floor((R - L) / LABEL_W)));
  }

  /* ---------- drawing ---------- */
  const disc = (ctx, x, y, r) => { ctx.moveTo(x + r, y); ctx.arc(x, y, r, 0, TAU); };

  function draw() {
    if (!width || !M.rows.length) return;
    const ctx = kit.fitCanvas(canvas, width, HEIGHT);
    const k = canvas.width / width;
    const snap = (v) => Math.round(v * k) / k;
    const T = tokens, b = B();
    const L = b.left, R = b.right, top = b.top, floor = b.bottom;
    const n = M.rows.length;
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

    /* x labels, centered under their bars, each fading in once the dot has passed */
    ctx.save();
    ctx.font = kit.labelFont(T);
    ctx.fillStyle = T.muted;
    ctx.textBaseline = 'alphabetic';
    ctx.textAlign = 'center';
    const room = Math.max(4, Math.floor(Math.max(LABEL_W, band()) / 6) - 1);
    const fit = (text) => (text.length > room ? `${text.slice(0, room - 1)}…` : text);
    for (const i of labelled(n, L, R)) {
      const x = xAt(i);
      const a = labelA * (clipX < Infinity ? kit.seg(clipX - x, 0, 24) : 1);
      if (a <= 0) continue;
      ctx.globalAlpha = a;
      const text = M.dates ? kit.formatX(M.xs[i], true) : fit(kit.formatX(M.xs[i], false));
      /* a label is held inside the canvas when its bar sits close to an edge */
      const half = ctx.measureText(text).width / 2;
      ctx.fillText(text, kit.clamp(x, half + 1, width - half - 1), HEIGHT - 6);
    }
    ctx.restore();

    /* the y axis: fine dots from the foot to the top with an ink dot at each end */
    kit.dotAxis(ctx, T, L, top, floor);
    ctx.save();
    ctx.globalAlpha = labelA;
    ctx.font = kit.labelFont(T); ctx.fillStyle = T.muted; ctx.textAlign = 'right'; ctx.textBaseline = 'middle';
    for (const t of M.ticks) ctx.fillText(tickText(M, t), L - 6, Y(t));
    ctx.restore();

    /* the bars */
    const hv = hover;
    const dimA = hv !== null ? kit.lerp(1, 0.45, dim.x) : 1;
    const bw = barWidth();
    let ringAt = null;
    for (let i = 0; i < n; i++) {
      const tops = M.stacks[i];
      const g = growth(i);
      if (g <= 0 || !tops.length) continue;
      const cx = xAt(i);
      const x0 = snap(cx - bw / 2), x1 = Math.max(x0 + 1 / k, snap(cx + bw / 2));
      ctx.globalAlpha = hv !== null && hv !== i ? dimA : 1;
      const total = tops[tops.length - 1];
      if (total <= 0) {
        ctx.fillStyle = T.muted;
        ctx.beginPath(); disc(ctx, cx, floor, 1.2); ctx.fill();
        if (hv === i) ringAt = { x0: cx - 1.2, x1: cx + 1.2, y: floor - 1.2 };
        continue;
      }
      let below = 0, barTop = floor;
      for (let p = 0; p < tops.length; p++) {
        const v0 = below, v1 = tops[p];
        below = v1;
        if (v1 <= v0) continue;
        const yt = snap(Y(v1 * g)), yb = snap(Y(v0 * g));
        if (yb - yt < 0.5) continue;
        barTop = yt;
        ctx.fillStyle = M.fills[p] === null ? dots(ctx) || T.borderSubtle : fillOf(p);
        ctx.fillRect(x0, yt, x1 - x0, yb - yt);
      }
      if (hv === i) ringAt = { x0, x1, y: barTop };
    }
    ctx.globalAlpha = 1;

    names(ctx, T, labelA * (clipX < Infinity ? 0 : 1));

    /* the ring: the bar's outline lifted off it, open at the floor, growing as you rest */
    if (ringAt) {
      const o = 1 + 2.5 * ring.x;
      const xa = ringAt.x0 - o, xb = ringAt.x1 + o, ya = ringAt.y - o, rr = Math.min(3, (xb - xa) / 2);
      ctx.save();
      ctx.strokeStyle = kit.rgba(T.rgb.ink, T.rgb.ink[3] * 0.6);
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(xa, floor - 0.5);
      ctx.lineTo(xa, ya + rr);
      ctx.arcTo(xa, ya, xa + rr, ya, rr);
      ctx.lineTo(xb - rr, ya);
      ctx.arcTo(xb, ya, xb, ya + rr, rr);
      ctx.lineTo(xb, floor - 0.5);
      ctx.stroke();
      ctx.restore();
    }
  }

  /* Each part's name at the right edge, level with its middle in the last full bar, spread so no two touch. */
  function names(ctx, T, alpha) {
    if (alpha <= 0 || !M.parts.length) return;
    let r = -1;
    for (let i = M.stacks.length - 1; i >= 0; i--) if (M.stacks[i].length === M.parts.length) { r = i; break; }
    if (r < 0) return;
    const b = B(), tops = M.stacks[r];
    const items = tops.map((t, p) => ({ p, y: Y(((p ? tops[p - 1] : 0) + t) / 2) }));
    /* from the bottom up each name keeps its distance from the one below, then from the top down inside the plot */
    for (let j = 1; j < items.length; j++) items[j].y = Math.min(items[j].y, items[j - 1].y - NAME_SPACE);
    items[items.length - 1].y = Math.max(items[items.length - 1].y, b.top + 4);
    for (let j = items.length - 2; j >= 0; j--) items[j].y = Math.max(items[j].y, items[j + 1].y + NAME_SPACE);
    ctx.save();
    ctx.globalAlpha = alpha;
    ctx.font = kit.labelFont(T); ctx.textAlign = 'left'; ctx.textBaseline = 'middle';
    const x = Math.min(b.right + NAME_GAP, width - 2);
    for (const it of items) {
      ctx.fillStyle = it.p === 0 ? T.ink : it.p === M.leftover ? T.subtle : T.muted;
      ctx.fillText(M.names[it.p], x, it.y);
    }
    ctx.restore();
  }

  /* ---------- the readout ---------- */
  function readout() {
    const node = blk.readout;
    if (!node || !M.parts.length) return;
    if (hover === null) {
      const u = usual(M);
      if (u) {
        const list = u.parts.map((p) => `${valueText(M, p.v)} ${lower(M.names[p.i])}`).join(', ');
        kit.fitReadout(node, [
          [kit.sentence(['Usually ', { b: valueText(M, u.total) }, ` ${totalWord(M)}: ${list}`])],
          [kit.sentence(['Usually ', { b: valueText(M, u.total) }, ` ${totalWord(M)}`])],
        ]);
        return;
      }
      const last = M.rows.length - 1;
      if (last < 0) { kit.setReadout(node, []); return; }
      const when = { when: kit.formatX(M.xs[last], M.dates) };
      kit.fitReadout(node, [[when, kit.sentence(barBits(M, last, true))], [when, kit.sentence(barBits(M, last, false))]]);
      return;
    }
    const when = { when: kit.formatX(M.xs[hover], M.dates) };
    kit.fitReadout(node, [[when, kit.sentence(barBits(M, hover, true))], [when, kit.sentence(barBits(M, hover, false))]]);
  }

  function setHover(i, from) {
    if (i === hover) { hoverFrom = from; return; }
    hover = i; hoverFrom = from;
    if (i !== null) { ring.x = reduced() ? 1 : 0; ring.v = 0; }
    readout();
    loop.wake();
  }

  /* ---------- the loop: runs only while a ring grows, the others dim, or bars grow ---------- */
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
    const i = Math.floor((px - B().left) / band());
    return kit.clamp(i, 0, M.rows.length - 1);
  }
  /* A mouse reads the bar under it and lets go when it leaves. A finger lifts as soon as it taps, so a tap keeps its
     bar until the same bar is tapped again or the chart loses focus. A drag across the chart scrubs. */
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
    get: () => hover,
    set: (k, why) => {
      if (why === 'blur') { if (hoverFrom === 'key' || hoverFrom === 'touch') setHover(null, null); return; }
      setHover(k, 'key');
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
