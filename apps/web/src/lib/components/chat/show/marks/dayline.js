// @ts-nocheck
// Written in the chart kit's plain JavaScript and drawn on a canvas, like the modules ported from the dot labs, then
// redrawn as the owner's v2 pick. Show.svelte mounts it through ShowMark.svelte, and the day page draws it as "The
// day, hour by hour". Type checking is off because the module is untyped JS.

/* dayline.js: Day line. kind "timeline", mark "dayline".

   One day drawn as a line from midnight to midnight, for a day's stretches where the length of each and the hours
   between them matter: what a day was spent on, a day's stays and the travel between them, a day of recordings.

   Each row is a stretch of the day: when it began, when it ended and its name, and optionally how it was traveled.
   - A hairline track runs across the whole plot. The axis is a true 24 hours, so an hour is the same length
     anywhere on it, and an hour with no row stays bare track.
   - A stretch is a capsule on the track in the accent, as long as its duration, with 2px between it and a
     neighbor. Inside it is a small page-colored dot at each full hour, so a four-hour stretch reads as four hours
     without a scale. A stretch too short to see is drawn 6px long.
   - A stretch with a mode (Flight, Drive) is travel: a thin line in the accent, labelled under the line with its
     mode and its length ("Drive, 25 min"), or its length alone where the two would touch. A travel line that starts
     or ends where nothing else was recorded gets a round end.
   - Above a capsule is its name in the sans. A name that would run into a longer stretch's name is raised a line;
     one that has no room there either is left to the readout.
   - Under the track is a hairline axis labelled every three hours from midnight to midnight, every six when the
     plot is narrow.
   - At rest the readout says where the day went: when you left the place you spent the most of the day in and
     when you came back to it, then the two other places you spent the longest in, as "Out 8:40 AM to 4:50 PM  The
     boatyard 4 h 25 min  The allotment 2 h 30 min". A narrow column keeps fewer places. The recorded total is in
     the figure's label.
   - Rest on a stretch, or tab to the chart and use the left and right arrow keys: the others dim, and the readout
     gives its name, when it began and how long it took. Home and End jump to the ends, and Escape clears it.
   - In the frame the track draws from the left as the frame's sweep passes, and each stretch opens as the sweep
     reaches it. Under reduced motion it is there at once. Nothing runs while nothing moves.

   Times are read on the clock they are written in. Your server writes each time on the owner's clock with its
   offset, so the day drawn is the owner's day on a device in any zone. The day is the first stretch's; a stretch
   that runs past midnight is cut there.

   A day still going: the result may carry `until`, a time written like the rows' own. When it falls on the day
   drawn, the hours after it have not happened and are not counted as nothing recorded.

   Columns, found by name: start, end and label (started_at, ended_at, name, title, place and what work too), and
   an optional mode (or travel). 1 to 60 rows. Stretches are drawn in time order on one line, so one that begins
   before the last ended starts where that one ended.

   Contract: see the top of kit.js. Block: readout 26 + plot 96 + foot 26 = 148px, whatever the day. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'dayline', kinds: ['timeline'], marks: ['dayline'] });

const HEIGHT = 96;
const TRACK_Y = 44.5;
const PAD = Object.freeze({ top: 8, right: 0, bottom: HEIGHT - TRACK_Y, left: 0 });
const MAX_ROWS = 60;
const DAY_MIN = 1440, DAY_MS = 864e5;
const CAP_H = 10, LINE_W = 2, GAP = 2;
const MIN_W = 6;              /* a stretch shorter than this is drawn this long, where it has the room */
const THIN = 1.5;             /* and never thinner than this */
const JOIN = 2.5;             /* a travel line this close to a neighbor runs up to it */
const HOUR_R = 1.3, HOUR_INSET = 3, END_R = 2.5;
/* the rows, top to bottom: a raised name, the names, the track, the travel lengths, the axis and its hours */
const NAME_Y2 = 15, NAME_Y = 30, TRAVEL_Y = 62, AXIS_Y = 72.5, TICK_LABEL_Y = 88;
const NAME_PX = 14;
const TICK_MIN = 56;          /* px between two hour labels, at least, before they go every six hours */
const TAU = Math.PI * 2;
const UNNAMED = 'A stretch without a name';
const HOME = /^(at )?home$/i;
const HINT = 'Use the left and right arrow keys to step through the day.';

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + HEIGHT + (options.foot === false ? 0 : kit.ROWS.foot);
}

