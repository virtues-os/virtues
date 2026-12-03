// @ts-nocheck
// Ported from the dot labs chart kit (charts/renewals.js in the design folder), then redrawn as the owner's v2 pick.
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* renewals.js: what is coming up in a window of days. A strip of dates with a dot on each item's day, then the items
   in a list by week, each with its date, its name and its amount, and each week with its subtotal.

   mark "lollipop". A chart mark for dated items with names, with amounts where they have them: payments and
   renewals, deadlines, deliveries.
   - Three columns, found by name: due (a date), label (the item, in a few words) and amount (in dollars, optional).
     Up to 40 rows. When a name is missing the column in that position is read instead. A row whose due is not a
     date is left out. A row with no amount is listed with its name alone.
   - days, optional on the result, is the window's length: 7 to 92 days, 30 when it is left out, the first day
     included. The window starts on the result's as_of, the day the query ran, so a saved chat keeps its window;
     without as_of it starts on the first due date. A due date past the window widens it to reach it.
   - The strip: a hairline with each week of the window as a band, every other one shaded, and each item a dot in
     the primary on its day. Items on one day stack upward. Under it, on one line, the first day ("Today, Nov 17"
     when it is today), the first of each month inside the window, and the last day.
   - The list: the window's weeks, counted from its first day, each under a header with its dates and its subtotal
     ("Dec 1 to 7  $2,360.40", "This week, to Nov 23" for a first week that holds today). A short tail of three
     days or fewer joins the last week. A week with no items is left out. Each item is a row: its date, its name,
     and its amount right-aligned with cents (kit.formatMoney). The weeks run down one column, or two when the
     block is wide enough for both; a name too long for its row ends in an ellipsis and is read whole in the
     readout and the figure's label.
   - There are no countdowns, no "due soon", no late or overdue mark and no color for size. Every dot is the same
     size. An item whose date has passed is the query's to leave out, never drawn as late.
   - At rest the readout says the total and the busiest week: "$2,634.57 in the next 30 days, $2,360.40 of it Dec 1
     to 7". Rest on a dot or a row, or tab to the chart and use the arrow keys: the other items dim, a ring grows on
     the dot, and the readout says the item: "Tue, Dec 1  Rent $1,450.00". Home and End jump to the ends and Escape
     clears it.
   In the frame each item's dot grows as the frame's sweep passes it, and its row fades in with it.
   Height: the strip, then the list, which the rows and the width set. Before the result arrives the block is
   drawn for a list of about ten items in two columns.

   Contract: see the top of kit.js. Block: readout 26 + plot (strip 56 + list) + foot 26. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'renewals', kinds: ['chart'], marks: ['lollipop'] });

const DAYS = Object.freeze({ min: 7, max: 92, dflt: 30 });   /* the window's length in days, the first one included */
const MAX_ROWS = 40;
const TAIL = 3;              /* a last stretch of this many days or fewer joins the week before it */
/* The strip: room above the top dot, the dot, the step between stacked dots, the band either side of the
   hairline, and the room under the hairline for the dates. */
const STRIP = Object.freeze({ pad: 10, r: 4, stack: 10, band: 10, below: 32, date: 26 });
/* The list: the gap under the strip, a week's header and the gap under it, an item's row, the gap before the
   next week, the gap between two columns and the narrowest column, the date column, and the room under it. */
const LIST = Object.freeze({ gap: 6, head: 22, headGap: 3, item: 21, weekGap: 8, colGap: 32, colMin: 250, date: 54, bottom: 4 });
const NOMINAL_LIST = 240;    /* the list's height before the result arrives */
const GROW = 0.45, GROW_BOUNCE = 0.12;
const TAU = Math.PI * 2;
const DAY_MS = 864e5;

