// @ts-nocheck
// Ported from the dot labs chart kit (charts/moments.js in the design folder), then redrawn as the owner's v2 pick.
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* moments.js: Swimlane event plot. kind "chart", mark "swimlanes".

   One named lane for each group, with a dot at the real time of each event in it, so the timing of events shows
   across groups. It fits irregular events over weeks or months where the timing matters more than any total: the
   steps in each of your projects, activities by kind, purchases by category. A quiet stretch stays plain track, and
   nothing is counted.

   - Three columns, found by name: lane (the group's name; a column named thread or project works too), at (a time,
     or a date) and what (a few words for the event). When a name is missing, the column in that position is read
     instead: the first for lane, the second for at, the third for what. Up to 400 rows and 12 lanes. A row whose at
     is not a time is left out, and rows past the twelfth lane are left out. A row with no lane name goes in a lane
     called "A lane without a name".
   - One lane per group, in the order the groups first appear in the rows, so the query's order is the order the
     person sees. A column at the left names each lane in ink and, under the name, its latest step and that step's
     date ("Launch day plan, Nov 16"), so where each one stands needs no hover. Each event is a dot in the primary
     at its time on the lane's dotted track.
   - Time is real time across the window, from the day of the earliest event to the result's as_of, the day the
     query ran, or to the latest event when there is no as_of. as_of is marked as today with a dotted rule and the
     word Today. Mondays are marked on the axis under the lanes. The chart draws no grid of days, counts nothing,
     and leaves a stretch with no events as plain track: nothing marks a quiet lane as late or a busy stretch as
     good.
   - Dots that would touch in one lane step a little above or below the track, so each one can be seen and read.
   - At rest the readout names the lane with the latest step and when the others last moved: "The boat's spring
     launch moved last, yesterday  The others Nov 7 to Nov 16". A narrow column keeps fewer words.
   - Rest on a dot, or tab to the chart and use the arrow keys: left and right move through a lane's events in time,
     up and down move to the nearest event in the lane above or below, Home and End jump to the first and last, and
     Escape clears it. A ring grows on the dot, its words appear beside it on the track, the other lanes dim, and the
     readout says when, the lane and what happened: "Tue, Nov 10, 7:00 PM  Learning Portuguese  Lesson".
   Height: the lanes set it. Before the result arrives the block is drawn for four lanes; a result with another
   number settles it once, as the rows land. Lanes are 46px apart up to six and 34px up to twelve.
   Block: readout 26 + plot (212 for four lanes) + foot 26 = 264px.

   Contract: see the top of kit.js. While a query runs past 300 ms the frame's dot runs along the time axis (box.bottom).
   When the rows arrive the dots grow as the frame's sweep passes them, through setReveal. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'moments', kinds: ['chart'], marks: ['swimlanes'] });

const MAX_ROWS = 400;
const MAX_LANES = 12;
const NOMINAL = 4;             /* the lanes a result is drawn for before it says how many */
/* The column of lane names at the left: its text, then COL_GAP to the spine, then INSET to the first moment. */
const NAME_PX = 13;
const COL_GAP = 16, COL_MIN = 72, COL_FRAC = 0.4, COL_GUESS = 150;
const INSET = 10;
const RIGHT = 10;
const TODAY_ROOM = 48;         /* right of the plot for the word Today, when the column is wide enough */
const WIDE = 560;
const AXIS_GAP = 24;           /* from the last track down to the time axis */
const AXIS_FOOT = 24;          /* under the axis, for its dates */
/* Each lane's track, and its name above it and its latest step below it, in the column. */
const TIERS = Object.freeze([
  Object.freeze({ upTo: 6, pitch: 46, first: 26, nameUp: 4, stepDown: 12 }),
  Object.freeze({ upTo: MAX_LANES, pitch: 34, first: 24, nameUp: 3, stepDown: 11 }),
]);
const DOT_R = 3.6;
const DODGE = Object.freeze([0, -3.8, 3.8]);
const GROW = 0.45, GROW_BOUNCE = 0.12;
const TAU = Math.PI * 2;
const DAY_MS = 864e5;
const MIN_SPAN_DAYS = 7;


