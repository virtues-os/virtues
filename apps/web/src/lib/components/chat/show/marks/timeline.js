// @ts-nocheck
// Ported from the dot labs chart kit (charts/timeline.js in the design folder).
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* timeline.js: the timeline kind, drawn as a lane per day with every entry at its time of day. Kind "timeline";
   Show.svelte routes every plain timeline here.

   Each row has a start, an optional end and a label. A span is a bar and an instant is a dot. Within a day,
   overlapping items take the next lane down, eight lanes at most, and the readout above names what you rest on:
   the label, the time, and for a span within a day its length ("The river path  12:24 PM to 12:58 PM  34 min").
   The hours stay put while the days move:
   - The x axis is the hour of the day, the same for every day in the result: from the hour the earliest item
     starts to the hour the latest one ends, at least eight hours wide.
   - Day, week and month are one zoom. The day is the whole plot, with each lane's label over its bar. The week is
     seven rows, Monday at the top, with a label inside each bar wide enough to hold it. The month is every day of
     the month as a thin row. Zooming changes only the heights of the rows, so an item never moves along its hour.
     Between week and month every item folds into a dot at its starting hour, in hour order, so morning items reach
     their dots first (lab 9's fold). A habit at one hour lines up as a column.
   - A pinch, a ctrl or command wheel, or Day, Week and Month in the foot move between them. A gesture leans toward
     the next level on a rubber band and commits past 0.28 (lab 9 and lab 12), and zooming in opens the day under
     your fingers or pointer. Press a row in the week or the month to open that day. The keys D, W and M go straight
     to a level.
   - A day arrives as its ring unrolling into its line (lab 12's a-unroll). While the frame's sweep makes its
     pass, the day's hours sit on a ring standing on the axis at its left end, one turn of the ring for the whole
     axis, each item on the ring at its hour. The ring rolls out at the sweep's front, every hour touches down at
     its own place on the axis, and each item rises into its lane as it lands. Under reduced motion, and when the
     result is already there at mount, the day is simply there.
   Every label on the canvas is in kit.labelFont. The plot has a dotted rule at its left edge with an ink dot at
   each end (kit.dotAxis) and a dotted line at each hour tick. Items with no time of day (bare dates) or longer
   than a day cannot share an hour axis, so such a result is drawn on one time axis from the first start to the
   last end, with a label inside each bar wide enough to hold it.

   Contract: see the top of kit.js. Block: readout 26 + plot 200 + foot 26 = 252px, whatever the lanes, so the frame
   can hold it before the rows arrive. options.onOpenRow(ref, label), when given, opens an item whose row has its
   own record ref beside the chat. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'timeline', kinds: ['timeline'], marks: [] });

const PLOT_H = 200;
/* The left pad holds a week's row label at 11px, the widest being "Wed 30". */
const PAD = Object.freeze({ top: 8, right: 10, bottom: 22, left: 52 });
const LANE_MAX = 34;         /* a day's lane: an 11px label over a 10px bar */
const MAX_LANES = 8;         /* more lanes than this would be too thin to read in a week's row */
const LINEAR_LANE = 20;      /* a lane, for a result drawn on one time axis */
const TAU = Math.PI * 2;
const HOUR_MS = 36e5, DAY_MS = 864e5;
const LEVEL_TEXT = ['Day', 'Week', 'Month'];
const HINT_CLOCK = 'Use the left and right arrow keys to read each item, and D, W or M to see its day, week or month. Pinch or use the zoom buttons below the chart to move between them.';
const HINT_LINEAR = 'Use the left and right arrow keys to read each item.';

const CSS = `
.vk-timeline .vk-plot{user-select:none;-webkit-user-select:none}
.vk-timeline .vk-tl-seg{display:inline-flex;align-items:center;gap:8px;margin-left:auto;flex:none}
.vk-timeline .vk-tl-seg.vk-tl-top{position:absolute;top:0;right:0;height:20px}
.vk-timeline .vk-tl-seg[hidden]{display:none}
.vk-timeline .vk-tl-seg button{all:unset;position:relative;cursor:pointer;font:inherit;font-size:12px;line-height:18px;padding:0 2px;border-radius:2px;color:var(--vk-primary);white-space:nowrap}
.vk-timeline .vk-tl-seg button[aria-pressed="true"]{color:var(--vk-ink);cursor:default}
.vk-timeline .vk-tl-seg button[aria-pressed="true"]::before{content:'';display:inline-block;width:4px;height:4px;margin:0 5px 0 0;border-radius:50%;background:currentColor;vertical-align:middle;position:relative;top:-1px}
.vk-timeline .vk-tl-seg button[aria-pressed="false"]:hover{text-decoration:underline;text-underline-offset:3px;text-decoration-thickness:1px}
@media (pointer:coarse){.vk-timeline .vk-tl-seg button::after{content:'';position:absolute;left:-5px;right:-5px;top:-12px;bottom:-12px}}
`;

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + PLOT_H + (options.foot === false ? 0 : kit.ROWS.foot);
}

/* The rows' rect: the hours run along it, a dotted rule stands at its left edge and the frame's dot on its floor. */
export function box(width) {
  return kit.plotBox(width, PLOT_H, PAD);
}

/* ---------- words ---------- */
function formatter(opts) {
  try { return new Intl.DateTimeFormat(undefined, opts); } catch (err) { return null; }
}
const F = {
  dayLong: formatter({ weekday: 'long', month: 'long', day: 'numeric' }),
  dayShort: formatter({ weekday: 'short', month: 'short', day: 'numeric' }),
  monthDay: formatter({ month: 'long', day: 'numeric' }),
  monthYear: formatter({ month: 'long', year: 'numeric' }),
  weekday: formatter({ weekday: 'short' }),
  time: formatter({ hour: 'numeric', minute: '2-digit' }),
  hour: formatter({ hour: 'numeric' }),
  shortDate: formatter({ month: 'short', day: 'numeric' }),
};
const fmt = (f, t, fallback) => (f ? f.format(t) : fallback(t));
const dayLong = (t) => fmt(F.dayLong, t, (x) => x.toDateString());
const dayShort = (t) => fmt(F.dayShort, t, (x) => kit.formatTime(x, { withDate: true, withTime: false }));
const timeOf = (t) => fmt(F.time, t, (x) => kit.formatTime(x));
const shortDate = (t) => fmt(F.shortDate, t, (x) => kit.formatTime(x, { withDate: true, withTime: false }));
function hourName(h) {
  const t = new Date(2000, 0, 3, Math.floor(((h % 24) + 24) % 24), Math.round((h % 1) * 60));
  return fmt(h % 1 ? F.time : F.hour, t, (x) => kit.formatTime(x));
}
/* "Mon 9": the row label in the week, in the reader's language */
const rowLabel = (t) => `${fmt(F.weekday, t, (x) => ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'][x.getDay()])} ${t.getDate()}`;

