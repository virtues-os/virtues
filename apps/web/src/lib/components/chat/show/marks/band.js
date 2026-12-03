// @ts-nocheck
// Ported from the dot labs chart kit (charts/band.js in the design folder), then redrawn as the owner's v4 pick.
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* band.js: a diurnal profile. How often something is true at each hour of the day, for weekdays and for weekends:
   being at a place, being active, being online. The words come from how often, never from what the thing is; the
   title names it.

   mark "diurnal".
   - Three columns, found by name: `hour` (0 to 23, a whole number), `days` (weekdays or weekends) and `share`
     (0 to 1: of the days of that kind in the window, the part on which it was true at some point in that hour).
     Up to 48 rows; an hour the query leaves out is 0.
   - Two rows of 24 dots, weekdays above and weekends below, one dot for each hour. A dot's size follows its hour's
     share, so the busy hours read as a cluster; an hour with no share is a pinprick of the strong border color.
     Dots only: no glow and no bars.
   - Each row's peak is written over it, as "84% of weekdays at 7 PM", or "45% of weekends at 9 and 10 AM" when two
     hours tie. The hours are labelled 12 AM, 6 AM, 12 PM, 6 PM and 11 PM under the rows.
   - At rest the readout names each row's busy stretch in words, as "Weekday evenings 6 to 9 PM · weekend
     mornings 8 AM to noon". A stretch is the run of hours around the row's peak whose share is at least half the
     peak; it is named for the part of the day its middle falls in (morning from 5 AM, afternoon from noon,
     evening from 5 PM, night from 9 PM), and a stretch of nine hours or more is named by its hours alone.
   - Rest on an hour, or tab to the rows and use the arrow keys (left and right move the hour, up and down change
     the row), to read it: a ring grows around the dot and the readout says "Weekdays at 7 PM  84% of days".
   Block: readout 26 + plot 154 + foot 26 = 206px.

   Contract: see the top of kit.js. The frame runs its dot along box.bottom, under the weekend row, and each dot
   grows as the frame's sweep passes it. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'band', kinds: ['chart'], marks: ['diurnal'] });

const HEIGHT = 154;
const PAD = Object.freeze({ top: 8, right: 40, bottom: 20, left: 60 });
const ROW_Y = Object.freeze([46, 114]);  /* the two rows' centers */
const PEAK_DY = 26;                      /* a row's peak is written this far above its center */
const R_MAX = 11.1, R_FILL = 0.49;       /* the largest dot, and at most this share of an hour's width */
const R_LEAST = 0.2;                     /* the smallest dot with any share, as a part of the largest */
const PIN = 1.4;                         /* an hour with no share */
const RING_GAP = 3;                      /* between the dot you rest on and its ring */
const STRETCH = 0.5;                     /* a busy stretch holds at least this part of its row's peak */
const LONG = 9;                          /* a stretch this many hours or longer is named by its hours alone */
const AXIS_HOURS = Object.freeze([0, 6, 12, 18, 23]);
const ROWS = Object.freeze(['weekdays', 'weekends']);
const ROW_ONE = Object.freeze(['weekday', 'weekend']);
const TAU = Math.PI * 2;

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + HEIGHT + (options.foot === false ? 0 : kit.ROWS.foot);
}

export function box(width) {
  return kit.plotBox(width, HEIGHT, PAD);
}

/* ---------- words ---------- */

const cap = (s) => s.charAt(0).toUpperCase() + s.slice(1);
const half = (h) => (h % 24 < 12 ? 'AM' : 'PM');
const clock = (h) => `${h % 12 || 12}`;
/* An hour in a sentence: 7 PM, noon, midnight. */
const hourWord = (h) => (h % 24 === 0 ? 'midnight' : h % 24 === 12 ? 'noon' : `${clock(h)} ${half(h)}`);
/* An hour on the axis: 12 AM, 6 AM, 12 PM. */
const axisWord = (h) => `${clock(h)} ${half(h)}`;
const plainHour = (h) => h % 12 !== 0;
/* From the start of hour a to the start of hour b, as "6 to 9 PM", "8 AM to noon" or, past midnight, "9 PM to
   1 AM". b may run past 24. */