/* The plot's rect. Its bottom is the track, so the frame's dot runs where the day will draw. */
export function box(width) {
  return kit.plotBox(width, HEIGHT, PAD);
}

/* ---------- words ---------- */
function formatter(opts) {
  try { return new Intl.DateTimeFormat(undefined, opts); } catch (err) { return null; }
}
const F = {
  time: formatter({ hour: 'numeric', minute: '2-digit' }),
  hour: formatter({ hour: 'numeric' }),
  day: formatter({ weekday: 'long', month: 'long', day: 'numeric' }),
};
/* A minute of the day as a clock time: 516 is 8:36 AM. */
const clockAt = (min) => new Date(2000, 0, 1, 0, Math.round(min));
const timeOf = (min) => (F.time ? F.time.format(clockAt(min)) : kit.formatTime(clockAt(min)));
const hourOf = (h) => (F.hour ? F.hour.format(clockAt(h * 60)) : kit.formatTime(clockAt(h * 60)));
const lengthOf = (min) => kit.formatDuration(min);
const capital = (s) => (s ? s.charAt(0).toUpperCase() + s.slice(1) : s);
/* A name inside a sentence: "The office" reads "the office" after "Away from". */
const inSentence = (s) => s.replace(/^The /, 'the ');

/* A time as its own clock wrote it: the day it names and the minute of that day. An offset is not applied, so
   2026-10-16T08:36:00-06:00 is 8:36 AM on the 16th on any device. A bare date is its midnight. */
const WALL = /^(\d{4})-(\d{2})-(\d{2})(?:[T ](\d{2}):(\d{2})(?::(\d{2}))?)?/;
function wall(v) {
  if (typeof v !== 'string') return null;
  const m = v.trim().match(WALL);
  if (!m) return null;
  const y = Number(m[1]), mo = Number(m[2]), d = Number(m[3]);
  const min = m[4] === undefined ? 0 : Number(m[4]) * 60 + Number(m[5]) + (m[6] ? Number(m[6]) / 60 : 0);
  return { y, mo, d, day: Math.round(Date.UTC(y, mo - 1, d) / DAY_MS), min };
}

