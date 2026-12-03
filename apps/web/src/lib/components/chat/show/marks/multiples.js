// @ts-nocheck
// Ported from the dot labs chart kit (charts/multiples.js in the design folder), then redrawn as the owner's v2 pick.
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* multiples.js: small multiples. The same small chart once for each group, on one shared scale, over a band for
   your usual, so the group that differs shows against the others. A chart mark: kind "chart", mark "multiples",
   for one pattern across groups such as weekdays, months, places, kinds of activity or accounts, where one chart
   with many lines would tangle.

   - Each panel is a line of the group's values across the shared x, over a band for your usual: the middle half
     of every value in every panel, the same band in each panel. Every panel has the same y scale and the same x
     span, so a panel that sits lower reads as lower without a number.
   - The panel that differs is the one whose usual (its median) is furthest from the middle of the panels' usuals.
     Its line is the primary and the rest are gray (T.s1); its name is in ink and its usual in the primary. The
     readout at rest says which it is and what is usual: "Thursdays are lowest, usually 6 h 20 min  your usual
     7 h 12 min to 7 h 50 min". Weekday names are said in the plural; any other name as it is ("Kitchen is
     highest"). With two panels it says lower or higher. It never says better or worse.
   - Each panel's name is under its floor with its usual under that (Mon, then 7 h 22 min). Weekday names are
     written short. The panels sit in one row with the scale once at the left, a rule of fine dots with an ink dot
     at each end and a dotted grid at its ticks (kit.dotAxis, kit.dotGrid). When one row would leave a panel too
     narrow for its words, the panels wrap into two rows, each with the scale at its left, and the usual sits
     beside the name. Narrower still, a panel gives only its name; its values are read by resting on it.
   - Panels keep the order they arrive in (ORDER BY the group), up to 12. x is shared across every panel: dates or
     times are spaced by time, anything else by its order of first appearance.
   - Rest on a point, or tab to the chart and use the arrow keys (left and right move along the panel, up and down
     move to the previous or next panel, Home and End go to its ends, Escape clears): the same x lights in every
     panel with a fine guide and a dot, the point you rest on grows a ring, and the readout names the panel, the x
     and the value.
   - The value is a number, or a duration as sql_query writes an interval, read as spread.js reads it and written
     with kit.formatDuration (6 h 5 min). A number is written in its unit (kit.unitOf). A null value breaks a
     panel's line.

   Columns: panel (the group's name, found by the name panel, else the first column), then the x axis and the value.
   2 to 12 panels and up to 400 rows.

   Contract: see the top of kit.js. Block: readout 26 + plot 168 + foot 26 = 220px at any width, because the frame
   opens at blockHeight before any data. The rows share the fixed 168px evenly. box() is the one-row grid before
   any data: its left is a guess at the scale's margin (the margin is measured once the ticks are known), its
   bottom the floor under one row. Nothing runs while nothing moves. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'multiples', kinds: ['chart'], marks: ['multiples'] });

const HEIGHT = 168;
const ROW_TOP = 6;              /* room over each row's plot for its top tick label */
const LEFT_GUESS = 32;          /* the scale's margin before the ticks are measured */
const AXIS_GAP = 6;             /* between the scale's labels and its rule, and between the rule and a panel */
const GAP_X = 10;
const INSET = 3;                /* the first and last x sit this far inside a panel */
/* the words under a panel: its name with its usual under it, its name with its usual beside it, or its name */
const WORDS = Object.freeze({
  under: Object.freeze({ height: 36, name: 15, usual: 29 }),
  beside: Object.freeze({ height: 22, name: 15, usual: 15 }),
  name: Object.freeze({ height: 22, name: 15, usual: null }),
});
const BESIDE_GAP = 6;
const MIN_W = 56, MIN_W_NAME = 34, MIN_H = 28;
const MAX_PANELS = 12, MAX_ROWS = 400;
const LINE = 1.5, LINE_DIFFERS = 2;
const GROW = 0.45, GROW_BOUNCE = 0.1;
const TAU = Math.PI * 2;
const HINT = 'Use the left and right arrow keys to read a panel point by point, and the up and down arrow keys to move between panels at the same point.';

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + HEIGHT + (options.foot === false ? 0 : kit.ROWS.foot);
}