const tierFor = (n) => TIERS.find((t) => n <= t.upTo) || TIERS[TIERS.length - 1];
const LANE_NAMES = Object.freeze(['lane', 'thread', 'project']);
const UNNAMED = 'A lane without a name';
const laneKeyOf = (columns) => LANE_NAMES.find((n) => columns.includes(n)) || columns[0];
function lanesIn(input) {
  const rows = input && Array.isArray(input.rows) ? input.rows : null;
  if (!rows || !rows.length) return NOMINAL;
  const key = laneKeyOf(Array.isArray(input.columns) ? input.columns : []);
  const seen = new Set();
  for (const r of rows) { seen.add(String(r[key] ?? '')); if (seen.size >= MAX_LANES) break; }
  return kit.clamp(seen.size, 1, MAX_LANES);
}
const trackY = (k, t) => t.first + k * t.pitch;
const axisY = (n) => trackY(n - 1, tierFor(n)) + AXIS_GAP;
const plotHeight = (n) => axisY(n) + AXIS_FOOT;

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + plotHeight(lanesIn(input)) + (options.foot === false ? 0 : kit.ROWS.foot);
}

const rightPad = (width) => (width >= WIDE ? TODAY_ROOM : RIGHT);
/* The plot's rect. Before the lane names are measured the column is a guess; mount measures it. */
export function box(width, input, col = Math.min(COL_GUESS, Math.round(width * COL_FRAC))) {
  const n = lanesIn(input), t = tierFor(n);
  return { left: col, right: Math.max(col + 1, width - rightPad(width)), top: trackY(0, t), bottom: axisY(n), width, height: plotHeight(n) };
}

/* ---------- words ---------- */
function formatter(o) {
  try { return new Intl.DateTimeFormat(undefined, o); } catch (err) { return null; }
}
const F_SHORT = formatter({ month: 'short', day: 'numeric' });
const F_DAY = formatter({ weekday: 'short', month: 'short', day: 'numeric' });
const F_TIME = formatter({ hour: 'numeric', minute: '2-digit' });
const fmt = (f, t, fallback) => (f ? f.format(t) : fallback(t));
const shortDate = (t) => fmt(F_SHORT, t, (x) => kit.formatTime(x, { withDate: true, withTime: false }));
/* A day said from today when it is today or yesterday, else its date. */
function dayWords(t, today) {
  if (today) {
    const d = Math.round((startOfDay(t) - startOfDay(today)) / DAY_MS);
    if (d === 0) return 'today';
    if (d === -1) return 'yesterday';
  }
  return shortDate(t);
}
/* A lane's latest step as the column writes it: "Launch day plan, Nov 16". */
const latestText = (m) => (m.what ? `${m.what}, ${shortDate(m.t)}` : shortDate(m.t));
function whenOf(m) {
  const day = fmt(F_DAY, m.t, (x) => kit.formatTime(x, { withDate: true, withTime: false }));
  return m.dateOnly ? day : `${day}, ${fmt(F_TIME, m.t, (x) => kit.formatTime(x))}`;
}
const listText = (parts) => (parts.length > 1 ? `${parts.slice(0, -1).join(', ')} and ${parts[parts.length - 1]}` : parts[0] || '');

/* ---------- the model ---------- */
const DATE_ONLY = /^\d{4}-\d{2}-\d{2}$/;
const startOfDay = (t) => new Date(t.getFullYear(), t.getMonth(), t.getDate());
const endOfDay = (t) => new Date(t.getFullYear(), t.getMonth(), t.getDate() + 1);