/* ---------- the model ---------- */
function model(out) {
  const columns = Array.isArray(out && out.columns) ? out.columns : [];
  const rows = Array.isArray(out && out.rows) ? out.rows : [];
  const find = (names) => names.find((n) => columns.includes(n)) || null;
  const labelK = find(['label', 'name', 'title', 'place', 'what']);
  const t0K = find(['start', 'started_at']), t1K = find(['end', 'ended_at']);
  const modeK = find(['mode', 'travel']);
  let S = [];
  if (t0K) {
    S = rows.slice(0, MAX_ROWS).map((r) => {
      const name = labelK ? r[labelK] : null;
      const mode = modeK && typeof r[modeK] === 'string' && r[modeK].trim() ? capital(r[modeK].trim().slice(0, 24)) : null;
      return { row: r, a: wall(r[t0K]), b: t1K ? wall(r[t1K]) : null, mode,
        label: typeof name === 'string' && name.trim() ? name.trim() : mode || UNNAMED };
    }).filter((s) => s.a);
  }
  S.sort((p, q) => p.a.day - q.a.day || p.a.min - q.a.min);
  const base = S.length ? S[0].a : null;
  const at = (w) => (w.day - base.day) * DAY_MIN + w.min;
  let end = 0;
  S = S.filter((s) => {
    /* the stretch as given, cut to the day: what the readout says */
    s.from = kit.clamp(at(s.a), 0, DAY_MIN);
    s.to = kit.clamp(s.b ? Math.max(at(s.b), at(s.a)) : at(s.a), 0, DAY_MIN);
    if (s.from >= DAY_MIN) return false;
    /* and as drawn on one line, after whatever came before it */
    s.t0 = Math.max(s.from, end);
    s.t1 = Math.max(s.to, s.t0);
    end = s.t1;
    return true;
  });
  const recorded = Math.min(DAY_MIN, Math.round(S.reduce((sum, s) => sum + (s.t1 - s.t0), 0)));
  /* the day so far, when it is still going */
  const now = wall(out && out.until);
  const lived = now && base && now.day === base.day ? kit.clamp(Math.round(now.min), 0, DAY_MIN) : DAY_MIN;
  /* the places, longest first: each name's time and its stretches in order */
  const byName = new Map();
  for (const s of S) {
    if (s.mode) continue;
    const p = byName.get(s.label) || { name: s.label, min: 0, list: [] };
    p.min += s.to - s.from;
    p.list.push(s);
    byName.set(s.label, p);
  }
  const places = [...byName.values()].sort((p, q) => q.min - p.min);
  return { S, base, recorded, bare: Math.max(0, lived - recorded), places };
}

function ariaLabel(M) {
  const day = M.base && F.day ? `, ${F.day.format(new Date(M.base.y, M.base.mo - 1, M.base.d))}` : '';
  if (!M.S.length) return 'One day as a line from midnight to midnight, with nothing to draw.';
  const piece = (s) => {
    const by = s.mode && s.mode.toLowerCase() !== s.label.toLowerCase() ? ` (${s.mode.toLowerCase()})` : '';
    return `${s.label}${by} from ${timeOf(s.from)} for ${lengthOf(s.to - s.from)}`;
  };
  const bare = M.bare > 0 ? `, nothing recorded ${lengthOf(M.bare)}` : '';
  return `One day as a line from midnight to midnight${day}: ${M.S.map(piece).join('; ')}. Recorded ${lengthOf(M.recorded)}${bare}.`;
}

/* The readout at rest, longest first: when you left the day's main place and came back to it, then the two places
   you spent the longest in after it. A main place you never left is written with its time, like the others. */
function restLevels(M) {
  const [main, ...rest] = M.places;
  if (!main) return [[]];
  const figs = (list) => list.map((p) => ({ label: p.name, value: lengthOf(p.min) }));
  if (main.list.length < 2) {
    const list = figs(M.places.slice(0, 3));
    return [list, list.slice(0, 2), list.slice(0, 1)];
  }
  const away = { label: HOME.test(main.name) ? 'Out' : `Away from ${inSentence(main.name)}`, value: `${timeOf(main.list[0].to)} to ${timeOf(main.list[main.list.length - 1].from)}` };
  const others = figs(rest.slice(0, 2));
  return [[away, ...others], [away, ...others.slice(0, 1)], [away]];
}