export function box(width) {
  const left = LEFT_GUESS + AXIS_GAP;
  return { left, right: Math.max(left, width), top: ROW_TOP, bottom: HEIGHT - WORDS.under.height, width, height: HEIGHT };
}

/* ---------- values: a number or a duration, as spread.js reads them ---------- */

function readValue(v, kind) {
  if (v === null || v === undefined || v === '') return null;
  if (kind === 'number') { const n = typeof v === 'number' ? v : Number(String(v).trim()); return Number.isFinite(n) ? n : null; }
  const m = String(v).trim().match(kit.INTERVAL);
  return m ? Number(m[1]) * 30 * 86400 + Number(m[2]) * 86400 + Number(m[3]) : null;
}
/* A unit written as a word after the figure (steps, bpm, km), rather than one the figure carries ($, h, min). */
const wordUnit = (u) => !!u && u !== 'dollars' && u !== 'hours' && u !== 'minutes';
/* A value as the words say it (a duration is held in seconds). A tick is short: money keeps its $, a word unit is
   left off, and hours and minutes are plain numbers. */
function format(M, n, tick) {
  if (M.kind === 'duration') return kit.formatDuration(n / 60);
  if (!tick) return kit.formatValue(n, M.unit);
  if (M.unit === 'dollars') return kit.formatMoney(n);
  if (!wordUnit(M.unit)) return kit.formatNumber(n);
  const text = kit.formatValue(n, M.unit);
  return text.slice(0, text.lastIndexOf(' '));
}
/* A number rounded to three figures of the span, for the band's ends in words (6,200 steps across 14,000). */
function rounded(M, n) {
  const span = M.hi - M.lo;
  if (M.kind !== 'number' || !(span > 0)) return n;
  const step = 10 ** (Math.floor(Math.log10(span)) - 2);
  return Number((Math.round(n / step) * step).toPrecision(12));
}
function durationTicks(lo, hi, step) {
  const out = [];
  for (let t = Math.floor(lo / step) * step; t <= Math.ceil(hi / step) * step + 1e-9; t += step) out.push(t);
  return out;
}
/* The finest ticks whose dotted gridlines sit at least GRID_MIN px apart in a plot `px` tall, and how often to
   label them so the labels sit at least LABEL_MIN px apart: a short row keeps hourly lines and labels every other
   one, rather than stretching the scale to fit three labels. */
const GRID_MIN = 8, LABEL_MIN = 20;
function ticksFor(kind, lo, hi, px) {
  const cands = [];
  if (kind !== 'duration') for (let c = 6; c >= 1; c--) cands.push(kit.niceTicks(lo, hi, c));
  else {
    if (!(hi > lo)) { lo -= 1800; hi += 1800; }
    for (const s of kit.DURATION_STEPS) if (hi - lo < 7200 || s >= 3600) cands.push(durationTicks(lo, hi, s));
  }
  for (const t of cands) {
    if (t.length < 2 || t.length > 7) continue;
    const gap = px / (t.length - 1);
    if (gap >= GRID_MIN) return { ticks: t, every: Math.max(1, Math.ceil(LABEL_MIN / gap)) };
  }
  const t = cands.filter((c) => c.length >= 2).pop() || [lo, hi === lo ? lo + 1 : hi];
  return { ticks: [t[0], t[t.length - 1]], every: 1 };
}

const median = (a) => { const s = a.slice().sort((x, y) => x - y); const m = (s.length - 1) / 2; return (s[Math.floor(m)] + s[Math.ceil(m)]) / 2; };
function quantile(sorted, p) {
  const at = (sorted.length - 1) * p, lo = Math.floor(at), hi = Math.ceil(at);
  return sorted[lo] + (sorted[hi] - sorted[lo]) * (at - lo);
}

/* A weekday's place in the week, from its name in full, short or plural, or -1. */
const WEEKDAYS = Object.freeze(['monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday', 'sunday']);
function weekdayOf(name) {
  const w = String(name).trim().toLowerCase();
  return WEEKDAYS.findIndex((d) => w === d || w === `${d}s` || w === d.slice(0, 3));
}
const capital = (s) => s.charAt(0).toUpperCase() + s.slice(1);

/* ---------- the model ---------- */