function model(out) {
  const columns = Array.isArray(out && out.columns) ? out.columns : [];
  const rows = (Array.isArray(out && out.rows) ? out.rows : []).slice(0, MAX_ROWS);
  const pick = (name, i) => (columns.includes(name) ? name : columns[i]);
  const laneKey = laneKeyOf(columns), atKey = pick('at', 1), whatKey = pick('what', 2);
  const lanes = [];
  const index = new Map();
  rows.forEach((r, i) => {
    const t = kit.parseTime(r[atKey]);
    if (!t) return;
    const name = String(r[laneKey] ?? '').trim() || UNNAMED;
    let k = index.get(name);
    if (k === undefined) {
      if (lanes.length >= MAX_LANES) return;
      k = lanes.length;
      index.set(name, k);
      lanes.push({ name, moments: [] });
    }
    const what = String(kit.formatCell(r[whatKey]) || '').trim();
    lanes[k].moments.push({ i, row: r, k, t, ms: t.getTime(), what, dateOnly: typeof r[atKey] === 'string' && DATE_ONLY.test(r[atKey]) });
  });
  for (const p of lanes) p.moments.sort((a, b) => a.ms - b.ms || a.i - b.i);
  /* reading order: lane by lane, each in time */
  const order = lanes.flatMap((p) => p.moments);
  order.forEach((m, j) => { m.j = j; });
  let lo = Infinity, hi = -Infinity;
  for (const m of order) { lo = Math.min(lo, m.ms); hi = Math.max(hi, m.ms); }
  if (!order.length) { lo = hi = Date.now(); }
  const asOf = kit.parseTime(out && out.as_of);
  let start = startOfDay(new Date(lo)).getTime();
  let end = endOfDay(new Date(asOf && asOf.getTime() >= hi ? asOf.getTime() : hi)).getTime();
  if (end - start < MIN_SPAN_DAYS * DAY_MS) start = end - MIN_SPAN_DAYS * DAY_MS;
  /* today, marked where as_of falls: at its time, or at midday when it is a bare date */
  let todayMs = null;
  if (asOf) {
    const bare = typeof out.as_of === 'string' && DATE_ONLY.test(out.as_of.trim());
    todayMs = kit.clamp(asOf.getTime() + (bare ? DAY_MS / 2 : 0), start, end);
  }
  const n = Math.max(1, lanes.length);
  return { columns, lanes, order, start, end, n, tier: tierFor(n), today: asOf, todayMs };
}

function ariaLabel(M) {
  if (!M.order.length) return 'Swimlane plot of events, with no events to draw.';
  const names = listText(M.lanes.map((p) => p.name));
  const last = new Date(M.end - 1);
  const latest = M.lanes.map((p) => `${p.name}, ${latestText(p.moments[p.moments.length - 1])}`).join('; ');
  return `Swimlane plot of events, one lane each for ${names}, each event set on its date, from ${shortDate(new Date(M.start))} to ${shortDate(last)}. The latest step in each: ${latest}.`;
}