function rangeWords(a, b) {
  if (plainHour(a) && plainHour(b) && half(a) === half(b) && b < 24) return `${clock(a)} to ${clock(b)} ${half(b)}`;
  return `${hourWord(a)} to ${hourWord(b)}`;
}
/* Two hours side by side, as "9 and 10 AM" or "11 AM and noon". */
function pairWords(a, b) {
  if (plainHour(a) && plainHour(b) && half(a) === half(b)) return `${clock(a)} and ${clock(b)} ${half(b)}`;
  return `${hourWord(a)} and ${hourWord(b)}`;
}
/* The runs of consecutive hours in a sorted list, as [first, last]. A run through midnight is one run, its last
   hour past 23. */
function runsOf(hours) {
  const runs = [];
  for (const h of hours) {
    const last = runs[runs.length - 1];
    if (last && h === last[1] + 1) last[1] = h; else runs.push([h, h]);
  }
  if (runs.length > 1 && runs[0][0] === 0 && runs[runs.length - 1][1] === 23) {
    const first = runs.shift();
    runs[runs.length - 1][1] = first[1] + 24;
  }
  return runs;
}
/* The part of a run drawn as one cluster: a run through midnight is drawn at both ends, so its longer end. */
function cluster([a, b]) {
  if (b <= 23) return [a, b];
  return b - 24 > 23 - a ? [0, b - 24] : [a, 23];
}
/* When a row peaks: "at 7 PM", "at 9 and 10 AM", "from 9 AM to noon", or "at 9 AM and 6 PM". */
function peakWords(hours) {
  const runs = runsOf(hours);
  const one = ([a, b]) => (a === b ? `at ${hourWord(a)}` : b === a + 1 ? `at ${pairWords(a, b)}` : `from ${rangeWords(a, b + 1)}`);
  const [p0, p1] = runs.map(one);
  if (runs.length === 1) return p0;
  const both = p0.startsWith('at ') && p1.startsWith('at ') ? `${p0} and ${p1.slice(3)}` : `${p0} and ${p1}`;
  return runs.length === 2 ? both : `${p0}, ${p1.startsWith('at ') ? p1.slice(3) : p1} and at other hours`;
}
const pctText = (s) => (s > 0 && s < 0.005 ? '<1%' : `${Math.round(s * 100)}%`);
const partOfDay = (mid) => (mid >= 5 && mid < 12 ? 'morning' : mid >= 12 && mid < 17 ? 'afternoon' : mid >= 17 && mid < 21 ? 'evening' : 'night');

/* ---------- the model ---------- */

function groupOf(v) {
  if (typeof v !== 'string') return -1;
  const s = v.trim().toLowerCase();
  if (s === 'weekdays' || s === 'weekday') return 0;
  if (s === 'weekends' || s === 'weekend') return 1;
  return -1;
}

/* A row's peak (its share and the hours that reach it) and its busy stretch around the first of them, [a, b),
   which may run through midnight: an evening stretch into the small hours is one stretch, b past 24. */
function summary(row) {
  let peak = 0;
  for (let h = 0; h < 24; h++) peak = Math.max(peak, row[h]);
  if (!(peak > 0)) return null;
  const hours = [];
  for (let h = 0; h < 24; h++) if (Math.abs(row[h] - peak) < 1e-9) hours.push(h);
  const min = peak * STRETCH;
  let a = hours[0], b = hours[0], len = 1;
  while (len < 24 && row[(a + 23) % 24] >= min) { a -= 1; len += 1; }
  while (len < 24 && row[(b + 1) % 24] >= min) { b += 1; len += 1; }
  const start = (a + 24) % 24;
  return { peak, hours, stretch: [start, start + len] };
}