/* ---------- the component ---------- */
export function mount(el, output, options = {}) {
  kit.ensureStyles();
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-dayline');
  el.appendChild(root);
  const parts = kit.block(root, { plotHeight: HEIGHT, readout: true, foot: opts.foot !== false, hint: HINT });
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  parts.plot.appendChild(canvas);
  const measure = document.createElement('canvas').getContext('2d');

  let out = output || {};
  let M = model(out);
  let width = 0;
  let G = null;
  let tokens = kit.readTokens(root);
  let hover = null, hoverFrom = null;    /* the index of a stretch */
  const dim = { x: 0, v: 0 };
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let clock = 0;
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);

  /* ---------- layout: each stretch's place on the track, then the words ---------- */
  function layout() {
    G = null;
    if (!width) return;
    const W = width, S = M.S;
    const X = (t) => (t / DAY_MIN) * W;
    for (const s of S) { s.tx0 = X(s.t0); s.tx1 = X(s.t1); s.cx = (s.tx0 + s.tx1) / 2; }
    /* capsules: 1px in from each end of its time, so two that meet leave 2px between them. A short one grows to
       MIN_W, and no further than halfway to a neighbor. */
    S.forEach((s, k) => {
      if (s.mode) return;
      const prev = S[k - 1], next = S[k + 1];
      const lo = prev ? (prev.tx1 + s.tx0) / 2 + GAP / 2 : 0, hi = next ? (s.tx1 + next.tx0) / 2 - GAP / 2 : W;
      s.x0 = Math.max(lo, Math.min(s.tx0 + GAP / 2, s.cx - MIN_W / 2));
      s.x1 = Math.min(hi, Math.max(s.tx1 - GAP / 2, s.cx + MIN_W / 2));
      if (s.x1 - s.x0 < THIN) { s.x0 = s.cx - THIN / 2; s.x1 = s.cx + THIN / 2; }
      s.hours = [];
      for (let hr = 1; hr < 24; hr++) {
        const hx = X(hr * 60);
        if (hx >= s.x0 + HOUR_INSET && hx <= s.x1 - HOUR_INSET) s.hours.push(hx);
      }
    });
    /* travel lines: up to the capsule either side, 2px short of another line, and a round end where nothing meets it */
    S.forEach((s, k) => {
      if (!s.mode) return;
      const prev = S[k - 1], next = S[k + 1];
      s.joinL = !!prev && s.tx0 - prev.tx1 < JOIN;
      s.joinR = !!next && next.tx0 - s.tx1 < JOIN;
      s.x0 = s.joinL ? (prev.mode ? s.tx0 + GAP : prev.x1) : s.tx0;
      s.x1 = s.joinR ? (next.mode ? s.tx1 - GAP : next.x0) : s.tx1;
      if (s.x1 - s.x0 < LINE_W) { s.x0 = s.cx - LINE_W / 2; s.x1 = s.cx + LINE_W / 2; }
    });
    /* the hours on the axis: every third, or every sixth where three hours are narrower than a label needs */
    const every = (3 * W) / 24 >= TICK_MIN ? 3 : 6;
    const ticks = [];
    for (let hr = 0; hr <= 24; hr += every) ticks.push({ x: X(hr * 60), text: hourOf(hr) });
    G = { W, S, names: [], travel: [], ticks };
    placeLabels();
    if (mode === 'live') markBorn();
  }

  function textW(text, font) { measure.font = font; return measure.measureText(text).width; }
  const clashes = (it, list, gap) => list.some((q) => it.x0 < q.x1 + gap && it.x1 > q.x0 - gap);
  function placeLabels() {
    const { W, S } = G, T = tokens;
    /* names over the capsules, centered, the longer stretch first. One that would leave the plot lines up with its
       capsule's end; one that touches a longer stretch's name is raised a line, and dropped when that is taken. */
    const sans = `${NAME_PX}px ${T.sans}`;
    const items = [];
    S.forEach((s, k) => {
      if (s.mode) return;
      const w = textW(s.label, sans);
      if (w > W) return;
      let x0 = s.cx - w / 2;
      if (x0 + w > W) x0 = Math.min(W, s.x1) - w;
      if (x0 < 0) x0 = Math.max(0, Math.min(s.x0, W - w));
      items.push({ k, text: s.label, font: sans, x0, x1: x0 + w, rank: s.t1 - s.t0 });
    });
    const low = [], high = [];
    for (const it of items.sort((p, q) => q.rank - p.rank)) {
      if (!clashes(it, low, 10)) { it.y = NAME_Y; low.push(it); }
      else if (!clashes(it, high, 10)) { it.y = NAME_Y2; high.push(it); }
    }
    G.names = [...low, ...high];
    /* each travel line's mode and length under it, centered, the longer stretch first; its length alone where the
       two would touch a label already placed */
    const small = kit.labelFont(T);
    const travel = [];
    S.map((s, k) => ({ s, k })).filter(({ s }) => s.mode).sort((p, q) => (q.s.t1 - q.s.t0) - (p.s.t1 - p.s.t0)).forEach(({ s, k }) => {
      const length = lengthOf(s.to - s.from);
      const by = s.mode.toLowerCase() === 'travel' ? '' : `${s.mode}, `;
      for (const text of [`${by}${length}`, length]) {
        const w = textW(text, small);
        const x0 = kit.clamp(s.cx - w / 2, 0, Math.max(0, W - w));
        const it = { k, text, font: small, x0, x1: x0 + w, y: TRAVEL_Y };
        if (!clashes(it, travel, 8)) { travel.push(it); break; }
      }
    });
    G.travel = travel;
  }

  /* ---------- drawing ---------- */
  const still = () => mode === 'none' || reduced();
  function grow(s) {
    if (still()) return 1;
    if (s.born === undefined) return 0;
    return kit.clamp(kit.stepSpring(clock - s.born, 0.42, 0.22), 0, 1.2);
  }
  function fade(s) {
    if (still()) return 1;
    if (s.born === undefined) return 0;
    return kit.seg(clock - s.born, 0.12, 0.42);
  }
  /* a bar with round ends; one narrower than it is tall keeps its width and rounds to that */
  function capsule(ctx, x0, x1, y, h) {
    const w = Math.max(0, x1 - x0), r = Math.min(h / 2, w / 2), t = y - h / 2, b = y + h / 2;
    ctx.beginPath();
    ctx.moveTo(x0 + r, t);
    ctx.lineTo(x1 - r, t);
    ctx.arcTo(x1, t, x1, t + r, r);
    ctx.lineTo(x1, b - r);
    ctx.arcTo(x1, b, x1 - r, b, r);
    ctx.lineTo(x0 + r, b);
    ctx.arcTo(x0, b, x0, b - r, r);
    ctx.lineTo(x0, t + r);
    ctx.arcTo(x0, t, x0 + r, t, r);
    ctx.closePath();
  }

  function draw() {
    if (!width) return;
    const ctx = kit.fitCanvas(canvas, width, HEIGHT);
    if (!G) return;
    const T = tokens, { W, S } = G;
    const live = mode === 'live' && !reduced();
    const head = live && reveal < Infinity ? reveal : Infinity;
    const col = T.rgb.s0;
    const dimA = kit.lerp(1, 0.4, dim.x);
    const alpha = (k) => (hover === null || hover === k ? 1 : dimA);

    /* the track and the axis, drawn as far as the frame's sweep has come, and the hours it has passed */
    const reach = Math.min(W, head);
    ctx.save();
    ctx.lineWidth = 1;
    if (reach > 0) {
      ctx.strokeStyle = T.border;
      ctx.beginPath(); ctx.moveTo(0, TRACK_Y); ctx.lineTo(reach, TRACK_Y); ctx.stroke();
      ctx.strokeStyle = T.borderStrong;
      ctx.beginPath(); ctx.moveTo(0, AXIS_Y); ctx.lineTo(reach, AXIS_Y); ctx.stroke();
    }
    ctx.font = kit.labelFont(T);
    ctx.fillStyle = T.muted;
    ctx.textBaseline = 'alphabetic';
    G.ticks.forEach((tk, i) => {
      if (tk.x > head) return;
      ctx.textAlign = i === 0 ? 'left' : i === G.ticks.length - 1 ? 'right' : 'center';
      ctx.fillText(tk.text, tk.x, TICK_LABEL_Y);
    });
    ctx.restore();

    /* travel, under the capsules it runs up to */
    S.forEach((s, k) => {
      if (!s.mode) return;
      const x1 = Math.min(s.x1, head);
      if (x1 <= s.x0 && head < Infinity) return;
      ctx.save();
      ctx.globalAlpha = alpha(k);
      ctx.strokeStyle = kit.rgba(col);
      ctx.fillStyle = kit.rgba(col);
      ctx.lineWidth = LINE_W;
      ctx.lineCap = 'round';
      ctx.beginPath(); ctx.moveTo(s.x0, TRACK_Y); ctx.lineTo(Math.max(s.x0, x1), TRACK_Y); ctx.stroke();
      if (!s.joinL) { ctx.beginPath(); ctx.arc(s.x0, TRACK_Y, END_R, 0, TAU); ctx.fill(); }
      if (!s.joinR && s.x1 <= head) { ctx.beginPath(); ctx.arc(s.x1, TRACK_Y, END_R, 0, TAU); ctx.fill(); }
      ctx.restore();
    });

    /* the capsules and the hours inside them */
    S.forEach((s, k) => {
      if (s.mode) return;
      const g = grow(s);
      if (g <= 0) return;
      ctx.save();
      const hw = ((s.x1 - s.x0) / 2) * Math.min(1, g), mid = (s.x0 + s.x1) / 2;
      capsule(ctx, mid - hw, mid + hw, TRACK_Y, CAP_H * g);
      /* a dimmed capsule sits on the page's paint, so the track does not show through it */
      if (alpha(k) < 1) { ctx.fillStyle = T.page; ctx.fill(); }
      ctx.globalAlpha = alpha(k);
      ctx.fillStyle = kit.rgba(col);
      ctx.fill();
      if (g >= 0.9 && s.hours.length) {
        ctx.globalAlpha = alpha(k) * kit.clamp((g - 0.9) * 10, 0, 1);
        ctx.fillStyle = T.page;
        ctx.beginPath();
        for (const x of s.hours) { ctx.moveTo(x + HOUR_R, TRACK_Y); ctx.arc(x, TRACK_Y, HOUR_R, 0, TAU); }
        ctx.fill();
      }
      ctx.restore();
    });

    /* the words: names above, travel lengths below in the accent */
    ctx.save();
    ctx.textAlign = 'left';
    ctx.textBaseline = 'alphabetic';
    const words = (list, color) => {
      for (const it of list) {
        const a = fade(S[it.k]) * alpha(it.k);
        if (a <= 0) continue;
        ctx.globalAlpha = a;
        ctx.font = it.font;
        ctx.fillStyle = color;
        ctx.fillText(it.text, it.x0, it.y);
      }
    };
    words(G.names, T.ink);
    words(G.travel, T.s0);
    ctx.restore();
  }

  /* ---------- the readout ---------- */
  function readout() {
    if (!parts.readout) return;
    if (!M.S.length) { kit.setReadout(parts.readout, []); return; }
    if (hover === null) { kit.fitReadout(parts.readout, restLevels(M)); return; }
    const s = M.S[hover];
    const by = s.mode && s.mode.toLowerCase() !== s.label.toLowerCase() ? `${s.mode}, ` : '';
    kit.fitReadout(parts.readout, [[{ when: s.label }, { label: `${by}${timeOf(s.from)}`, value: lengthOf(s.to - s.from) }]]);
  }

  function setHover(k, from) {
    if (k === hover) { hoverFrom = from; return; }
    hover = k; hoverFrom = from;
    readout();
    loop.wake();
  }

  /* ---------- the loop: runs only while the track draws, stretches open or the others dim ---------- */
  function step(dt) {
    clock += dt;
    let moving = false;
    const target = hover !== null ? 1 : 0;
    if (reduced()) { dim.x = target; dim.v = 0; }
    else {
      kit.springTo(dim, target, dt, 0.2, 0);
      moving = dim.x !== target;
    }
    if (mode === 'live' && !reduced()) {
      if (reveal < Infinity) moving = true;
      for (const s of M.S) if (s.born === undefined || clock - s.born < 1.1) { moving = true; break; }
    }
    draw();
    return moving;
  }

  /* ---------- the reveal the frame drives ---------- */
  function markBorn() {
    if (!G) return;
    for (const s of M.S) if (s.born === undefined && (reveal === Infinity || s.x0 <= reveal)) s.born = clock;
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
    if (mode === 'none') mode = 'live';
    reveal = x;
    markBorn();
    rowsWait(reveal < Infinity);
    loop.wake();
  }

  /* ---------- pointer and keys ---------- */
  /* the stretch under the pointer, which reaches 4px past its ends, or none over bare track */
  function nearest(px) {
    let best = null, bestD = Infinity;
    G.S.forEach((s, k) => {
      if (px < s.x0 - 4 || px > s.x1 + 4) return;
      const d = Math.abs(px - (s.x0 + s.x1) / 2) - (s.x1 - s.x0) / 2;
      if (d < bestD) { bestD = d; best = k; }
    });
    return best;
  }
  const pick = (e) => nearest(e.clientX - canvas.getBoundingClientRect().left);
  const ready = () => !!G && (mode === 'none' || reveal === Infinity);
  const onMove = (e) => {
    if (!ready()) return;
    if (e.pointerType === 'touch' && !e.buttons) return;
    const k = pick(e);
    setHover(k, k === null ? null : e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onDown = (e) => {
    if (!ready()) return;
    const k = pick(e);
    if (k === null || (e.pointerType === 'touch' && hoverFrom === 'touch' && hover === k)) { setHover(null, null); return; }
    setHover(k, e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onLeave = () => { if (hoverFrom === 'pointer') setHover(null, null); };
  parts.plot.addEventListener('pointermove', onMove);
  parts.plot.addEventListener('pointerdown', onDown);
  parts.plot.addEventListener('pointerleave', onLeave);
  const stopKeys = kit.keyNav(parts.plot, {
    count: () => (ready() ? M.S.length : 0),
    get: () => hover,
    set: (k, why) => {
      if (why === 'blur') { if (hoverFrom === 'key' || hoverFrom === 'touch') setHover(null, null); return; }
      setHover(k, k === null ? null : 'key');
    },
    page: 4,
  });

  /* ---------- setup and the handle ---------- */
  function apply() {
    M = model(out);
    hover = null; hoverFrom = null;
    layout();
    kit.setLabel(parts.plot, ariaLabel(M));
    readout();
    kit.foot(parts.foot, out, opts);
    if (mode === 'live') { rowsWait(reveal < Infinity); loop.wake(); }
    draw();
  }
  const stopWidth = kit.observeWidth(parts.plot, (w) => {
    width = w;
    layout();
    readout();
    draw();
    if (mode === 'live') loop.wake();
  });
  const stopTheme = kit.watchTheme(root, () => {
    const t = kit.readTokens(root);
    if (t.signature !== tokens.signature) { tokens = t; layout(); draw(); }
  });
  const stopDpr = kit.watchDpr(() => draw());
  const stopMotion = kit.watchReducedMotion(() => { rowsWait(mode === 'live' && reveal < Infinity); loop.wake(); });
  /* the names are measured in the sans, so they are placed again once the page's fonts arrive */
  const fonts = typeof document !== 'undefined' && document.fonts && document.fonts.addEventListener ? document.fonts : null;
  const onFonts = () => { layout(); draw(); };
  if (fonts) fonts.addEventListener('loadingdone', onFonts);
  apply();
  if (mode === 'live') loop.wake();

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
      if (fonts) fonts.removeEventListener('loadingdone', onFonts);
      parts.plot.removeEventListener('pointermove', onMove);
      parts.plot.removeEventListener('pointerdown', onDown);
      parts.plot.removeEventListener('pointerleave', onLeave);
      root.remove();
    },
  };
}