/* Days are counted from Monday, January 3, 2000, so (index mod 7) is the weekday with Monday 0. A local date's
   midnight is built from its fields, so a day with a clock change is still one day. */
const EPOCH = new Date(2000, 0, 3).getTime();
const dayIndex = (t) => Math.round((new Date(t.getFullYear(), t.getMonth(), t.getDate()).getTime() - EPOCH) / DAY_MS);
const dateOf = (d) => new Date(2000, 0, 3 + d);
const weekdayOf = (d) => ((d % 7) + 7) % 7;
const smooth = (a, b, x) => { const t = kit.clamp((x - a) / (b - a), 0, 1); return t * t * (3 - 2 * t); };

/* ---------- the model ---------- */
const DATE_ONLY = /^\d{4}-\d{2}-\d{2}$/;

function model(out) {
  const rows = Array.isArray(out && out.rows) ? out.rows : [];
  const items = [];
  rows.forEach((row, i) => {
    const start = kit.parseTime(row.start);
    if (!start) return;
    const endRaw = kit.parseTime(row.end);
    const end = endRaw && endRaw > start ? endRaw : null;
    items.push({
      i, row, start, end, instant: !end,
      label: typeof row.label === 'string' ? row.label : String(row.label ?? ''),
      t0: start.getTime(), t1: end ? end.getTime() : start.getTime(),
      dateOnly: typeof row.start === 'string' && DATE_ONLY.test(row.start),
    });
  });
  items.sort((a, b) => a.t0 - b.t0 || a.i - b.i);
  const M = { items, mode: 'clock', byDay: new Map(), level: 0, focus: 0 };
  if (!items.length) { M.mode = 'empty'; return M; }
  if (items.some((it) => it.dateOnly || it.t1 - it.t0 > 26 * HOUR_MS)) {
    M.mode = 'linear';
    M.lo = Math.min(...items.map((it) => it.t0));
    M.hi = Math.max(...items.map((it) => it.t1));
    M.span = Math.max(M.hi - M.lo, 60000);
    return M;
  }
  for (const it of items) {
    it.day = dayIndex(it.start);
    it.hs = it.start.getHours() + it.start.getMinutes() / 60 + it.start.getSeconds() / 3600;
    it.he = it.instant ? it.hs : it.hs + (it.t1 - it.t0) / HOUR_MS;
    if (!M.byDay.has(it.day)) M.byDay.set(it.day, []);
    M.byDay.get(it.day).push(it);
  }
  /* the hours every day shares: whole hours, at least eight of them, past midnight only when an item is */
  const hs = items.map((it) => it.hs), he = items.map((it) => it.he);
  let lo = Math.floor(Math.min(...hs)), hi = Math.ceil(Math.max(...he));
  if (hi <= lo) hi = lo + 1;
  if (hi - lo < 8) { const grow = 8 - (hi - lo); lo -= Math.floor(grow / 2); hi += Math.ceil(grow / 2); }
  const late = Math.max(...he) > 24 ? 30 : 24;
  if (hi > late) { lo -= hi - late; hi = late; }
  if (lo < 0) { hi = Math.min(late, hi - lo); lo = 0; }
  M.lo = lo; M.hi = hi;
  for (const it of items) it.f0 = 0.3 * kit.clamp((it.hs - lo) / (hi - lo), 0, 1);
  const days = [...M.byDay.keys()].sort((a, b) => a - b);
  const weekOf = (d) => d - weekdayOf(d);
  M.level = days.length === 1 ? 0 : weekOf(days[0]) === weekOf(days[days.length - 1]) ? 1 : 2;
  /* the day it opens on: the one with the most items, the latest on a tie */
  let best = -1;
  for (const d of days) { const n = M.byDay.get(d).length; if (n >= best) { best = n; M.focus = d; } }
  return M;
}