function model(out) {
  const columns = Array.isArray(out && out.columns) ? out.columns : [];
  const rows = Array.isArray(out && out.rows) ? out.rows : [];
  const named = (want, at) => columns.find((c) => typeof c === 'string' && c.trim().toLowerCase() === want) || columns[at];
  const hourCol = named('hour', 0), daysCol = named('days', 1), shareCol = named('share', 2);
  const grid = [new Float32Array(24), new Float32Array(24)];
  let count = 0;
  for (const r of rows) {
    if (!r || typeof r !== 'object') continue;
    const h = Number(r[hourCol]), g = groupOf(r[daysCol]), s = Number(r[shareCol]);
    if (!Number.isInteger(h) || h < 0 || h > 23 || g < 0 || r[shareCol] === null || !Number.isFinite(s)) continue;
    grid[g][h] = kit.clamp(s, 0, 1);
    count += 1;
  }
  return { grid, count, sums: grid.map(summary), title: out && typeof out.title === 'string' ? out.title.trim() : '' };
}

/* A row's busy stretch for the readout: its name ("Weekday evenings") and its hours ("6 to 9 PM"). */
function stretchWords(sum, g, plain) {
  const [a, b] = sum.stretch;
  if (b - a >= 24) return { name: ROWS[g], when: 'all day' };
  if (plain || b - a >= LONG) return { name: ROWS[g], when: rangeWords(a, b) };
  return { name: `${ROW_ONE[g]} ${partOfDay(((a + b) / 2) % 24)}s`, when: rangeWords(a, b) };
}
const peakText = (sum, g) => `${pctText(sum.peak)} of ${ROWS[g]} ${peakWords(sum.hours)}`;

function ariaLabel(M) {
  if (!M.count) return 'Diurnal profile by hour of the day, with no rows';
  const parts = M.sums.map((sum, g) => {
    if (!sum) return `${cap(ROWS[g])}: none`;
    const w = stretchWords(sum, g, true);
    return `${cap(ROWS[g])}: busiest ${w.when}, ${peakText(sum, g)}`;
  });
  return `${M.title ? `${M.title.replace(/[.\s]+$/, '')}. ` : ''}Two rows of dots, one for each hour of the day, sized by the share of days: weekdays above, weekends below. ${parts.join('. ')}.`;
}