const CSS = `
.vk-renewals .vk-rn-list { position: absolute; left: 0; right: 0; pointer-events: none; font-family: var(--vk-sans); font-variant-numeric: lining-nums tabular-nums; white-space: nowrap; }
.vk-renewals .vk-rn-head {
  position: absolute; display: flex; justify-content: space-between; gap: 12px; box-sizing: border-box;
  height: ${LIST.head}px; line-height: ${LIST.head - 4}px; padding-bottom: 3px;
  border-bottom: 1px solid var(--vk-border); font-size: 12px; color: var(--vk-muted);
}
.vk-renewals .vk-rn-head > span:first-child { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.vk-renewals .vk-rn-row {
  position: absolute; display: grid; grid-template-columns: ${LIST.date}px minmax(0, 1fr) auto; column-gap: 8px;
  height: ${LIST.item}px; line-height: ${LIST.item}px; font-size: 13px; color: var(--vk-ink);
}
.vk-renewals .vk-rn-date { color: var(--vk-subtle); overflow: hidden; }
.vk-renewals .vk-rn-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
`;

const isNum = (v) => typeof v === 'number' && Number.isFinite(v);
const money = (n) => kit.formatMoney(n, { cents: true });

/* ---------- dates ---------- */
function formatter(o) {
  try { return new Intl.DateTimeFormat(undefined, o); } catch (err) { return null; }
}
const F_SHORT = formatter({ month: 'short', day: 'numeric' });
const F_DAY = formatter({ weekday: 'short', month: 'short', day: 'numeric' });
const fmt = (f, t) => (f ? f.format(t) : kit.formatTime(t, { withDate: true, withTime: false }));

/* Days are counted from Monday, January 3, 2000. A local date's midnight is built from its fields, so a day with a
   clock change is still one day. */
const EPOCH = new Date(2000, 0, 3).getTime();
const dayIndex = (t) => Math.round((new Date(t.getFullYear(), t.getMonth(), t.getDate()).getTime() - EPOCH) / DAY_MS);
const dateOf = (d) => new Date(2000, 0, 3 + d);
const short = (d) => fmt(F_SHORT, dateOf(d));
/* "Dec 1 to 7" within a month, "Nov 28 to Dec 4" across two, "Dec 16" for one day. */
function span(a, b) {
  if (a === b) return short(a);
  const ta = dateOf(a), tb = dateOf(b);
  return ta.getMonth() === tb.getMonth() && ta.getFullYear() === tb.getFullYear() ? `${short(a)} to ${tb.getDate()}` : `${short(a)} to ${short(b)}`;
}

/* ---------- the model ---------- */
/* The window's length: the result's days, a whole number from 7 to 92, or 30. */
function spanOf(out) {
  const v = out && out.days;
  const n = isNum(v) ? v : typeof v === 'string' && /^\s*\d{1,3}\s*$/.test(v) ? Number(v) : NaN;
  return Number.isFinite(n) ? kit.clamp(Math.round(n), DAYS.min, DAYS.max) : DAYS.dflt;
}

function model(out) {
  const columns = Array.isArray(out && out.columns) ? out.columns : [];
  const rows = (Array.isArray(out && out.rows) ? out.rows : []).slice(0, MAX_ROWS);
  const pick = (name, i) => (columns.includes(name) ? name : columns[i]);
  const dueKey = pick('due', 0), labelKey = pick('label', 1), amountKey = pick('amount', 2);
  const items = [];
  rows.forEach((r, i) => {
    const t = kit.parseTime(r[dueKey]);
    if (!t) return;
    const label = String(kit.formatCell(r[labelKey]) || '').trim() || 'Unnamed';
    items.push({ i, row: r, day: dayIndex(t), label, amount: isNum(r[amountKey]) ? r[amountKey] : null });
  });
  items.sort((a, b) => a.day - b.day || a.i - b.i);
  let prev = null, j = 0, maxStack = 1;
  for (const it of items) { j = prev === it.day ? j + 1 : 0; it.stack = j; prev = it.day; maxStack = Math.max(maxStack, j + 1); }
  const asOf = kit.parseTime(out && out.as_of);
  const asOfDay = asOf ? dayIndex(asOf) : null;
  let start = asOfDay !== null ? asOfDay : items.length ? items[0].day : 0;
  if (items.length && items[0].day < start) start = items[0].day;
  const days = spanOf(out);
  let end = start + days - 1;
  if (items.length && items[items.length - 1].day > end) end = items[items.length - 1].day;
  /* the weeks, counted from the first day, a short tail joined to the week before it */
  const blocks = [];
  for (let d = start; d <= end; d += 7) blocks.push({ from: d, to: Math.min(end, d + 6) });
  if (blocks.length > 1 && blocks[blocks.length - 1].to - blocks[blocks.length - 1].from + 1 <= TAIL) {
    blocks[blocks.length - 2].to = blocks.pop().to;
  }
  const today = dayIndex(new Date());
  for (const [k, b] of blocks.entries()) {
    b.index = k;
    b.items = items.filter((it) => it.day >= b.from && it.day <= b.to);
    const priced = b.items.filter((it) => it.amount !== null);
    b.subtotal = priced.length ? priced.reduce((s, it) => s + it.amount, 0) : null;
    b.dates = span(b.from, b.to);
    b.title = k === 0 && b.to - b.from <= 6 && today >= b.from && today <= b.to ? `This week, to ${short(b.to)}` : b.dates;
  }
  let total = 0, priced = 0;
  for (const it of items) if (it.amount !== null) { total += it.amount; priced += 1; }
  return {
    columns, items, start, end, maxStack, blocks, weeks: blocks.filter((b) => b.items.length),
    today, next: asOfDay !== null && start === asOfDay, total: priced ? total : null, allPriced: priced === items.length,
  };
}