/* Cuts text to `room` px with an ellipsis. */
function cut(ctx, text, room) {
  if (ctx.measureText(text).width <= room) return text;
  let s = text;
  while (s.length > 1 && ctx.measureText(`${s}…`).width > room) s = s.slice(0, -1);
  return `${s.trimEnd()}…`;
}

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-moments');
  el.appendChild(root);
  let out = output || {};
  let M = model(out);
  const blk = kit.block(root, {
    plotHeight: plotHeight(lanesIn(out)), readout: true, foot: opts.foot !== false,
    hint: 'Use the left and right arrow keys to read the events in a lane, and up and down to move between lanes.',
  });
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  blk.plot.appendChild(canvas);
  const measure = kit.h('canvas').getContext('2d');

  let width = 0;
  let col = 0;
  let tokens = kit.readTokens(root);
  let hover = null, hoverFrom = null;
  const ring = { x: 1, v: 0 }, dim = { x: 0, v: 0 };
  /* The reveal: 'none' draws everything at once; 'live' grows each event as the frame's sweep passes it. */
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let born = [];
  let clock = 0, revealAt = 0;
  let dodgeKey = '', dodge = [];
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);

  /* ---------- geometry ---------- */
  /* The column's width: the longest lane name or latest step, held to COL_FRAC of the chart. */
  function fitColumn() {
    if (!width) return;
    let w = 0;
    if (measure) {
      measure.font = `${NAME_PX}px ${tokens.sans}`;
      for (const p of M.lanes) w = Math.max(w, measure.measureText(p.name).width);
      measure.font = kit.labelFont(tokens);
      for (const p of M.lanes) w = Math.max(w, measure.measureText(latestText(p.moments[p.moments.length - 1])).width);
    }
    col = kit.clamp(Math.ceil(w) + COL_GAP, COL_MIN, Math.max(COL_MIN, Math.floor(width * COL_FRAC)));
    dodgeKey = '';
  }
  const H = () => plotHeight(M.n);
  const B = () => box(width, out, col || undefined);
  const x0 = () => B().left + INSET;
  const X = (ms) => { const R = B().right; return x0() + ((ms - M.start) / Math.max(1, M.end - M.start)) * (R - x0()); };
  const rowTrack = (k) => trackY(k, M.tier);
  /* Each dot's step off the track: dots that would touch in one lane take the next free step. */
  function offsets() {
    const key = `${width}|${col}|${M.order.length}|${M.start}|${M.end}`;
    if (key === dodgeKey) return dodge;
    dodge = new Array(M.order.length).fill(0);
    for (const p of M.lanes) {
      const last = DODGE.map(() => -Infinity);
      for (const m of p.moments) {
        const x = X(m.ms);
        let s = DODGE.findIndex((_, d) => x - last[d] >= DOT_R * 2 + 0.6);
        if (s < 0) s = 0;
        last[s] = x;
        dodge[m.j] = DODGE[s];
      }
    }
    dodgeKey = key;
    return dodge;
  }
  const dotAt = (m) => [X(m.ms), rowTrack(m.k) + (offsets()[m.j] || 0)];

  function growth(j) {
    if (mode === 'none') return 1;
    if (born[j] === undefined) return 0;
    if (reduced()) return 1;
    return Math.max(0, kit.stepSpring(clock - born[j], GROW, GROW_BOUNCE));
  }

  /* ---------- drawing ---------- */
  function draw() {
    if (!width || !M.order.length) return;
    const HH = H();
    const ctx = kit.fitCanvas(canvas, width, HH);
    const T = tokens, b = B();
    const L = b.left, R = b.right, floor = b.bottom, X0 = x0();
    const live = mode === 'live';
    const clipX = live && reveal < Infinity ? reveal + 3 : Infinity;
    const labelA = live && !reduced() ? kit.seg(clock - revealAt, 0, 0.3) : 1;
    const hv = hover;
    const hm = hv !== null ? M.order[hv] : null;
    const dimA = hv !== null ? kit.lerp(1, 0.4, dim.x) : 1;

    /* the column: each lane's name, and under it its latest step and that step's date */
    ctx.save();
    ctx.textBaseline = 'alphabetic';
    ctx.textAlign = 'left';
    ctx.globalAlpha = labelA;
    const room = L - COL_GAP;
    const fade = (c) => kit.rgba(T.rgb[c], T.rgb[c][3] * kit.lerp(1, 0.6, dim.x));
    M.lanes.forEach((p, k) => {
      const y = rowTrack(k), quiet = hm && hm.k !== k;
      ctx.font = `${NAME_PX}px ${T.sans}`;
      ctx.fillStyle = quiet ? fade('ink') : T.ink;
      ctx.fillText(cut(ctx, p.name, room), 0, y - M.tier.nameUp);
      ctx.font = kit.labelFont(T);
      ctx.fillStyle = quiet ? fade('muted') : T.muted;
      ctx.fillText(cut(ctx, latestText(p.moments[p.moments.length - 1]), room), 0, y + M.tier.stepDown);
    });
    ctx.restore();

    /* the tracks and the time axis arrive behind the sweep */
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, HH); ctx.clip(); }
    M.lanes.forEach((p, k) => kit.dotted(ctx, X0, rowTrack(k) + 0.5, R, rowTrack(k) + 0.5, { gap: 4, width: 1, color: T.border }));
    ctx.fillStyle = T.borderStrong;
    ctx.fillRect(L, floor, R - L, 1);
    /* a pinprick on each Monday, under the axis */
    const mondays = new Path2D();
    const first = new Date(M.start);
    const mondaysAt = [];
    for (let d = new Date(first.getFullYear(), first.getMonth(), first.getDate()); d.getTime() <= M.end; d = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1)) {
      if (d.getDay() !== 1) continue;
      const x = X(d.getTime());
      if (x < X0 - 0.5 || x > R + 0.5) continue;
      mondaysAt.push([x, d]);
      mondays.moveTo(x + 1.1, floor + 5.5); mondays.arc(x, floor + 5.5, 1.1, 0, TAU);
    }
    ctx.fillStyle = T.muted;
    ctx.fill(mondays);
    ctx.restore();

    /* dates: the first day, then each Monday, any that would touch the one before left out */
    ctx.save();
    ctx.font = kit.labelFont(T);
    ctx.fillStyle = T.muted;
    ctx.textBaseline = 'alphabetic';
    ctx.textAlign = 'left';
    let lastEnd = -Infinity;
    for (const [x, d, isFirst] of [[X0, first, true], ...mondaysAt]) {
      const text = shortDate(d), w = ctx.measureText(text).width;
      let a0 = isFirst ? x - 2 : x - w / 2;
      if (a0 + w > R + 6) a0 = R + 6 - w;
      if (a0 < lastEnd + 8) continue;
      lastEnd = a0 + w;
      const a = labelA * (clipX < Infinity ? kit.seg(clipX - x, 0, 24) : 1);
      if (a <= 0) continue;
      ctx.globalAlpha = a;
      ctx.fillText(text, a0, HH - 5);
    }
    ctx.restore();

    /* the spine: fine dots from the first track to the axis, an ink dot at each end */
    kit.dotAxis(ctx, T, L, b.top, floor);

    /* today: a dotted rule in the primary from above the first lane to the axis, with its word at the top on a
       halo of the page, clear of a dot stepped up off the first track */
    if (M.todayMs !== null) {
      const tx = X(M.todayMs), top = b.top - 16;
      const a = labelA * (clipX < Infinity ? kit.seg(clipX - tx, 0, 24) : 1);
      if (a > 0) {
        ctx.save();
        ctx.globalAlpha = a;
        kit.dotted(ctx, tx, top, tx, floor, { gap: 3.5, width: 1.2, color: kit.rgba(T.rgb.s0, T.rgb.s0[3] * 0.5) });
        ctx.font = kit.labelFont(T);
        ctx.fillStyle = T.muted;
        ctx.textBaseline = 'alphabetic';
        const w = ctx.measureText('Today').width;
        const right = tx + 6 + w <= width - 2;
        ctx.textAlign = right ? 'left' : 'right';
        ctx.lineJoin = 'round'; ctx.lineWidth = 4; ctx.strokeStyle = T.page;
        ctx.strokeText('Today', right ? tx + 6 : tx - 6, top + 6);
        ctx.fillText('Today', right ? tx + 6 : tx - 6, top + 6);
        ctx.restore();
      }
    }

    /* the events: a dot in the primary for each, on page-colored halos so touching dots stay apart */
    const s0 = T.rgb.s0;
    const halos = new Path2D(), dots = [new Path2D(), new Path2D()];
    for (const m of M.order) {
      const g = growth(m.j);
      if (g <= 0) continue;
      const [x, y] = dotAt(m);
      const r = DOT_R * kit.clamp(g, 0, 1.2) + (m.j === hv ? 0.5 : 0);
      halos.moveTo(x + r + 1.1, y); halos.arc(x, y, r + 1.1, 0, TAU);
      const k = hm && hm.k !== m.k ? 1 : 0;
      dots[k].moveTo(x + r, y); dots[k].arc(x, y, r, 0, TAU);
    }
    ctx.fillStyle = T.page;
    ctx.fill(halos);
    ctx.fillStyle = T.s0;
    ctx.fill(dots[0]);
    ctx.fillStyle = kit.rgba(s0, s0[3] * dimA);
    ctx.fill(dots[1]);

    /* the event you rest on: a ring, and its words over it */
    if (hm && growth(hm.j) > 0) {
      const [x, y] = dotAt(hm);
      ctx.save();
      ctx.lineWidth = 1;
      ctx.strokeStyle = kit.rgba(s0, Math.min(1, s0[3] * 1.1) * 0.9);
      ctx.beginPath(); ctx.arc(x, y, DOT_R + 1.5 + 3.5 * ring.x, 0, TAU); ctx.stroke();
      if (hm.what) {
        /* beside the dot on its track, on the page's own paint so the dots it passes over do not show through;
           left of the dot where it would run past the right edge */
        ctx.font = `12px ${T.sans}`;
        ctx.textBaseline = 'middle';
        ctx.textAlign = 'left';
        const off = DOT_R + 9;
        const text = cut(ctx, hm.what, Math.max(x - off - X0, R - x - off));
        const w = ctx.measureText(text).width;
        const tx = x + off + w <= R + 4 ? x + off : x - off - w;
        ctx.globalAlpha = reduced() ? 1 : kit.clamp(ring.x * 1.6, 0, 1);
        ctx.fillStyle = T.page;
        ctx.fillRect(tx - 4, y - 8, w + 8, 16);
        ctx.fillStyle = T.ink;
        ctx.fillText(text, tx, y);
      }
      ctx.restore();
    }
  }

  /* ---------- the readout ---------- */
  function readout() {
    const node = blk.readout;
    if (!node || !M.order.length) return;
    if (hover === null || !M.order[hover]) {
      /* at rest: the lane that moved last, then when each of the others did, then the span of those days */
      const last = (p) => p.moments[p.moments.length - 1];
      const lanes = M.lanes.filter((p) => p.moments.length).sort((a, b) => last(b).ms - last(a).ms);
      const [top, ...rest] = lanes;
      const lead = { label: rest.length ? `${top.name} moved last,` : `${top.name} last moved`, value: dayWords(last(top).t, M.today) };
      const each = [lead, ...rest.map((p) => ({ label: p.name, value: dayWords(last(p).t, M.today) }))];
      if (rest.length < 2) { kit.fitReadout(node, [each, [lead]]); return; }
      const lo = last(rest[rest.length - 1]).t, hi = last(rest[0]).t;
      const span = startOfDay(lo).getTime() === startOfDay(hi).getTime() ? dayWords(lo, M.today) : `${shortDate(lo)} to ${shortDate(hi)}`;
      kit.fitReadout(node, [each, [lead, { label: 'The others', value: span }], [lead]]);
      return;
    }
    const m = M.order[hover], name = M.lanes[m.k].name;
    const what = m.what || '-';
    kit.fitReadout(node, [
      [{ when: whenOf(m) }, { label: name, value: what }],
      [{ when: shortDate(m.t) }, { label: name, value: what }],
    ]);
  }

  function setHover(j, from) {
    if (j === hover) { hoverFrom = from; return; }
    hover = j; hoverFrom = from;
    if (j !== null) { ring.x = reduced() ? 1 : 0; ring.v = 0; }
    readout();
    loop.wake();
  }

  /* ---------- the loop: runs only while a ring grows, the others dim, or events grow ---------- */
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
      for (let j = 0; j < born.length; j++) if (born[j] !== undefined && clock - born[j] < 1.2) { moving = true; break; }
      if (reveal < Infinity) moving = true;
    }
    draw();
    return moving;
  }

  /* ---------- the reveal the frame drives ---------- */
  function markBorn() {
    for (const m of M.order) if (born[m.j] === undefined && (reveal === Infinity || X(m.ms) <= reveal)) born[m.j] = clock;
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
  /* The lane under the pointer, then its event nearest in time. */
  function nearest(px, py) {
    let k = 0, dy = Infinity;
    M.lanes.forEach((p, i) => { const d = Math.abs(rowTrack(i) - py); if (d < dy) { dy = d; k = i; } });
    let best = null, dx = Infinity;
    for (const m of M.lanes[k].moments) { const d = Math.abs(X(m.ms) - px); if (d < dx) { dx = d; best = m.j; } }
    return best;
  }
  const pick = (e) => { const r = canvas.getBoundingClientRect(); return nearest(e.clientX - r.left, e.clientY - r.top); };
  /* A mouse reads the event under it and lets go when it leaves. A finger lifts as soon as it taps, so a tap keeps
     its event until the same one is tapped again or the chart loses focus. A drag along a lane scrubs. */
  const onMove = (e) => {
    if (!width || !M.order.length) return;
    if (e.pointerType === 'touch' && !e.buttons) return;
    setHover(pick(e), e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onDown = (e) => {
    if (!width || !M.order.length) return;
    const j = pick(e);
    if (e.pointerType === 'touch' && hoverFrom === 'touch' && hover === j) { setHover(null, null); return; }
    setHover(j, e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onLeave = () => { if (hoverFrom === 'pointer') setHover(null, null); };
  blk.plot.addEventListener('pointermove', onMove);
  blk.plot.addEventListener('pointerdown', onDown);
  blk.plot.addEventListener('pointerleave', onLeave);
  const stopKeys = kit.keyNav(blk.plot, {
    count: () => M.order.length,
    get: () => hover,
    set: (j, why) => {
      if (why === 'blur') { if (hoverFrom === 'key' || hoverFrom === 'touch') setHover(null, null); return; }
      setHover(j, 'key');
    },
  });
  /* Up and down: the event nearest in time in the lane above or below. */
  const onRowKey = (e) => {
    if (e.altKey || e.ctrlKey || e.metaKey || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown')) return;
    if (!M.order.length) return;
    e.preventDefault();
    if (hover === null) { setHover(e.key === 'ArrowDown' ? 0 : M.lanes[M.lanes.length - 1].moments[0].j, 'key'); return; }
    const m = M.order[hover];
    const k = kit.clamp(m.k + (e.key === 'ArrowDown' ? 1 : -1), 0, M.lanes.length - 1);
    if (k === m.k) return;
    let best = null, d = Infinity;
    for (const q of M.lanes[k].moments) { const dd = Math.abs(q.ms - m.ms); if (dd < d) { d = dd; best = q.j; } }
    if (best !== null) setHover(best, 'key');
  };
  blk.plot.addEventListener('keydown', onRowKey);

  /* ---------- setup and the handle ---------- */
  function apply() {
    M = model(out);
    fitColumn();
    dodgeKey = '';
    born = [];
    hover = null; hoverFrom = null;
    blk.plot.style.height = `${H()}px`;
    kit.setLabel(blk.plot, ariaLabel(M));
    readout();
    kit.foot(blk.foot, out, opts);
    if (mode === 'live') { if (width) markBorn(); rowsWait(reveal < Infinity); }
    draw();
  }
  const stopWidth = kit.observeWidth(blk.plot, (w) => {
    width = w;
    fitColumn();
    if (mode === 'live') markBorn();
    readout();
    draw();
  });
  const stopTheme = kit.watchTheme(root, () => {
    const t = kit.readTokens(root);
    if (t.signature !== tokens.signature) { tokens = t; fitColumn(); draw(); }
  });
  const stopDpr = kit.watchDpr(() => draw());
  const stopMotion = kit.watchReducedMotion(() => { rowsWait(mode === 'live' && reveal < Infinity); loop.wake(); });
  /* the column is measured in the sans, so it is measured again once the page's fonts arrive */
  const fonts = typeof document !== 'undefined' && document.fonts && document.fonts.addEventListener ? document.fonts : null;
  const onFonts = () => { fitColumn(); draw(); };
  if (fonts) fonts.addEventListener('loadingdone', onFonts);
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
      if (fonts) fonts.removeEventListener('loadingdone', onFonts);
      blk.plot.removeEventListener('pointermove', onMove);
      blk.plot.removeEventListener('pointerdown', onDown);
      blk.plot.removeEventListener('pointerleave', onLeave);
      blk.plot.removeEventListener('keydown', onRowKey);
      root.remove();
    },
  };
}