function model(out) {
  const columns = Array.isArray(out && out.columns) ? out.columns : [];
  const rows = (Array.isArray(out && out.rows) ? out.rows : []).slice(0, MAX_ROWS);
  const pKey = columns.find((c) => typeof c === 'string' && c.trim().toLowerCase() === 'panel') || columns[0];
  const rest = columns.filter((c) => c !== pKey);
  const xKey = rest[0], vKey = rest[1];
  const kind = vKey ? kit.valueKind(rows.map((r) => r[vKey])) : null;
  /* panels in the order they arrive */
  const panels = [];
  const byName = new Map();
  for (const r of rows) {
    const name = r[pKey] === null || r[pKey] === undefined ? '' : String(r[pKey]);
    if (!byName.has(name)) {
      if (panels.length >= MAX_PANELS) continue;
      const full = name || 'No group', day = weekdayOf(full);
      const p = { k: panels.length, name: full, short: day >= 0 ? capital(WEEKDAYS[day].slice(0, 3)) : full, day, pts: [], usual: null };
      byName.set(name, p); panels.push(p);
    }
  }
  /* the shared x: a time, or the order each x first appears in */
  const xsAll = rows.filter((r) => byName.has(String(r[pKey] ?? ''))).map((r) => r[xKey]);
  const dates = kit.isDateColumn(xsAll) || kit.isTimeColumn(xsAll);
  const domain = [];
  const index = new Map();
  for (const x of xsAll) { const id = String(x); if (!index.has(id)) { index.set(id, domain.length); domain.push(x); } }
  let pos;
  if (dates) {
    const ts = domain.map((x) => kit.parseTime(x).getTime());
    const order = domain.map((_, i) => i).sort((a, b) => ts[a] - ts[b]);
    const lo = Math.min(...ts), hi = Math.max(...ts);
    pos = domain.map((_, i) => (hi === lo ? 0.5 : (ts[i] - lo) / (hi - lo)));
    /* the domain in time order, so keys and labels run left to right */
    const sorted = order.map((i) => domain[i]), sortedPos = order.map((i) => pos[i]);
    domain.length = 0; domain.push(...sorted); pos = sortedPos;
    index.clear(); domain.forEach((x, i) => index.set(String(x), i));
  } else pos = domain.map((_, i) => (domain.length === 1 ? 0.5 : i / (domain.length - 1)));
  for (const r of rows) {
    const p = byName.get(String(r[pKey] ?? ''));
    if (!p || !index.has(String(r[xKey]))) continue;
    const xi = index.get(String(r[xKey]));
    p.pts.push({ xi, f: pos[xi], v: kind ? readValue(r[vKey], kind) : null });
  }
  for (const p of panels) {
    p.pts.sort((a, b) => a.xi - b.xi);
    const v = p.pts.map((q) => q.v).filter((x) => x !== null);
    p.usual = v.length ? median(v) : null;
  }
  const values = panels.flatMap((p) => p.pts.map((q) => q.v)).filter((v) => v !== null);
  const sorted = values.slice().sort((a, b) => a - b);
  const band = sorted.length >= 4 ? [quantile(sorted, 0.25), quantile(sorted, 0.75)] : null;
  const unit = kind === 'number' ? kit.unitOf(out, columns) : null;
  const M = { columns, rows, pKey, xKey, vKey, kind, unit, panels, domain, pos, dates, values, band, lo: values.length ? Math.min(...values) : 0, hi: values.length ? Math.max(...values) : 1 };
  M.differs = differs(panels);
  return M;
}

/* The panel whose usual is furthest from the middle of the panels' usuals, the lower one on a tie, and whether it
   sits low or high. None when every panel's usual is the same. */
function differs(panels) {
  const ps = panels.filter((p) => p.usual !== null);
  if (ps.length < 2) return null;
  const center = median(ps.map((p) => p.usual));
  let best = null, far = 0;
  for (const p of ps) {
    const d = Math.abs(p.usual - center);
    if (d > far + 1e-9 || (best && Math.abs(d - far) <= 1e-9 && p.usual < best.usual)) { far = Math.max(far, d); best = p; }
  }
  if (!best) return null;
  const low = best.usual < center;
  return { k: best.k, low, word: ps.length === 2 ? (low ? 'lower' : 'higher') : (low ? 'lowest' : 'highest') };
}
/* "Thursdays are lowest" for a weekday, "Weekends are higher" for a name that reads as plural, "Kitchen is highest"
   for any other. */