/* The strip's height: the hairline sits low enough for the tallest stack of dots on one day. */
const axisY = (M) => STRIP.pad + STRIP.r + Math.max(1, M.maxStack - 1) * STRIP.stack;
const stripHeight = (M) => axisY(M) + STRIP.below;

/* Where each week's header and rows go: one column, or two when the width holds both, split where the two columns
   come out nearest in height. */
function layout(M, width) {
  const top = stripHeight(M) + LIST.gap;
  const weekH = (w) => LIST.head + LIST.headGap + w.items.length * LIST.item;
  const colH = (ws) => ws.reduce((s, w, k) => s + (k ? LIST.weekGap : 0) + weekH(w), 0);
  const two = M.weeks.length > 1 && width >= LIST.colMin * 2 + LIST.colGap;
  let groups = [M.weeks];
  if (two) {
    let best = null;
    for (let k = 1; k < M.weeks.length; k++) {
      const h = Math.max(colH(M.weeks.slice(0, k)), colH(M.weeks.slice(k)));
      if (!best || h < best.h) best = { k, h };
    }
    groups = [M.weeks.slice(0, best.k), M.weeks.slice(best.k)];
  }
  const colW = two ? (width - LIST.colGap) / 2 : width;
  const heads = [], rows = new Array(M.items.length);
  let height = 0;
  groups.forEach((ws, c) => {
    const x = c * (colW + LIST.colGap);
    let y = top;
    ws.forEach((w, k) => {
      if (k) y += LIST.weekGap;
      heads.push({ week: w, x, y, w: colW });
      y += LIST.head + LIST.headGap;
      for (const it of w.items) { rows[M.items.indexOf(it)] = { x, y, w: colW }; y += LIST.item; }
    });
    height = Math.max(height, y);
  });
  return { top, heads, rows, height: Math.max(height, top) + LIST.bottom };
}

/* The plot's height before the width is known: the list in two columns, or a nominal list before any rows. */
function plotHeightFor(input) {
  const M = model(input || {});
  if (!M.items.length) return stripHeight(M) + LIST.gap + NOMINAL_LIST;
  return layout(M, Infinity).height;
}

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + plotHeightFor(input) + (options.foot === false ? 0 : kit.ROWS.foot);
}

export function box(width, input) {
  const M = model(input || {});
  return { left: 0, right: Math.max(1, width), top: STRIP.pad, bottom: axisY(M), width, height: plotHeightFor(input) };
}

const listText = (parts) => (parts.length > 1 ? `${parts.slice(0, -1).join(', ')} and ${parts[parts.length - 1]}` : parts[0] || '');