/* ---------- the component ---------- */
export function mount(el, output, options = {}) {
  kit.ensureStyles();
  kit.ensureCss('timeline', CSS);
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-timeline');
  el.appendChild(root);
  const parts = kit.block(root, { plotHeight: PLOT_H, readout: true, foot: opts.foot !== false, hint: HINT_CLOCK });
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  parts.plot.appendChild(canvas);
  const seg = kit.h('div', 'vk-tl-seg', { role: 'group', 'aria-label': 'Zoom' });
  const segBtns = LEVEL_TEXT.map((text, l) => {
    const b = kit.h('button', null, { type: 'button', 'aria-pressed': 'false' });
    b.textContent = text;
    b.addEventListener('click', () => goTo(l));
    seg.appendChild(b);
    return b;
  });

  let out = output || {};
  let M = model(out);
  let width = 0;
  let tokens = kit.readTokens(root);
  let level = M.level, z = level, zMode = 'idle', committing = false;
  const zs = { x: z, v: 0 };
  let acc = 0, lastWheel = 0, springD = 0.42, springB = 0.12;
  let focus = M.focus, sets = null;
  let hover = null, hoverFrom = null, hoverDay = null;
  const dim = { x: 0, v: 0 }, ring = { x: 1, v: 0 };
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let born = [], landed = [], arriveDay = false;
  let clock = 0, revealAt = 0;
  let placed = [], rowsNow = new Map(), lanesByDay = new Map();
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);

  /* ---------- geometry ---------- */
  const B = () => box(width);
  const X = (h) => { const b = B(); return b.left + (h - M.lo) / (M.hi - M.lo) * (b.right - b.left); };
  const XL = (t) => { const b = B(); return b.left + (t - M.lo) / M.span * (b.right - b.left); };
  function daySets() {
    if (sets && sets.focus === focus) return sets;
    const monday = focus - weekdayOf(focus);
    const week = Array.from({ length: 7 }, (_, k) => monday + k);
    const fd = dateOf(focus);
    const m0 = dayIndex(new Date(fd.getFullYear(), fd.getMonth(), 1)), m1 = dayIndex(new Date(fd.getFullYear(), fd.getMonth() + 1, 0));
    const month = [];
    for (let d = m0; d <= m1; d++) month.push(d);
    const all = [...new Set(month.concat(week))].sort((a, b) => a - b);
    sets = { focus, week, month, all, inWeek: new Set(week), inMonth: new Set(month) };
    return sets;
  }
  /* Each day's row at zoom z (0 day, 1 week, 2 month): only heights change, and they always fill the plot. */
  function rowsAt(zc) {
    const b = B(), ph = b.bottom - b.top, S = daySets();
    const e0 = kit.ease.inOut(kit.clamp(zc, 0, 1)), e1 = kit.ease.inOut(kit.clamp(zc - 1, 0, 1));
    const rows = new Map();
    let y = b.top;
    for (const d of S.all) {
      const h0 = d === focus ? ph : 0, h1 = S.inWeek.has(d) ? ph / 7 : 0, h2 = S.inMonth.has(d) ? ph / S.month.length : 0;
      const h = zc <= 1 ? kit.lerp(h0, h1, e0) : kit.lerp(h1, h2, e1);
      rows.set(d, { y, h });
      y += h;
    }
    return rows;
  }
  /* The lanes, in pixels so an instant's dot claims room too, computed per day for the shared hours. */
  function computeLanes() {
    lanesByDay = new Map();
    if (!width) return;
    if (M.mode === 'linear') {
      const lanes = kit.assignLanes(M.items.map((it) => ({ start: XL(it.t0), end: Math.max(XL(it.t1), XL(it.t0) + 8) })), 2);
      M.items.forEach((it, k) => { it.lane = Math.min(lanes[k], MAX_LANES - 1); });
      return;
    }
    for (const [d, list] of M.byDay) {
      const lanes = kit.assignLanes(list.map((it) => ({ start: X(it.hs), end: Math.max(X(Math.min(it.he, M.hi)), X(it.hs) + 8) })), 2);
      list.forEach((it, k) => { it.lane = Math.min(lanes[k], MAX_LANES - 1); });
      lanesByDay.set(d, Math.max(1, ...list.map((it) => it.lane + 1)));
    }
  }
  function hourTicks() {
    const b = B(), span = M.hi - M.lo, w = b.right - b.left;
    const step = [1, 2, 3, 4, 6].find((s) => (w / span) * s >= 56) || 6;
    const out = [];
    for (let h = Math.ceil(M.lo / step) * step; h <= M.hi + 1e-9; h += step) out.push(h);
    return out;
  }

  /* ---------- words ---------- */
  function levelTitle(l = level) {
    if (M.mode === 'linear') return `${shortDate(new Date(M.lo))} to ${shortDate(new Date(M.hi))}`;
    if (M.mode !== 'clock') return '';
    const S = daySets();
    if (l === 0) return dayLong(dateOf(focus));
    if (l === 1) {
      const a = dateOf(S.week[0]), b = dateOf(S.week[6]);
      return a.getMonth() === b.getMonth() ? `${fmt(F.monthDay, a, shortDate)} to ${b.getDate()}` : `${fmt(F.monthDay, a, shortDate)} to ${fmt(F.monthDay, b, shortDate)}`;
    }
    return fmt(F.monthYear, dateOf(focus), (x) => `${x.getMonth() + 1}/${x.getFullYear()}`);
  }
  /* a time with its day when the view spans days; a bare date (midnight) is the day alone, as formatTime has it */
  const stamp = (t, withDate) => {
    if (!withDate) return timeOf(t);
    return t.getHours() === 0 && t.getMinutes() === 0 ? dayShort(t) : `${dayShort(t)}, ${timeOf(t)}`;
  };
  /* "Thu, Nov 12, 5:50 PM to 7:55 PM" when the view spans days, "5:50 PM to 7:55 PM" within a day or when
     `short` asks for the times alone (the row label already names the day). */
  function whenText(it, short = false) {
    const withDate = !short && (M.mode === 'linear' ? M.span > DAY_MS : level > 0);
    const from = stamp(it.start, withDate);
    if (it.instant) return from;
    const same = it.end.toDateString() === it.start.toDateString();
    return `${from} to ${same ? timeOf(it.end) : stamp(it.end, true)}`;
  }
  function ariaText() {
    if (M.mode === 'empty') return 'Timeline with no items';
    if (M.mode === 'linear') return `Timeline from ${levelTitle()}`;
    const l = level;
    const hours = `by the hour from ${hourName(M.lo)} to ${hourName(M.hi)}`;
    return l === 0 ? `Timeline of ${levelTitle(0)}, ${hours}` : `Timeline of ${levelTitle(l)}, one row a day, ${hours}`;
  }
  function readout() {
    if (!parts.readout) return;
    if (hover !== null && M.items[hover]) {
      /* the label, its times and, on the hour axis, a span's length; a narrow line drops the date, then the end
         time. A span on the one time axis can run for days, which reads better as its dates than as hours. */
      const it = M.items[hover];
      const length = it.instant || M.mode !== 'clock' ? [] : [{ value: kit.formatDuration((it.t1 - it.t0) / 6e4) }];
      const line = (when) => (it.label ? [{ when: it.label }, { label: when }] : [{ when }]).concat(length);
      const short = M.mode === 'clock' || M.span <= DAY_MS;
      kit.fitReadout(parts.readout, [
        line(whenText(it)),
        line(whenText(it, short)),
        line(short ? timeOf(it.start) : stamp(it.start, true)),
      ]);
      return;
    }
    if (hoverDay !== null && M.mode === 'clock') { kit.setReadout(parts.readout, [{ when: dayLong(dateOf(hoverDay)) }]); return; }
    kit.setReadout(parts.readout, [{ when: levelTitle() }]);
  }
  let shownLevel = -1;
  function levelShown() {
    const l = M.mode === 'clock' ? level : -1;
    segBtns.forEach((b, k) => b.setAttribute('aria-pressed', String(k === l)));
    kit.setLabel(parts.plot, ariaText());
    if (l !== shownLevel) { shownLevel = l; readout(); }
  }

  /* ---------- the zoom: a gesture on a rubber band that commits past 0.28, or a level from the keys or buttons ---------- */
  /* a zoom during the arrival lands every item at once, so nothing is left on the ring */
  function finishArrival() {
    if (!arriveDay) return;
    M.items.forEach((_, k) => { if (landed[k] === undefined) landed[k] = clock - 2; });
  }
  function startGesture(zoomIn, pt) {
    if (M.mode !== 'clock') return false;
    if (zMode === 'spring' && committing && Math.abs(z - level) > 0.3) return false;
    finishArrival();
    if (zMode !== 'gesture') {
      if (zoomIn && Math.abs(z - level) < 0.05 && pt) pickFocusAt(pt);
      acc = 0.36 * Math.atanh(kit.clamp((z - level) / 0.36, -0.98, 0.98));
      zMode = 'gesture';
    }
    return true;
  }
  function release() {
    const d = z - level, nl = level + Math.sign(d);
    committing = Math.abs(d) > 0.28 && nl >= 0 && nl <= 2;
    if (committing) { level = nl; springD = 0.42; springB = 0.12; } else { springD = 0.34; springB = 0; }
    zs.x = z; zs.v = 0;
    if (reduced()) { z = level; zMode = 'idle'; } else zMode = 'spring';
    shownLevel = -1;
    levelShown();
  }
  function goTo(l) {
    if (M.mode !== 'clock') return;
    l = kit.clamp(l, 0, 2);
    if (l === level && zMode === 'idle' && z === l) return;
    finishArrival();
    level = l; committing = true;
    zs.x = z; zs.v = 0; springD = 0.45; springB = 0.08;
    if (reduced()) { z = l; zMode = 'idle'; } else zMode = 'spring';
    shownLevel = -1;
    levelShown();
    loop.wake();
  }
  function setFocus(d) {
    if (d === focus || d === null || d === undefined) return;
    focus = d;
    shownLevel = -1;
    levelShown();
  }
  function rowAt(y) {
    for (const [d, r] of rowsNow) if (r.h > 0.5 && y >= r.y && y < r.y + r.h) return d;
    return null;
  }
  function pickFocusAt(pt) { const d = rowAt(pt[1]); if (d !== null) setFocus(d); }

  /* ---------- reveal: at the day the ring unrolls with the frame's sweep; otherwise items grow as it passes ---------- */
  const itemX = (it) => (M.mode === 'linear' ? XL(it.t0) : X(it.hs));
  const itemX1 = (it) => (M.mode === 'linear' ? Math.max(XL(it.t1), XL(it.t0) + 3) : it.instant ? X(it.hs) : Math.max(X(Math.min(it.he, M.hi)), X(it.hs) + 3));
  function markBorn() {
    if (!width) return;
    const b = B();
    M.items.forEach((it, k) => {
      if (arriveDay) {
        if (landed[k] === undefined && (reveal === Infinity || itemX1(it) - b.left <= reveal - b.left)) landed[k] = clock;
      } else if (born[k] === undefined && (reveal === Infinity || itemX(it) <= reveal)) born[k] = clock;
    });
  }
  function growth(k) {
    if (mode === 'none' || reduced()) return 1;
    if (arriveDay) return landed[k] === undefined ? 0 : kit.clamp(kit.stepSpring(clock - landed[k], 0.36, 0), 0, 1);
    if (born[k] === undefined) return 0;
    return Math.max(0, kit.stepSpring(clock - born[k], 0.45, 0.1));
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
    if (mode === 'none') { mode = 'live'; revealAt = clock; arriveDay = M.mode === 'clock' && level === 0 && !reduced(); }
    reveal = x;
    markBorn();
    rowsWait(reveal < Infinity);
    loop.wake();
  }

  /* ---------- drawing ---------- */
  function fitText(ctx, text, room) {
    if (room <= 8) return '';
    if (ctx.measureText(text).width <= room) return text;
    let n = text.length;
    while (n > 1 && ctx.measureText(`${text.slice(0, n)}…`).width > room) n--;
    return n > 1 ? `${text.slice(0, n)}…` : '';
  }
  /* the dotted rule at the left edge, the floor, and the hour grid with its labels */
  function frame(ctx, T, b, ticks, landedTo, labelA) {
    for (const h of ticks) {
      const x = X(h);
      if (x - b.left > landedTo + 0.5) continue;
      if (Math.abs(x - b.left) > 1) kit.dotted(ctx, x, b.top, x, b.bottom, { gap: 5, width: 1.1, color: T.borderSubtle });
    }
    ctx.fillStyle = T.borderStrong;
    ctx.fillRect(b.left, b.bottom, Math.min(b.right - b.left, landedTo), 1);
    ctx.save();
    ctx.globalAlpha = labelA;
    ctx.font = kit.labelFont(T); ctx.fillStyle = T.muted; ctx.textBaseline = 'alphabetic';
    ticks.forEach((h, k) => {
      const x = X(h);
      if (x - b.left > landedTo + 0.5) return;
      ctx.textAlign = Math.abs(x - b.left) < 1 ? 'left' : Math.abs(x - b.right) < 1 || (k === ticks.length - 1 && x > b.right - 20) ? 'right' : 'center';
      ctx.fillText(hourName(h), x, PLOT_H - 7);
    });
    ctx.restore();
    kit.dotAxis(ctx, T, b.left, b.top, b.bottom);
  }

  function draw() {
    if (!width) return;
    const ctx = kit.fitCanvas(canvas, width, PLOT_H);
    placed = [];
    if (M.mode === 'clock') drawClock(ctx);
    else if (M.mode === 'linear') drawLinear(ctx);
  }

  function drawClock(ctx) {
    const T = tokens, b = B(), L = b.left, W = b.right - b.left, floor = b.bottom;
    const zc = kit.clamp(z, 0, 2), e1 = kit.ease.inOut(kit.clamp(zc - 1, 0, 1));
    const rows = rowsAt(zc);
    rowsNow = rows;
    const live = mode === 'live';
    const unroll = arriveDay && live && zc < 0.5;
    const uc = unroll ? kit.clamp(reveal - L, 0, W) : W;
    const clipX = live && !arriveDay && reveal < Infinity ? reveal + 3 : Infinity;
    const labelA = live && !arriveDay && !reduced() ? kit.seg(clock - revealAt, 0, 0.3) : 1;
    const ticks = hourTicks();

    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, PLOT_H); ctx.clip(); }
    frame(ctx, T, b, ticks, uc, labelA);

    /* the days: a hairline between rows tall enough to need one, the weeks marked in the month, and row labels */
    const S = daySets();
    ctx.font = kit.labelFont(T); ctx.textAlign = 'right'; ctx.textBaseline = 'middle';
    const sparse = new Set();
    const withItems = S.all.filter((d) => M.byDay.has(d) && rows.get(d).h > 0.3);
    let gapOk = true;
    for (let k = 1; k < withItems.length; k++) if (rows.get(withItems[k]).y - rows.get(withItems[k - 1]).y < 13) { gapOk = false; break; }
    if (gapOk) withItems.forEach((d) => sparse.add(d));
    else S.all.forEach((d, k) => { if (weekdayOf(d) === 0 || (k === 0 && weekdayOf(d) < 5)) sparse.add(d); });
    for (const d of S.all) {
      const r = rows.get(d);
      if (r.h < 0.3) continue;
      if (r.y > b.top + 0.5) {
        const monday = weekdayOf(d) === 0;
        const a = monday ? Math.max(smooth(12, 18, r.h) * 0.9, e1 * 0.9) : smooth(12, 18, r.h) * 0.7;
        if (a > 0.01) { ctx.globalAlpha = a; ctx.fillStyle = T.borderSubtle; ctx.fillRect(L + 1, Math.round(r.y), W, 1); }
      }
      const full = smooth(11, 12.5, r.h) * (1 - smooth(40, 80, r.h));
      const thin = (1 - smooth(10, 11.5, r.h)) * (sparse.has(d) ? 1 : 0) * smooth(2.5, 5, r.h);
      const date = dateOf(d);
      const cy = r.y + r.h / 2;
      if (full > 0.01) { ctx.globalAlpha = full * labelA; ctx.fillStyle = d === focus && zc < 1.5 ? T.ink : T.muted; ctx.fillText(rowLabel(date), L - 7, cy); }
      if (thin > 0.01) { ctx.globalAlpha = thin * labelA; ctx.fillStyle = T.muted; ctx.fillText(shortDate(date), L - 7, cy); }
    }
    ctx.globalAlpha = 1;
    ctx.restore();

    /* the items: a bar for a span and a dot for an instant, folding into dots at their hour on the way to the month */
    const col = T.rgb.s0, bg = T.rgb.page;
    const dimA = hover !== null ? kit.lerp(1, 0.45, dim.x) : 1;
    const labels = [];
    M.items.forEach((it, k) => {
      const r = rows.get(it.day);
      if (!r || r.h < 0.25) return;
      const g = growth(k);
      const nL = lanesByDay.get(it.day) || 1;
      const laneH = Math.min(LANE_MAX, r.h / nL);
      const above = smooth(26, 32, laneH);
      const kf = kit.ease.inOut(kit.clamp((e1 - it.f0) / 0.7, 0, 1));
      /* the lanes stand on the row's floor in a short row; in a tall one (the day) the block sits a little below
         the middle, so a day of two lanes does not leave the plot empty above it */
      const slack = Math.max(0, r.h - nL * laneH) * 0.58 * smooth(40, 90, r.h);
      const laneC = r.y + r.h - slack - (it.lane + 0.5) * laneH + above * 6;
      const yc = kit.lerp(laneC, r.y + r.h / 2, kf);
      const barT = kit.lerp(kit.clamp(laneH * 0.56, 2, 12), 10, above);
      const foldR = kit.clamp(r.h * 0.48, 2, 3.4);
      const x0 = X(it.hs), x1 = itemX1(it);
      /* a row folding away takes its items with it */
      const a = (hover !== null && hover !== k ? dimA : 1) * smooth(0.5, 4, r.h);
      if (unroll && landed[k] === undefined) return;   /* still on the ring, drawn with it below */
      let shape;
      if (it.instant) {
        const rr = kit.lerp(kit.clamp(laneH * 0.3, 2, 4), foldR, kf) * (arriveDay ? 1 : g);
        const y = arriveDay ? kit.lerp(floor - 1.5, yc, g) : yc;
        if (rr <= 0.05) return;
        ctx.globalAlpha = a;
        ctx.fillStyle = kit.rgba(bg); ctx.beginPath(); ctx.arc(x0, y, rr + 1.5, 0, TAU); ctx.fill();
        ctx.fillStyle = kit.rgba(col); ctx.beginPath(); ctx.arc(x0, y, rr, 0, TAU); ctx.fill();
        shape = { k, dot: true, cx: x0, cy: y, r: rr };
      } else {
        const t = arriveDay ? kit.lerp(3, barT, g) : barT;
        const y = arriveDay ? kit.lerp(floor - 1.5, yc, g) : yc;
        const xr = arriveDay ? x1 : x0 + (x1 - x0) * g;
        const l = kit.lerp(x0, x0 - foldR, kf), rgt = kit.lerp(xr, x0 + foldR, kf);
        const tp = kit.lerp(y - t / 2, y - foldR, kf), bt = kit.lerp(y + t / 2, y + foldR, kf);
        const w = rgt - l, hh = bt - tp;
        if (w <= 0.1 || hh <= 0.1) return;
        const rad = Math.min(kit.lerp(Math.min(3, t / 2), foldR, kf), w / 2, hh / 2);
        ctx.globalAlpha = a;
        ctx.fillStyle = kit.rgba(col);
        ctx.beginPath(); ctx.roundRect(l, tp, w, hh, rad); ctx.fill();
        shape = { k, dot: kf > 0.5, cx: x0, cy: y, r: foldR, x0: l, x1: rgt, y0: tp, y1: bt };
        /* a label inside a week's bar wide enough to hold it */
        const inside = (1 - above) * (1 - kf) * smooth(10, 11.5, t) * (arriveDay ? g : 1);
        if (inside > 0.01 && it.label) labels.push({ kind: 'in', it, x: l + 5, y: y + 3.3, room: w - 10, a: inside * a });
      }
      /* a day's label over its bar, cut to the room before the next item in its lane */
      const overA = above * (1 - kf) * (arriveDay ? kit.seg(g, 0.6, 1) : g);
      if (overA > 0.01 && it.label) labels.push({ kind: 'over', it, x: x0 - (it.instant ? 3 : 0), y: (it.instant ? yc : yc - barT / 2) - (it.instant ? 8 : 6), a: overA * a, lane: it.lane, day: it.day });
      placed.push(shape);
    });
    ctx.globalAlpha = 1;

    /* labels, after every bar so none is covered */
    ctx.font = kit.labelFont(T); ctx.textBaseline = 'alphabetic'; ctx.textAlign = 'left';
    for (const lb of labels) {
      ctx.globalAlpha = lb.a * labelA;
      if (lb.kind === 'in') {
        const text = fitText(ctx, lb.it.label, lb.room);
        if (!text || ctx.measureText(lb.it.label).width > lb.room) continue;
        ctx.fillStyle = kit.rgba(bg); ctx.fillText(text, lb.x, lb.y);
      } else {
        const next = M.byDay.get(lb.day).filter((o) => o.lane === lb.lane && X(o.hs) > X(lb.it.hs) + 0.5).map((o) => X(o.hs));
        const edge = next.length ? Math.min(...next) - 8 : width - 4;
        const text = fitText(ctx, lb.it.label, edge - lb.x);
        if (!text) continue;
        ctx.fillStyle = T.ink; ctx.fillText(text, lb.x, lb.y);
      }
    }
    ctx.globalAlpha = 1;

    /* the ring: the rest of the day still wound on it, rolling out with the frame's sweep at its foot */
    if (unroll && uc < W - 0.5) {
      const Rr = kit.clamp(Math.min(W / TAU, L - 4, (floor - b.top) / 2 - 2), 10, 60);
      const cx = L + uc, cyc = floor - Rr;
      const at = (s) => {
        if (s <= uc) return [L + s, floor];
        const ph = (s - uc) / W * TAU;
        return [cx + Rr * Math.sin(ph), cyc + Rr * Math.cos(ph)];
      };
      const remain = (W - uc) / W * TAU;
      ctx.strokeStyle = T.muted; ctx.lineWidth = 1; ctx.globalAlpha = 0.85;
      ctx.beginPath();
      const n = Math.max(8, Math.ceil(remain / TAU * 96));
      for (let j = 0; j <= n; j++) { const ph = remain * j / n; const x = cx + Rr * Math.sin(ph), y = cyc + Rr * Math.cos(ph); if (j) ctx.lineTo(x, y); else ctx.moveTo(x, y); }
      ctx.stroke();
      /* the hours, as ticks inside the ring; each lands as the axis's own */
      ctx.lineWidth = 0.75;
      ctx.beginPath();
      for (let h = Math.ceil(M.lo); h <= M.hi; h++) {
        const s = X(h) - L;
        if (s <= uc) continue;
        const ph = (s - uc) / W * TAU, len = ticks.includes(h) ? 5 : 3;
        ctx.moveTo(cx + Rr * Math.sin(ph), cyc + Rr * Math.cos(ph));
        ctx.lineTo(cx + (Rr - len) * Math.sin(ph), cyc + (Rr - len) * Math.cos(ph));
      }
      ctx.stroke();
      ctx.globalAlpha = 1;
      /* items still on the ring: spans as arcs of it, instants as beads */
      ctx.fillStyle = kit.rgba(col); ctx.strokeStyle = kit.rgba(col); ctx.lineCap = 'round'; ctx.lineWidth = 3;
      M.items.forEach((it, k) => {
        if (landed[k] !== undefined) return;
        if (!rows.get(it.day) || rows.get(it.day).h < 0.25) return;
        const s0 = X(it.hs) - L, s1 = itemX1(it) - L;
        if (it.instant) { const p = at(s0); ctx.beginPath(); ctx.arc(p[0], p[1], 3, 0, TAU); ctx.fill(); return; }
        ctx.beginPath();
        const m = Math.max(2, Math.ceil((s1 - s0) / 3));
        for (let j = 0; j <= m; j++) { const p = at(s0 + (s1 - s0) * j / m); if (j) ctx.lineTo(p[0], p[1]); else ctx.moveTo(p[0], p[1]); }
        ctx.stroke();
      });
    }

    /* the item you rest on: a ring round its dot, or a hairline round its bar */
    if (hover !== null) {
      const s = placed.find((p) => p.k === hover);
      if (s) {
        ctx.strokeStyle = kit.rgba(col, 0.9); ctx.lineWidth = 1;
        ctx.beginPath();
        const grow = s.dot ? 1.5 + 2.5 * ring.x : 1.5 + ring.x;
        if (s.dot) ctx.arc(s.cx, s.cy, s.r + grow, 0, TAU);
        else ctx.roundRect(s.x0 - grow, s.y0 - grow, s.x1 - s.x0 + grow * 2, s.y1 - s.y0 + grow * 2, Math.min(4 + grow, (s.y1 - s.y0) / 2 + grow));
        ctx.stroke();
      }
    }
  }

  /* A result with no time of day, or with an item longer than a day: one time axis from the first start to the
     last end. */
  function drawLinear(ctx) {
    const T = tokens, b = B(), L = b.left, R = b.right, W = R - L;
    const live = mode === 'live';
    const clipX = live && reveal < Infinity ? reveal + 3 : Infinity;
    const labelA = live && !reduced() ? kit.seg(clock - revealAt, 0, 0.3) : 1;
    const count = Math.max(2, Math.floor(W / 90));
    const ticks = Array.from({ length: count }, (_, k) => M.lo + k * (M.span / (count - 1)));
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, PLOT_H); ctx.clip(); }
    for (const t of ticks) { const x = XL(t); if (x - L > 1) kit.dotted(ctx, x, b.top, x, b.bottom, { gap: 5, width: 1.1, color: T.borderSubtle }); }
    ctx.fillStyle = T.borderStrong; ctx.fillRect(L, b.bottom, W, 1);
    ctx.globalAlpha = labelA;
    ctx.font = kit.labelFont(T); ctx.fillStyle = T.muted; ctx.textBaseline = 'alphabetic';
    ticks.forEach((t, k) => {
      ctx.textAlign = k === 0 ? 'left' : k === ticks.length - 1 ? 'right' : 'center';
      const d = new Date(t);
      ctx.fillText(M.span > 2 * DAY_MS ? shortDate(d) : timeOf(d), XL(t), PLOT_H - 7);
    });
    ctx.restore();
    kit.dotAxis(ctx, T, L, b.top, b.bottom);
    const col = T.rgb.s0, bg = T.rgb.page;
    const dimA = hover !== null ? kit.lerp(1, 0.45, dim.x) : 1;
    ctx.font = kit.labelFont(T); ctx.textAlign = 'left';
    M.items.forEach((it, k) => {
      const g = growth(k);
      if (g <= 0) return;
      const top = b.top + it.lane * LINEAR_LANE + 3, a = hover !== null && hover !== k ? dimA : 1;
      const x0 = XL(it.t0);
      ctx.globalAlpha = a;
      if (it.instant) {
        const rr = 4 * g;
        ctx.fillStyle = kit.rgba(bg); ctx.beginPath(); ctx.arc(x0, top + 7, rr + 1.5, 0, TAU); ctx.fill();
        ctx.fillStyle = kit.rgba(col); ctx.beginPath(); ctx.arc(x0, top + 7, rr, 0, TAU); ctx.fill();
        placed.push({ k, dot: true, cx: x0, cy: top + 7, r: 4 });
      } else {
        const w = Math.max(3, XL(it.t1) - x0) * g;
        ctx.fillStyle = kit.rgba(col); ctx.beginPath(); ctx.roundRect(x0, top, w, LINEAR_LANE - 6, Math.min(3, w / 2)); ctx.fill();
        if (it.label && w > ctx.measureText(it.label).width + 12) { ctx.fillStyle = kit.rgba(bg); ctx.fillText(it.label, x0 + 6, top + 10); }
        placed.push({ k, dot: false, cx: x0, cy: top + 7, r: 4, x0, x1: x0 + w, y0: top, y1: top + LINEAR_LANE - 6 });
      }
    });
    ctx.globalAlpha = 1;
    if (hover !== null) {
      const s = placed.find((p) => p.k === hover);
      if (s) {
        ctx.strokeStyle = kit.rgba(col, 0.9); ctx.lineWidth = 1; ctx.beginPath();
        const grow = 1.5 + 2.5 * ring.x;
        if (s.dot) ctx.arc(s.cx, s.cy, s.r + grow, 0, TAU); else ctx.roundRect(s.x0 - grow, s.y0 - grow, s.x1 - s.x0 + grow * 2, s.y1 - s.y0 + grow * 2, 3 + grow);
        ctx.stroke();
      }
    }
  }

  /* ---------- hover and selection ---------- */
  function setHover(k, from) {
    if (k === hover) { hoverFrom = from; return; }
    hover = k; hoverFrom = from;
    if (k !== null) { ring.x = reduced() ? 1 : 0; ring.v = 0; }
    readout();
    loop.wake();
  }
  function itemAt(x, y, slop) {
    let best = null, bd = slop;
    for (const s of placed) {
      let d;
      if (s.dot) d = Math.hypot(x - s.cx, y - s.cy) - s.r;
      else d = Math.hypot(Math.max(s.x0 - x, 0, x - s.x1), Math.max(s.y0 - y, 0, y - s.y1));
      if (d < bd) { bd = d; best = s.k; }
    }
    return best;
  }
  function open(k) {
    const it = M.items[k];
    const ref = it && kit.rowRef(it.row);
    if (ref && typeof opts.onOpenRow === 'function') { opts.onOpenRow(ref, it.label); return true; }
    return false;
  }

  /* ---------- the loop: it runs while the zoom moves, the ring rolls, items grow, or a ring grows on one ---------- */
  function step(dt) {
    clock += dt;
    const still = reduced();
    let moving = false;
    if (zMode === 'gesture') {
      z = level + 0.36 * Math.tanh(acc / 0.36);
      if (performance.now() - lastWheel > 140) release();
      moving = true;
    } else if (zMode === 'spring') {
      if (still) { z = level; zs.x = level; zs.v = 0; }
      else { kit.springTo(zs, level, dt, springD, springB); z = zs.x; }
      if (z === level && zs.v === 0) { zMode = 'idle'; committing = false; } else moving = true;
    }
    if (still) { ring.x = 1; ring.v = 0; dim.x = hover !== null ? 1 : 0; dim.v = 0; }
    else {
      kit.springTo(ring, 1, dt, 0.28, 0.15);
      kit.springTo(dim, hover !== null ? 1 : 0, dt, 0.2, 0);
      if (ring.x !== 1 || dim.x !== (hover !== null ? 1 : 0)) moving = true;
    }
    if (mode === 'live' && !still) {
      if (clock - revealAt < 0.35 || reveal < Infinity) moving = true;
      const marks = arriveDay ? landed : born;
      for (let k = 0; k < marks.length; k++) if (marks[k] !== undefined && clock - marks[k] < 1.2) { moving = true; break; }
    }
    draw();
    return moving;
  }

  /* ---------- pointer: rest to read, press a row to open its day, pinch or a ctrl wheel to zoom ---------- */
  const local = (e) => { const r = canvas.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };
  const touches = new Map();
  let pinch = null, press = null;
  const dist = () => { const p = [...touches.values()]; return Math.hypot(p[0][0] - p[1][0], p[0][1] - p[1][1]); };
  const onDown = (e) => {
    const p = local(e);
    if (e.pointerType === 'touch') {
      touches.set(e.pointerId, p);
      if (touches.size === 2) {
        press = null;
        const q = [...touches.values()], mid = [(q[0][0] + q[1][0]) / 2, (q[0][1] + q[1][1]) / 2];
        if (startGesture(true, mid)) { pinch = { d0: dist(), acc0: acc }; lastWheel = Infinity; loop.wake(); }
        return;
      }
    }
    if (e.button !== 0) return;
    press = { x: p[0], y: p[1], t: performance.now(), touch: e.pointerType === 'touch' };
  };
  const onMove = (e) => {
    const p = local(e);
    if (touches.has(e.pointerId)) {
      touches.set(e.pointerId, p);
      if (touches.size === 2 && pinch && pinch.d0 > 0) {
        acc = kit.clamp(pinch.acc0 - Math.log(dist() / pinch.d0) * 0.9, -1.2, 1.2);
        loop.wake();
        return;
      }
    }
    if (press && Math.hypot(p[0] - press.x, p[1] - press.y) > 6) press = null;
    if (e.pointerType !== 'mouse' || zMode === 'gesture') return;
    const k = itemAt(p[0], p[1], 6);
    const l = Math.round(kit.clamp(z, 0, 2));
    const day = k === null && M.mode === 'clock' && l > 0 ? rowAt(p[1]) : null;
    parts.plot.style.cursor = (M.mode === 'clock' && l > 0 && (k !== null || day !== null)) || (k !== null && kit.rowRef(M.items[k].row) && opts.onOpenRow) ? 'pointer' : '';
    if (day !== hoverDay) { hoverDay = day; if (hover === null) readout(); }
    setHover(k, k === null ? null : 'pointer');
  };
  const onUp = (e) => {
    const p = local(e);
    if (touches.has(e.pointerId)) {
      touches.delete(e.pointerId);
      if (touches.size < 2 && pinch) { pinch = null; if (zMode === 'gesture') lastWheel = 0; loop.wake(); }
    }
    if (!press || e.type !== 'pointerup') { press = null; return; }
    const quick = performance.now() - press.t < 450;
    const wasTouch = press.touch;
    press = null;
    if (!quick) return;
    const k = itemAt(p[0], p[1], wasTouch ? 14 : 6);
    const l = Math.round(kit.clamp(z, 0, 2));
    if (M.mode === 'clock' && l > 0) {
      const d = k !== null ? M.items[k].day : rowAt(p[1]);
      if (d !== null) { setHover(null, null); hoverDay = null; setFocus(d); goTo(l - 1); }
      return;
    }
    if (k !== null && open(k)) return;
    setHover(k, k === null ? null : 'tap');
  };
  const onLeave = () => {
    parts.plot.style.cursor = '';
    if (hoverDay !== null) { hoverDay = null; if (hover === null) readout(); }
    if (hoverFrom === 'pointer') setHover(null, null);
  };
  const onWheel = (e) => {
    if (!(e.ctrlKey || e.metaKey) || M.mode !== 'clock') return;
    e.preventDefault();
    const dy = e.deltaY * (e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? 400 : 1);
    if (!startGesture(dy < 0, local(e))) return;
    /* a trackpad pinch sends many small deltas (lab 9's 0.0028 each); a mouse wheel's notch is one large one,
       and leans far enough on its own to commit a level */
    acc = kit.clamp(acc + (Math.abs(dy) >= 50 ? Math.sign(dy) * 0.5 : dy * 0.0028), -1.2, 1.2);
    lastWheel = performance.now();
    loop.wake();
  };
  parts.plot.addEventListener('pointerdown', onDown);
  parts.plot.addEventListener('pointermove', onMove);
  parts.plot.addEventListener('pointerup', onUp);
  parts.plot.addEventListener('pointercancel', onUp);
  parts.plot.addEventListener('pointerleave', onLeave);
  parts.plot.addEventListener('wheel', onWheel, { passive: false });

  /* ---------- keys: left and right read the items in time order, and the view follows; D, W and M zoom ---------- */
  const stopKeys = kit.keyNav(parts.plot, {
    count: () => M.items.length,
    get: () => hover,
    set: (k, why) => {
      if (why === 'blur') { if (hoverFrom === 'key') setHover(null, null); return; }
      if (k !== null && M.mode === 'clock') {
        const d = M.items[k].day, S = daySets(), l = level;
        const seen = l === 0 ? d === focus : l === 1 ? S.inWeek.has(d) : S.inMonth.has(d);
        if (!seen || l === 0) setFocus(d);
      }
      setHover(k, k === null ? null : 'key');
    },
  });
  const onKey = (e) => {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    if (e.key === 'Enter' && hover !== null) { if (open(hover)) e.preventDefault(); return; }
    const l = { d: 0, w: 1, m: 2 }[e.key.toLowerCase()];
    if (l === undefined || M.mode !== 'clock') return;
    e.preventDefault();
    if (hover !== null && M.items[hover]) setFocus(M.items[hover].day);
    goTo(l);
  };
  parts.plot.addEventListener('keydown', onKey);

  /* ---------- setup and the handle ---------- */
  function placeSeg() {
    seg.hidden = M.mode !== 'clock';
    if (parts.foot) { seg.classList.remove('vk-tl-top'); parts.foot.appendChild(seg); }
    else { seg.classList.add('vk-tl-top'); parts.root.appendChild(seg); if (parts.readout) parts.readout.style.paddingRight = seg.hidden ? '' : '150px'; }
    parts.hint.textContent = M.mode === 'clock' ? HINT_CLOCK : HINT_LINEAR;
  }
  function apply() {
    M = model(out);
    level = M.level; z = level; zs.x = z; zs.v = 0; zMode = 'idle'; committing = false;
    focus = M.focus; sets = null;
    born = []; landed = [];
    hover = null; hoverFrom = null; hoverDay = null;
    computeLanes();
    kit.foot(parts.foot, out, opts);
    placeSeg();
    shownLevel = -2;
    levelShown();
    if (mode === 'live') { markBorn(); rowsWait(reveal < Infinity); }
    draw();
  }
  const stopWidth = kit.observeWidth(parts.plot, (w) => {
    width = w;
    computeLanes();
    if (mode === 'live') markBorn();
    draw();
  });
  const stopTheme = kit.watchTheme(root, () => {
    const t = kit.readTokens(root);
    if (t.signature !== tokens.signature) { tokens = t; draw(); }
  });
  const stopDpr = kit.watchDpr(() => draw());
  const stopMotion = kit.watchReducedMotion(() => { rowsWait(mode === 'live' && reveal < Infinity); loop.wake(); });
  apply();
  if (mode === 'live') {
    revealAt = clock;
    arriveDay = M.mode === 'clock' && level === 0 && !reduced();
    markBorn();
    loop.wake();
  }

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
      parts.plot.removeEventListener('pointerdown', onDown);
      parts.plot.removeEventListener('pointermove', onMove);
      parts.plot.removeEventListener('pointerup', onUp);
      parts.plot.removeEventListener('pointercancel', onUp);
      parts.plot.removeEventListener('pointerleave', onLeave);
      parts.plot.removeEventListener('wheel', onWheel);
      parts.plot.removeEventListener('keydown', onKey);
      root.remove();
    },
  };
}