function differsWords(M) {
  const p = M.panels[M.differs.k];
  if (p.day >= 0) return `${capital(WEEKDAYS[p.day])}s are ${M.differs.word}`;
  return `${p.name} ${/[a-z][^siu]s$/i.test(p.name) ? 'are' : 'is'} ${M.differs.word}`;
}
/* Your usual in words: "7 h 12 min to 7 h 50 min", or "6,200 to 10,100 steps" with a word unit written once. */
function bandWords(M) {
  const a = rounded(M, M.band[0]), b = rounded(M, M.band[1]);
  const lo = format(M, a), hi = format(M, b);
  if (lo === hi) return lo;
  return `${wordUnit(M.unit) ? format(M, a, true) : lo} to ${hi}`;
}

/* The group's name for the words, from the panel column's name: "Weekday" gives weekday, and a column named panel
   gives group. */
const groupWord = (M) => { const w = kit.columnLabel(M.pKey || 'group').toLowerCase(); return w === 'panel' ? 'group' : w; };

function ariaLabel(M) {
  const what = kit.columnLabel(M.vKey || 'value');
  if (!M.kind || !M.panels.length) return `Small multiples of ${what}, with no values to draw.`;
  const group = groupWord(M);
  const names = M.panels.map((p) => p.name);
  const list = names.length === 1 ? names[0] : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
  let s = `Small multiples of ${what} by ${kit.columnLabel(M.xKey || 'row')}, one panel for each ${group}, all on one scale: ${list}.`;
  if (M.domain.length > 1) s += ` From ${kit.formatX(M.domain[0], M.dates)} to ${kit.formatX(M.domain[M.domain.length - 1], M.dates)}.`;
  if (M.differs) s += ` ${differsWords(M)}, usually ${format(M, M.panels[M.differs.k].usual)}.`;
  if (M.band) s += ` Your usual is ${bandWords(M)}, drawn as a band in every panel.`;
  return s;
}

/* ---------- the grid: one row when the panels and their words fit, else two, else more ---------- */

function grid(inner, n, nameW, besideW, underW) {
  const shape = (r, words) => {
    const c = Math.ceil(n / r);
    const pw = (inner - (c - 1) * GAP_X) / c, rowH = HEIGHT / r, ph = rowH - ROW_TOP - WORDS[words].height;
    const need = words === 'under' ? Math.max(MIN_W, underW) : words === 'beside' ? Math.max(MIN_W, besideW) : Math.max(MIN_W_NAME, nameW);
    return { r, c, pw, rowH, ph, words, ok: pw >= need && ph >= MIN_H };
  };
  const tries = [shape(1, 'under'), shape(2, 'beside'), shape(1, 'name'), shape(2, 'name')];
  for (let r = 3; r <= n; r++) tries.push(shape(r, 'beside'), shape(r, 'name'));
  return tries.find((t) => t.ok) || shape(Math.min(n, 3), 'name');
}