function ariaLabel(M) {
  if (!M.items.length) return 'Nothing coming up in the rows';
  const each = M.items.map((it) => `${it.label}${it.amount === null ? '' : ` ${money(it.amount)}`} on ${short(it.day)}`);
  let label = `Coming up from ${short(M.start)} to ${short(M.end)}: ${listText(each)}`;
  if (M.total !== null) label += M.allPriced ? `. ${money(M.total)} in all` : `. ${money(M.total)} in all for the items with amounts`;
  return `${label}.`;
}

/* The sentences at rest, shortest first: the total over the window, then the busiest week's share of it. */
function insight(M) {
  if (M.total === null) return [];
  const when = M.next ? ` in the next ${M.end - M.start + 1} days` : ` from ${short(M.start)} to ${short(M.end)}`;
  const lead = [{ b: money(M.total) }, when];
  const priced = M.weeks.filter((w) => w.subtotal !== null);
  if (priced.length < 2) return [lead];
  const busiest = priced.reduce((a, w) => (w.subtotal > a.subtotal ? w : a));
  return [lead, [...lead, ', ', { b: money(busiest.subtotal) }, ` of it ${busiest.dates}`]];
}

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  kit.ensureCss('renewals', CSS);
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-renewals');
  el.appendChild(root);
  let out = output || {};
  let M = model(out);
  const blk = kit.block(root, {
    plotHeight: plotHeightFor(out), readout: true, foot: opts.foot !== false,
    hint: 'Use the left and right arrow keys to read each item.',
  });
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  const list = kit.h('div', 'vk-rn-list', { 'aria-hidden': 'true' });
  blk.plot.append(canvas, list);

  let version = 0;
  let width = 0;
  let tokens = kit.readTokens(root);
  let hover = null, hoverFrom = null;
  const ring = { x: 1, v: 0 }, dim = { x: 0, v: 0 };
  /* The reveal: 'none' draws everything at once; 'live' grows each item as the frame's sweep passes it. */
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let born = [];
  let clock = 0, revealAt = 0;
  let laidKey = '', laid = null, rowEls = [], headEls = [];
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);

  /* ---------- geometry ---------- */
  const H = () => (laid ? laid.height : plotHeightFor(out));
  /* each day is a slot of the strip's width, and an item's dot sits in the middle of its day */
  const dayW = () => width / Math.max(1, M.end - M.start + 1);
  const X = (day) => (day - M.start + 0.5) * dayW();
  const dotY = (it) => axisY(M) - it.stack * STRIP.stack;

  /* Lays the list out for this width and result, and builds its rows once per layout. */
  function relayout() {
    const key = `${width}|${version}`;
    if (key === laidKey) return;
    laidKey = key;
    laid = layout(M, width);
    blk.plot.style.height = `${laid.height}px`;
    list.textContent = '';
    headEls = laid.heads.map((hd) => {
      const e = kit.h('div', 'vk-rn-head');
      const a = kit.h('span'), b = kit.h('span');
      a.textContent = hd.week.title;
      b.textContent = hd.week.subtotal === null ? '' : money(hd.week.subtotal);
      e.append(a, b);
      Object.assign(e.style, { left: `${hd.x}px`, top: `${hd.y}px`, width: `${hd.w}px` });
      list.appendChild(e);
      return { e, a: -1 };
    });
    rowEls = M.items.map((it, j) => {
      const r = laid.rows[j];
      const e = kit.h('div', 'vk-rn-row');
      const date = kit.h('span', 'vk-rn-date'), name = kit.h('span', 'vk-rn-name'), amount = kit.h('span');
      date.textContent = short(it.day);
      name.textContent = it.label;
      amount.textContent = it.amount === null ? '' : money(it.amount);
      e.append(date, name, amount);
      Object.assign(e.style, { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px` });
      list.appendChild(e);
      return { e, a: -1 };
    });
  }

  function growth(j) {
    if (mode === 'none') return 1;
    if (born[j] === undefined) return 0;
    if (reduced()) return 1;
    return Math.max(0, kit.stepSpring(clock - born[j], GROW, GROW_BOUNCE));
  }

  /* ---------- drawing ---------- */
  const disc = (ctx, x, y, r) => { ctx.moveTo(x + r, y); ctx.arc(x, y, r, 0, TAU); };
  const fade = (e, a) => { if (Math.abs(a - e.a) > 0.004) { e.a = a; e.e.style.opacity = a >= 0.999 ? '' : a.toFixed(3); } };

  function draw() {
    if (!width) return;
    relayout();
    const ctx = kit.fitCanvas(canvas, width, H());
    if (!M.items.length) return;
    const T = tokens, y0 = axisY(M);
    const live = mode === 'live';
    const clipX = live && reveal < Infinity ? reveal + 3 : Infinity;
    const labelA = live && !reduced() ? kit.seg(clock - revealAt, 0, 0.3) : 1;
    const hv = hover;
    const dimA = hv !== null ? kit.lerp(1, 0.4, dim.x) : 1;
    const alphaOf = (j) => (hv !== null && hv !== j ? dimA : 1);

    /* the weeks as bands, every other one shaded, and the hairline, arriving behind the sweep */
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, H()); ctx.clip(); }
    const bs = T.rgb.borderSubtle;
    ctx.fillStyle = kit.rgba(bs, bs[3] * 0.6);
    const bandTop = y0 - STRIP.band - Math.max(0, M.maxStack - 2) * STRIP.stack;
    for (const b of M.blocks) {
      if (b.index % 2) continue;
      const x0 = (b.from - M.start) * dayW(), x1 = (b.to - M.start + 1) * dayW();
      ctx.fillRect(x0, bandTop, x1 - x0, y0 + STRIP.band - bandTop);
    }
    ctx.fillStyle = T.borderStrong;
    ctx.fillRect(0, y0, width, 1);
    ctx.restore();

    /* the dates on one line: the first day, the first of each month inside the window, and the last day */
    ctx.save();
    ctx.font = kit.labelFont(T);
    ctx.fillStyle = T.muted;
    ctx.textBaseline = 'alphabetic';
    ctx.textAlign = 'left';
    const marks = [[M.start, M.start === M.today ? `Today, ${short(M.start)}` : short(M.start), 'left']];
    for (let d = M.start + 1; d < M.end; d++) if (dateOf(d).getDate() === 1) marks.push([d, short(d), 'center']);
    if (M.end > M.start) marks.push([M.end, short(M.end), 'right']);
    const placed = marks.map(([d, text, align]) => {
      const w = ctx.measureText(text).width;
      const x0 = align === 'left' ? 0 : align === 'right' ? width - w : kit.clamp(X(d) - w / 2, 0, width - w);
      return { d, text, x0, w };
    });
    /* the last day keeps its place; a month's first that would touch a neighbor is left out */
    const last = placed.length > 1 ? placed[placed.length - 1] : null;
    let lastEnd = -Infinity;
    for (const p of placed) {
      if (p !== placed[0] && p !== last && (p.x0 < lastEnd + 12 || (last && p.x0 + p.w > last.x0 - 12))) continue;
      if (p === last && p.x0 < lastEnd + 12) continue;
      lastEnd = p.x0 + p.w;
      const a = labelA * (clipX < Infinity ? kit.seg(clipX - X(p.d), 0, 24) : 1);
      if (a <= 0) continue;
      ctx.globalAlpha = a;
      ctx.fillText(p.text, p.x0, y0 + STRIP.date);
    }
    ctx.restore();

    /* the dots, in the primary, stacked on a crowded day */
    const s0 = T.rgb.s0;
    M.items.forEach((it, j) => {
      const g = growth(j);
      if (g <= 0) return;
      const x = X(it.day), y = dotY(it);
      const r = STRIP.r * kit.clamp(g, 0, 1.2) + (hv === j ? 0.5 : 0);
      ctx.fillStyle = kit.rgba(s0, s0[3] * alphaOf(j));
      ctx.beginPath(); disc(ctx, x, y, r); ctx.fill();
    });

    /* the ring on the item you rest on */
    if (hv !== null && M.items[hv] && growth(hv) > 0) {
      const it = M.items[hv];
      ctx.save();
      ctx.lineWidth = 1;
      ctx.strokeStyle = kit.rgba(s0, Math.min(1, s0[3] * 1.1) * 0.9);
      ctx.beginPath(); ctx.arc(X(it.day), dotY(it), STRIP.r + 1.5 + 3.5 * ring.x, 0, TAU); ctx.stroke();
      ctx.restore();
    }

    /* the list: each row arrives with its dot, the headers with the chart, and the others dim while you rest */
    rowEls.forEach((e, j) => fade(e, Math.min(labelA, kit.clamp(growth(j) * 2, 0, 1)) * alphaOf(j)));
    headEls.forEach((e) => fade(e, labelA * (hv !== null ? dimA : 1)));
  }

  /* ---------- the readout ---------- */
  function readout() {
    const node = blk.readout;
    if (!node) return;
    if (!M.items.length) { kit.setReadout(node, []); return; }
    if (hover === null || !M.items[hover]) {
      const sentences = insight(M);
      if (!sentences.length) { kit.fitReadout(node, [[{ when: `${short(M.start)} to ${short(M.end)}` }]]); return; }
      kit.fitReadout(node, sentences.slice().reverse().map((bits) => [kit.sentence(bits)]));
      return;
    }
    const it = M.items[hover];
    const what = it.amount === null ? { label: it.label } : { label: it.label, value: money(it.amount) };
    const when = dateOf(it.day);
    kit.fitReadout(node, [
      [{ when: fmt(F_DAY, when) }, what],
      [{ when: fmt(F_SHORT, when) }, what],
    ]);
  }

  function setHover(j, from) {
    if (j === hover) { hoverFrom = from; return; }
    hover = j; hoverFrom = from;
    if (j !== null) { ring.x = reduced() ? 1 : 0; ring.v = 0; }
    readout();
    loop.wake();
  }

  /* ---------- the loop: runs only while a ring grows, the others dim, or items grow ---------- */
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
    M.items.forEach((it, j) => {
      if (born[j] === undefined && (reveal === Infinity || X(it.day) <= reveal)) born[j] = clock;
    });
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
  /* In the list a row reads its item; in the strip the nearest day does, and on a crowded day the dot nearest the
     pointer. */
  function nearest(px, py) {
    if (py > stripHeight(M)) {
      if (!laid) return null;
      const j = laid.rows.findIndex((r) => r && px >= r.x && px <= r.x + r.w && py >= r.y && py < r.y + LIST.item);
      return j >= 0 ? j : null;
    }
    let best = 0, dist = Infinity;
    M.items.forEach((it, j) => {
      const d = Math.abs(X(it.day) - px) * 4 + Math.abs(dotY(it) - py) * 0.25;
      if (d < dist) { best = j; dist = d; }
    });
    return best;
  }
  const pick = (e) => { const r = canvas.getBoundingClientRect(); return nearest(e.clientX - r.left, e.clientY - r.top); };
  const onMove = (e) => {
    if (!width || !M.items.length) return;
    if (e.pointerType === 'touch' && !e.buttons) return;
    setHover(pick(e), e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onDown = (e) => {
    if (!width || !M.items.length) return;
    const j = pick(e);
    if (e.pointerType === 'touch' && hoverFrom === 'touch' && hover === j) { setHover(null, null); return; }
    setHover(j, e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onLeave = () => { if (hoverFrom === 'pointer') setHover(null, null); };
  blk.plot.addEventListener('pointermove', onMove);
  blk.plot.addEventListener('pointerdown', onDown);
  blk.plot.addEventListener('pointerleave', onLeave);
  const stopKeys = kit.keyNav(blk.plot, {
    count: () => M.items.length,
    get: () => hover,
    page: 5,
    set: (j, why) => {
      if (why === 'blur') { if (hoverFrom === 'key' || hoverFrom === 'touch') setHover(null, null); return; }
      setHover(j, 'key');
    },
  });

  /* ---------- setup and the handle ---------- */
  function apply() {
    M = model(out);
    version += 1;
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
    if (t.signature !== tokens.signature) { tokens = t; draw(); }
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