/* ---------- the component ---------- */

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-band');
  el.appendChild(root);
  const parts = kit.block(root, {
    plotHeight: HEIGHT, readout: true, foot: opts.foot !== false,
    hint: 'Use the left and right arrow keys to read each hour, and up and down to change between weekdays and weekends.',
  });
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  parts.plot.appendChild(canvas);

  let out = output || {};
  let M = model(out);
  let width = 0;
  let tokens = kit.readTokens(root);
  let hover = null;                                  /* { g, h } */
  let hoverFrom = null;
  const ring = { x: 1, v: 0 };
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let clockT = 0, revealAt = 0;
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);

  const geo = () => {
    const b = box(width);
    return { L: b.left, R: b.right, bottom: b.bottom, pitch: Math.max(1, b.right - b.left) / 24 };
  };
  const xOfHour = (h) => { const G = geo(); return G.L + (h + 0.5) * G.pitch; };
  /* A dot's radius: area grows with the share, from a fifth of the largest dot for the least share. */
  function radius(s) {
    if (!(s > 0)) return PIN;
    const big = Math.min(R_MAX, geo().pitch * R_FILL);
    return big * R_LEAST + big * (1 - R_LEAST) * Math.sqrt(s);
  }

  /* ---------- drawing ---------- */
  function draw() {
    if (!width) return;
    const ctx = kit.fitCanvas(canvas, width, HEIGHT);
    const T = tokens, G = geo();
    const live = mode === 'live';
    const rx = live ? reveal : Infinity;
    const labelA = live && !reduced() ? kit.seg(clockT - revealAt, 0, 0.3) : 1;
    const grown = (x) => (rx === Infinity ? 1 : kit.ease.out(kit.seg(rx - x, 0, 22)));

    /* the row names */
    ctx.save();
    ctx.globalAlpha = labelA;
    ctx.font = kit.labelFont(T); ctx.textAlign = 'left'; ctx.textBaseline = 'middle';
    ROWS.forEach((w, g) => {
      ctx.fillStyle = hover && hover.g === g ? T.ink : T.muted;
      ctx.fillText(cap(w), 0, ROW_Y[g]);
    });
    ctx.restore();

    /* the dots: one for each hour, sized by its share; a pinprick where there is none */
    const pins = new Path2D(), full = new Path2D();
    for (let g = 0; g < 2; g++) {
      const row = M.grid[g], y = ROW_Y[g];
      for (let h = 0; h < 24; h++) {
        const x = xOfHour(h), k = grown(x);
        if (k <= 0) continue;
        const s = row[h], r = radius(s) * k;
        const path = s > 0 ? full : pins;
        path.moveTo(x + r, y); path.arc(x, y, r, 0, TAU);
      }
    }
    ctx.fillStyle = T.borderStrong; ctx.fill(pins);
    ctx.fillStyle = T.s0; ctx.fill(full);

    /* each row's peak, written over it once the sweep has passed */
    ctx.save();
    ctx.font = kit.labelFont(T); ctx.fillStyle = T.ink; ctx.textAlign = 'left'; ctx.textBaseline = 'alphabetic';
    M.sums.forEach((sum, g) => {
      if (!sum) return;
      const run = cluster(runsOf(sum.hours)[0]);
      const text = peakText(sum, g), w = ctx.measureText(text).width;
      const cx = (xOfHour(run[0]) + xOfHour(run[1])) / 2;
      const a = labelA * (rx === Infinity ? 1 : kit.seg(rx - cx, 0, 24));
      if (a <= 0) return;
      ctx.globalAlpha = a;
      ctx.fillText(text, kit.clamp(cx - w / 2, 0, Math.max(0, width - w - 1)), ROW_Y[g] - PEAK_DY);
    });
    ctx.restore();

    /* the hours */
    ctx.save();
    ctx.globalAlpha = labelA;
    ctx.font = kit.labelFont(T); ctx.fillStyle = T.muted; ctx.textAlign = 'center'; ctx.textBaseline = 'alphabetic';
    for (const h of AXIS_HOURS) {
      const text = axisWord(h), w = ctx.measureText(text).width;
      ctx.fillText(text, kit.clamp(xOfHour(h), w / 2 + 1, width - w / 2 - 1), HEIGHT - 6);
    }
    ctx.restore();

    /* the hour you read: a ring around its dot */
    if (hover) {
      const x = xOfHour(hover.h), y = ROW_Y[hover.g];
      const r = radius(M.grid[hover.g][hover.h]) + RING_GAP * ring.x;
      ctx.save();
      ctx.strokeStyle = kit.rgba(T.rgb.ink, T.rgb.ink[3] * 0.6); ctx.lineWidth = 1;
      ctx.beginPath(); ctx.arc(x, y, r + 1, 0, TAU); ctx.stroke();
      ctx.restore();
    }
  }

  /* ---------- the readout ---------- */
  function readout() {
    const node = parts.readout;
    if (!node) return;
    if (!hover) {
      if (!M.count) { kit.setReadout(node, []); return; }
      if (!M.sums[0] && !M.sums[1]) { kit.setReadout(node, [{ label: 'No hours in these rows' }]); return; }
      const sentence = (plain) => kit.sentence(M.sums.flatMap((sum, g) => {
        const sep = g ? ' · ' : '';
        if (!sum) return [`${sep}${g ? 'not' : 'Not'} on ${ROWS[g]}`];
        const w = stretchWords(sum, g, plain);
        return [`${sep}${g ? w.name : cap(w.name)} `, { b: w.when }];
      }));
      kit.fitReadout(node, [[sentence(false)], [sentence(true)]]);
      return;
    }
    const s = M.grid[hover.g][hover.h];
    kit.setReadout(node, [{ when: `${cap(ROWS[hover.g])} at ${hourWord(hover.h)}` }, kit.sentence([{ b: pctText(s) }, ' of days'])]);
  }
  function setHover(next, from) {
    const same = (a, b) => (a === null && b === null) || (a && b && a.g === b.g && a.h === b.h);
    hoverFrom = from;
    if (same(next, hover)) return;
    hover = next;
    if (next) { ring.x = reduced() ? 1 : 0; ring.v = 0; }
    readout();
    loop.wake();
  }
  const peakHour = (g) => (M.sums[g] ? M.sums[g].hours[0] : 12);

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
    if (mode === 'none') { mode = 'live'; revealAt = clockT; }
    reveal = reduced() ? Infinity : x;
    rowsWait(reveal < Infinity);
    loop.wake();
  }
  function step(dt) {
    clockT += dt;
    let moving = false;
    if (reduced()) { ring.x = 1; ring.v = 0; }
    else { kit.springTo(ring, 1, dt, 0.28, 0.15); moving = ring.x !== 1; }
    if (mode === 'live' && !reduced() && clockT - revealAt < 0.35) moving = true;
    draw();
    return moving;
  }

  /* ---------- pointer and keys ---------- */
  function pick(px, py) {
    const G = geo();
    if (py < 0 || py > G.bottom + 10 || px > G.R + 6 || px < 0) return null;
    const g = py < (ROW_Y[0] + ROW_Y[1]) / 2 ? 0 : 1;
    if (px < G.L) return { g, h: peakHour(g) };
    return { g, h: kit.clamp(Math.floor((px - G.L) / G.pitch), 0, 23) };
  }
  const onMove = (e) => {
    if (!width || !M.count) return;
    const r = canvas.getBoundingClientRect();
    const hit = pick(e.clientX - r.left, e.clientY - r.top);
    if (!hit) { if (hoverFrom === 'pointer') setHover(null, null); return; }
    setHover(hit, 'pointer');
  };
  const onLeave = () => { if (hoverFrom === 'pointer') setHover(null, null); };
  parts.plot.addEventListener('pointermove', onMove);
  parts.plot.addEventListener('pointerdown', onMove);
  parts.plot.addEventListener('pointerleave', onLeave);
  const onKey = (e) => {
    if (e.altKey || e.ctrlKey || e.metaKey || !M.count) return;
    let next = hover ? { ...hover } : null;
    const start = () => {
      /* the first key lands on the hour each row most often holds, the higher of the two */
      const peak = (g) => (M.sums[g] ? M.sums[g].peak : 0);
      const g = peak(1) > peak(0) ? 1 : 0;
      return { g, h: peakHour(g) };
    };
    switch (e.key) {
      case 'ArrowLeft': next = next ? { ...next, h: Math.max(0, next.h - 1) } : start(); break;
      case 'ArrowRight': next = next ? { ...next, h: Math.min(23, next.h + 1) } : start(); break;
      case 'ArrowUp': next = next ? { ...next, g: 0 } : start(); break;
      case 'ArrowDown': next = next ? { ...next, g: 1 } : start(); break;
      case 'Home': next = { g: next ? next.g : 0, h: 0 }; break;
      case 'End': next = { g: next ? next.g : 0, h: 23 }; break;
      case 'Escape':
        if (!hover) return;
        e.preventDefault(); setHover(null, 'key'); return;
      default: return;
    }
    e.preventDefault();
    setHover(next, 'key');
  };
  const onBlur = () => { if (hoverFrom === 'key') setHover(null, null); };
  parts.plot.addEventListener('keydown', onKey);
  parts.plot.addEventListener('blur', onBlur);

  /* ---------- setup and the handle ---------- */
  function apply() {
    M = model(out);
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
    if (t.signature !== tokens.signature) { tokens = t; draw(); }
  });
  const stopDpr = kit.watchDpr(() => draw());
  const stopMotion = kit.watchReducedMotion(() => { if (reduced() && reveal < Infinity) setReveal(Infinity); else loop.wake(); });
  apply();
  if (mode === 'live') { revealAt = clockT; if (reduced()) setReveal(Infinity); loop.wake(); }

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
      parts.plot.removeEventListener('pointerdown', onMove);
      parts.plot.removeEventListener('pointerleave', onLeave);
      parts.plot.removeEventListener('keydown', onKey);
      parts.plot.removeEventListener('blur', onBlur);
      root.remove();
    },
  };
}