/* ---------- the component ---------- */

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-multiples');
  el.appendChild(root);
  const parts = kit.block(root, { plotHeight: HEIGHT, readout: true, foot: opts.foot !== false, hint: HINT });
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  parts.plot.appendChild(canvas);

  let out = output || {};
  let M = model(out);
  let width = 0;
  let G = null;                       /* the layout at this width */
  let tokens = kit.readTokens(root);
  let hover = null, hoverFrom = null; /* { p, j }: a panel and an index into its points */
  const ring = { x: 1, v: 0 }, dim = { x: 0, v: 0 };
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let born = new Map();
  let clock = 0, revealAt = 0;
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);
  const measure = document.createElement('canvas').getContext('2d');

  /* ---------- layout ---------- */
  function layout() {
    G = null;
    if (!width || !M.panels.length || !M.kind) return;
    measure.font = kit.labelFont(tokens);
    const textW = (t) => measure.measureText(t).width;
    const usualOf = (p) => (p.usual === null ? '' : format(M, p.usual));
    const nameW = Math.max(...M.panels.map((p) => textW(p.short)));
    const underW = Math.max(...M.panels.map((p) => Math.max(textW(p.short), textW(usualOf(p)))));
    const besideW = Math.max(...M.panels.map((p) => textW(p.short) + BESIDE_GAP + textW(usualOf(p))));
    /* the scale's margin fits its widest label: measured on one row's ticks, then on the chosen grid's */
    const margin = (px) => {
      const { ticks, every } = ticksFor(M.kind, M.lo, M.hi, px);
      return Math.ceil(Math.max(...ticks.filter((_, k) => k % every === 0).map((t) => textW(format(M, t, true))))) + AXIS_GAP;
    };
    let left = margin(HEIGHT - ROW_TOP - WORDS.under.height);
    let g = grid(width - left - AXIS_GAP, M.panels.length, nameW, besideW, underW);
    const again = margin(g.ph);
    if (again > left) { left = again; g = grid(width - left - AXIS_GAP, M.panels.length, nameW, besideW, underW); }
    const { ticks, every } = ticksFor(M.kind, M.lo, M.hi, g.ph);
    const words = WORDS[g.words];
    const cells = M.panels.map((p, k) => {
      const col = k % g.c, row = Math.floor(k / g.c);
      const x0 = left + AXIS_GAP + col * (g.pw + GAP_X), rowTop = row * g.rowH;
      const top = rowTop + ROW_TOP, floor = rowTop + g.rowH - words.height;
      return { p, col, row, x0, x1: x0 + g.pw, rowTop, top, floor };
    });
    G = { ...g, left, cells, ticks, every, words, yMin: ticks[0], yMax: ticks[ticks.length - 1] };
  }
  const X = (cell, f) => cell.x0 + INSET + f * (G.pw - 2 * INSET);
  const Y = (cell, v) => cell.floor - ((v - G.yMin) / (G.yMax - G.yMin || 1)) * (cell.floor - cell.top);
  /* how far the frame's sweep has come, as a share of the grid's width: every panel grows together */
  const revealFrac = () => {
    if (reveal === Infinity) return Infinity;
    const b = box(width);
    return (reveal - b.left) / Math.max(1, b.right - b.left);
  };

  function growth(key) {
    if (mode === 'none') return 1;
    const t = born.get(key);
    if (t === undefined) return 0;
    if (reduced()) return 1;
    return Math.max(0, kit.stepSpring(clock - t, GROW, GROW_BOUNCE));
  }

  /* ---------- drawing ---------- */
  const disc = (p, x, y, r) => { p.moveTo(x + r, y); p.arc(x, y, r, 0, TAU); };
  const fit = (ctx, text, w) => {
    if (ctx.measureText(text).width <= w) return text;
    let t = text;
    while (t.length > 1 && ctx.measureText(`${t}…`).width > w) t = t.slice(0, -1);
    return `${t}…`;
  };

  function draw() {
    if (!width) return;
    const ctx = kit.fitCanvas(canvas, width, HEIGHT);
    if (!G) return;
    const T = tokens;
    const live = mode === 'live';
    const frac = live ? revealFrac() : Infinity;
    const labelA = live && !reduced() ? kit.seg(clock - revealAt, 0, 0.3) : 1;
    const hv = hover;
    const hxi = hv ? M.panels[hv.p].pts[hv.j].xi : null;
    const lineA = hv ? kit.lerp(1, 0.7, dim.x) : 1;
    const s0 = T.rgb.s0, s1 = T.rgb.s1;
    const odd = M.differs ? M.differs.k : -1;
    ctx.font = kit.labelFont(T);

    /* the scale at the left of each row: the dotted rule with an ink dot at each end, and its labels */
    const rows = new Map();
    for (const c of G.cells) if (!rows.has(c.row)) rows.set(c.row, c);
    for (const c of rows.values()) kit.dotAxis(ctx, T, G.left, c.top, c.floor);
    ctx.save();
    ctx.globalAlpha = labelA;
    ctx.fillStyle = T.muted; ctx.textAlign = 'right'; ctx.textBaseline = 'middle';
    for (const c of rows.values()) G.ticks.forEach((t, k) => { if (k % G.every === 0) ctx.fillText(format(M, t, true), G.left - AXIS_GAP, Y(c, t)); });
    ctx.restore();

    for (const cell of G.cells) {
      const p = cell.p, isOdd = p.k === odd;
      const col = isOdd ? s0 : s1;
      const clipX = frac === Infinity ? Infinity : X(cell, kit.clamp(frac, 0, 1)) + 3;
      /* the grid, your usual's band and the floor, arriving behind the sweep */
      ctx.save();
      if (clipX < Infinity) { ctx.beginPath(); ctx.rect(cell.x0 - 1, 0, clipX - cell.x0 + 1, HEIGHT); ctx.clip(); }
      kit.dotGrid(ctx, T, cell.x0, cell.x1, G.ticks.map((t) => Y(cell, t)).filter((y) => Math.abs(Math.round(y) - cell.floor) >= 1));
      if (M.band) {
        const ya = Y(cell, M.band[1]), yb = Y(cell, M.band[0]);
        ctx.fillStyle = kit.rgba(s0, s0[3] * 0.12);
        ctx.fillRect(cell.x0, ya, cell.x1 - cell.x0, Math.max(1, yb - ya));
      }
      ctx.fillStyle = T.borderStrong;
      ctx.fillRect(cell.x0, Math.round(cell.floor), cell.x1 - cell.x0, 1);
      ctx.restore();

      /* the panel's name, then its usual under it or beside it: in ink and the primary for the panel that differs */
      ctx.save();
      ctx.globalAlpha = labelA;
      ctx.textAlign = 'left'; ctx.textBaseline = 'alphabetic';
      const name = fit(ctx, p.short, G.pw);
      ctx.fillStyle = isOdd || (hv && hv.p === p.k) ? T.ink : T.muted;
      ctx.fillText(name, cell.x0, cell.floor + G.words.name);
      if (G.words.usual !== null && p.usual !== null) {
        const x = G.words === WORDS.beside ? cell.x0 + ctx.measureText(name).width + BESIDE_GAP : cell.x0;
        ctx.fillStyle = isOdd ? T.s0 : T.subtle;
        ctx.fillText(format(M, p.usual), x, cell.floor + G.words.usual);
      }
      ctx.restore();

      /* the same x in every panel: a fine guide */
      const same = hxi === null ? -1 : p.pts.findIndex((q) => q.xi === hxi);
      if (hxi !== null) {
        const x = X(cell, M.pos[hxi]);
        kit.dotted(ctx, x, cell.top, x, cell.floor, { gap: 4, width: 1, color: T.borderStrong });
      }

      /* the line, with a dot only on the x you rest on */
      ctx.save();
      if (clipX < Infinity) { ctx.beginPath(); ctx.rect(cell.x0 - 4, 0, clipX - cell.x0 + 4, HEIGHT); ctx.clip(); }
      ctx.strokeStyle = kit.rgba(col, col[3] * lineA);
      ctx.lineWidth = isOdd ? LINE_DIFFERS : LINE; ctx.lineJoin = 'round'; ctx.lineCap = 'round';
      ctx.beginPath();
      let pen = false, lit = null;
      p.pts.forEach((q, j) => {
        const g = growth(`${p.k}:${j}`);
        if (q.v === null || g <= 0) { pen = false; return; }
        const x = X(cell, q.f), y = cell.floor + (Y(cell, q.v) - cell.floor) * g;
        if (pen) ctx.lineTo(x, y); else ctx.moveTo(x, y);
        pen = true;
        if (j === same) lit = [x, y];
      });
      ctx.stroke();
      if (lit) {
        const mine = hv.p === p.k;
        ctx.fillStyle = kit.rgba(col);
        ctx.beginPath(); disc(ctx, lit[0], lit[1], mine ? 2.8 : 2.2); ctx.fill();
        if (mine) {
          ctx.lineWidth = 1;
          ctx.strokeStyle = kit.rgba(col, Math.min(1, col[3] * 1.1) * 0.9);
          ctx.beginPath(); ctx.arc(lit[0], lit[1], 2.2 + 1.5 + 3.5 * ring.x, 0, TAU); ctx.stroke();
        }
      }
      ctx.restore();
    }
  }

  /* ---------- the readout ---------- */
  function fits(form) {
    let w = 0;
    form.forEach((p, k) => {
      if (k) w += 16;
      measure.font = `13px ${tokens.sans}`;
      if (p.when !== undefined) { w += measure.measureText(p.when).width; return; }
      if (p.label) w += measure.measureText(p.label).width + 6;
      measure.font = `500 13px ${tokens.sans}`;
      if (p.value !== undefined) w += measure.measureText(p.value).width;
    });
    return w <= Math.max(0, width - 4);
  }
  function readout() {
    if (!parts.readout) return;
    const vLabel = kit.columnLabel(M.vKey || 'value');
    if (!M.kind || !M.panels.length) { kit.setReadout(parts.readout, M.vKey ? [{ label: vLabel }] : []); return; }
    if (hover === null) {
      /* at rest: which panel differs and what is usual */
      const forms = [];
      const usual = M.band ? bandWords(M) : null;
      if (M.differs) {
        const lead = differsWords(M), value = format(M, M.panels[M.differs.k].usual);
        if (usual) forms.push([{ label: `${lead}, usually`, value }, { label: 'your usual', value: usual }]);
        forms.push([{ label: `${lead}, usually`, value }], [{ label: lead }]);
      } else if (usual) forms.push([{ label: 'Your usual', value: usual }]);
      forms.push([{ label: vLabel }]);
      kit.setReadout(parts.readout, forms.find(fits) || forms[forms.length - 1]);
      return;
    }
    const p = M.panels[hover.p], q = p.pts[hover.j];
    const x = kit.formatX(M.domain[q.xi], M.dates);
    const v = q.v === null ? 'No value' : format(M, q.v);
    const forms = [
      [{ when: p.name }, { label: kit.columnLabel(M.xKey || 'x'), value: x }, { label: vLabel, value: v }],
      [{ when: p.name }, { label: '', value: x }, { label: vLabel, value: v }],
      [{ when: p.short }, { label: x, value: v }],
    ];
    kit.setReadout(parts.readout, forms.find(fits) || forms[forms.length - 1]);
  }

  function setHover(next, from) {
    const same = (next === null && hover === null) || (next && hover && next.p === hover.p && next.j === hover.j);
    hoverFrom = next ? from : null;
    if (same) return;
    const sameX = next && hover && M.panels[next.p].pts[next.j].xi === M.panels[hover.p].pts[hover.j].xi;
    hover = next;
    if (next && !sameX) { ring.x = reduced() ? 1 : 0; ring.v = 0; }
    else if (next) { ring.x = reduced() ? 1 : 0.4; ring.v = 0; }
    readout();
    loop.wake();
  }

  /* ---------- the loop: runs only while a ring grows, the lines dim, or the panels grow ---------- */
  function step(dt) {
    clock += dt;
    let moving = false;
    const want = hover ? 1 : 0;
    if (reduced()) { ring.x = 1; ring.v = 0; dim.x = want; dim.v = 0; }
    else {
      kit.springTo(ring, 1, dt, 0.28, 0.15);
      kit.springTo(dim, want, dt, 0.2, 0);
      moving = ring.x !== 1 || dim.x !== want;
    }
    if (mode === 'live' && !reduced()) {
      if (clock - revealAt < 0.35 || reveal < Infinity) moving = true;
      for (const t of born.values()) if (clock - t < 1.2) { moving = true; break; }
    }
    draw();
    return moving;
  }

  /* ---------- the reveal the frame drives ---------- */
  function markBorn() {
    if (!G) return;
    const frac = revealFrac();
    for (const p of M.panels) p.pts.forEach((q, j) => {
      const key = `${p.k}:${j}`;
      if (!born.has(key) && (frac === Infinity || q.f <= frac)) born.set(key, clock);
    });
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
    markBorn();
    rowsWait(reveal < Infinity);
    loop.wake();
  }

  /* ---------- pointer and keys ---------- */
  function pickAt(px, py) {
    if (!G) return null;
    let best = null, dist = Infinity;
    for (const cell of G.cells) {
      if (py < cell.rowTop || py > cell.rowTop + G.rowH) continue;
      const dx = px < cell.x0 ? cell.x0 - px : px > cell.x1 ? px - cell.x1 : 0;
      if (dx < dist) { dist = dx; best = cell; }
    }
    if (!best || dist > GAP_X) return null;
    let j = null, d = Infinity;
    best.p.pts.forEach((q, k) => { if (q.v === null) return; const dd = Math.abs(X(best, q.f) - px); if (dd < d) { d = dd; j = k; } });
    return j === null ? null : { p: best.p.k, j };
  }
  const pick = (e) => { const r = canvas.getBoundingClientRect(); return pickAt(e.clientX - r.left, e.clientY - r.top); };
  const onMove = (e) => {
    if (!G) return;
    if (e.pointerType === 'touch' && !e.buttons) return;
    const hit = pick(e);
    if (!hit) { if (hoverFrom === 'pointer') setHover(null, null); return; }
    setHover(hit, e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onDown = (e) => {
    if (!G) return;
    const hit = pick(e);
    if (e.pointerType === 'touch' && hoverFrom === 'touch' && hit && hover && hit.p === hover.p && hit.j === hover.j) { setHover(null, null); return; }
    if (hit) setHover(hit, e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onLeave = () => { if (hoverFrom === 'pointer') setHover(null, null); };
  parts.plot.addEventListener('pointermove', onMove);
  parts.plot.addEventListener('pointerdown', onDown);
  parts.plot.addEventListener('pointerleave', onLeave);

  /* Left and right move along a panel's points, up and down to the previous or next panel at the same x. */
  const valued = (p) => M.panels[p].pts.map((q, j) => (q.v === null ? -1 : j)).filter((j) => j >= 0);
  function inPanel(p, xi, dirn) {
    const js = valued(p);
    if (!js.length) return null;
    const pts = M.panels[p].pts;
    const exact = js.find((j) => pts[j].xi === xi);
    if (exact !== undefined) return exact;
    let best = js[0], d = Infinity;
    for (const j of js) { const dd = Math.abs(pts[j].xi - xi); if (dd < d || (dd === d && dirn > 0)) { d = dd; best = j; } }
    return best;
  }
  const onKey = (e) => {
    if (e.altKey || e.ctrlKey || e.metaKey || !G) return;
    const n = M.panels.length;
    let next = hover ? { ...hover } : null;
    const first = (end) => { for (let p = 0; p < n; p++) { const js = valued(p); if (js.length) return { p, j: end ? js[js.length - 1] : js[0] }; } return null; };
    switch (e.key) {
      case 'ArrowRight': case 'ArrowLeft': {
        if (!next) { next = first(e.key === 'ArrowLeft'); break; }
        const js = valued(next.p), at = js.indexOf(next.j);
        next.j = js[kit.clamp(at + (e.key === 'ArrowRight' ? 1 : -1), 0, js.length - 1)];
        break;
      }
      case 'ArrowUp': case 'ArrowDown': {
        if (!next) { next = first(false); break; }
        const xi = M.panels[next.p].pts[next.j].xi, dirn = e.key === 'ArrowDown' ? 1 : -1;
        for (let p = next.p + dirn; p >= 0 && p < n; p += dirn) { const j = inPanel(p, xi, dirn); if (j !== null) { next = { p, j }; break; } }
        break;
      }
      case 'Home': case 'End': {
        const p = next ? next.p : 0, js = valued(p);
        if (!js.length) return;
        next = { p, j: e.key === 'Home' ? js[0] : js[js.length - 1] };
        break;
      }
      case 'Escape':
        if (!hover) return;
        e.preventDefault(); setHover(null, 'key'); return;
      default: return;
    }
    e.preventDefault();
    if (next) setHover(next, 'key');
  };
  const onBlur = () => { if (hoverFrom === 'key' || hoverFrom === 'touch') setHover(null, null); };
  parts.plot.addEventListener('keydown', onKey);
  parts.plot.addEventListener('blur', onBlur);

  /* ---------- setup and the handle ---------- */
  function apply() {
    M = model(out);
    born = new Map();
    hover = null; hoverFrom = null;
    layout();
    kit.setLabel(parts.plot, ariaLabel(M));
    readout();
    kit.foot(parts.foot, out, opts);
    if (mode === 'live') { markBorn(); rowsWait(reveal < Infinity); }
    loop.wake();
    draw();
  }
  const stopWidth = kit.observeWidth(parts.plot, (w) => {
    width = w;
    layout();
    if (mode === 'live') markBorn();
    readout();
    draw();
  });
  const stopTheme = kit.watchTheme(root, () => {
    const t = kit.readTokens(root);
    if (t.signature !== tokens.signature) { tokens = t; layout(); draw(); }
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
