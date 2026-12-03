// @ts-nocheck
// Ported from the dot labs chart kit (charts/compare.js in the design folder), then redrawn as the owner's v2 pick.
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* compare.js: a dumbbell plot. Each category drawn as two dots joined by a line, one for each of two moments, with
   the change written at the end of its row, so the change in every category shows at a glance: before and after,
   this month and last, two periods side by side.

   mark "dumbbell". A dumbbell gives each category its own row with its label at the start, holds the 20 rows the
   mark allows, and reads its change as a length along one shared axis. A slope chart would pile the labels of
   categories whose values sit close together into one another.
   - Three columns: the category, then exactly two numeric columns named for the two moments, the earlier first.
     2 to 20 rows, in the order the query returns them. A null leaves that moment's dot out.
   - The earlier moment is a hollow dot, the later one a solid dot, joined by a line. The row that moved most is
     drawn in the primary, its label and its change in a heavier weight, so the eye lands on it; the other rows are
     gray. When no row moved more than a trace, every row is gray. Nothing is colored for a rise or a fall, and
     nothing is called better or worse.
   - The change is written at the end of each row in the unit, signed: "+7 min", "−26 min", "+$40". The unit comes
     from the call's unit, then the column names, then the title (kit.unitOf); without one it is a plain number.
   - The axis takes the range the values span, rounded out to whole ticks: dotted rules up from the floor at each
     tick, and the first one is the spine, a rule of fine dots with an ink dot at its top and its foot. A length
     reads as "6 h 30 min" (kit.formatDuration), with ticks on whole minutes, quarter hours, half hours or hours.
     The labels sit in a column at the left, 24% of the width and between 96px and 150px wide, so "Wednesday" fits
     on a phone; a longer label ends in an ellipsis and is read whole in the readout and the figure's label. The
     changes sit in a column at the right, as wide as the widest one.
   - At rest the readout names the two moments and says which row moved most and how close the others are:
     "Thursday 26 min less, the others within 11 min". Rest on a row, or tab to the chart and use the arrow keys:
     a ring grows on the later dot, the other rows dim, and the readout names both values and the change in words,
     such as "26 min less", "$40 more" or "about the same". A long readout gives up the moments' names first, then
     the earlier value.
   Height: the rows set it. Before the result arrives the block is drawn for seven rows; a result with another
   count settles it once, as the rows land. Rows are 28px apart up to 8 rows, 26px up to 14 and 22px up to 20.
   Block: readout 26 + plot (230 for seven rows) + foot 26 = 282px.

   Contract: see the top of kit.js. While a query runs past 300 ms the frame's dot runs along the floor (box.bottom).
   When the rows arrive they appear as the frame's sweep passes, through setReveal. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'compare', kinds: ['chart'], marks: ['dumbbell'] });

const MAX_ROWS = 20;
const NOMINAL = 7;
const TOP = 6;
const FLOOR_GAP = 6;           /* between the last row and the floor */
const TICK_ROOM = 22;          /* under the floor, for the tick labels */
const LABEL_GAP = 14;          /* from the label column to the spine */
/* The change column at the right: a guess before the rows arrive, then the widest change plus CHANGE_GAP. */
const RIGHT_GUESS = 64, RIGHT_MIN = 36, RIGHT_MAX = 110, CHANGE_GAP = 16;
const THEN_R = 4, NOW_R = 4.5, MOST_R = 5, LINE_W = 2;
const TAU = Math.PI * 2;
const TIERS = Object.freeze([
  Object.freeze({ upTo: 8, pitch: 28, line: 20 }),
  Object.freeze({ upTo: 14, pitch: 26, line: 20 }),
  Object.freeze({ upTo: MAX_ROWS, pitch: 22, line: 18 }),
]);
const LABEL_FONT = 13;
/* Tick steps for a length, in minutes. */
const DURATION_STEPS = Object.freeze([1, 2, 5, 10, 15, 20, 30, 60, 120, 180, 240, 360, 720, 1440]);
const MINUS = '−';

const tierFor = (n) => TIERS.find((t) => n <= t.upTo) || TIERS[TIERS.length - 1];
const rowsIn = (input) => (input && Array.isArray(input.rows) && input.rows.length ? kit.clamp(input.rows.length, 1, MAX_ROWS) : NOMINAL);
const floorY = (n) => TOP + n * tierFor(n).pitch + FLOOR_GAP;
const plotHeight = (n) => floorY(n) + TICK_ROOM;

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + plotHeight(rowsIn(input)) + (options.foot === false ? 0 : kit.ROWS.foot);
}

/* The spine, where the label column ends: 24% of the width, from 96px to 150px. */
const spineX = (width) => kit.clamp(Math.round(width * 0.24), 96, 150);

export function box(width, input) {
  const n = rowsIn(input), left = spineX(width);
  return { left, right: Math.max(left + 1, width - RIGHT_GUESS), top: TOP, bottom: floorY(n), width, height: plotHeight(n) };
}

const CSS = `
.vk-compare .vk-compare-rows { position: absolute; inset: 0; pointer-events: none; }
.vk-compare .vk-compare-lab {
  position: absolute; left: 0;
  font-family: var(--vk-sans); font-size: ${LABEL_FONT}px; color: var(--vk-ink);
  white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
}
.vk-compare .vk-compare-lab.vk-most { font-weight: 500; }
`;

/* ---------- units and words ---------- */

const isLength = (unit) => unit === 'hours' || unit === 'minutes';
const minutesOf = (v, unit) => (unit === 'hours' ? v * 60 : v);

/* The ticks for a length: whole steps of minutes covering [lo, hi], in the values' own unit. */
function durationTicks(lo, hi, unit) {
  const a = minutesOf(lo, unit), b = minutesOf(hi, unit);
  const raw = (b - a) / 4;
  const step = DURATION_STEPS.find((s) => s >= raw) || DURATION_STEPS[DURATION_STEPS.length - 1];
  const ticks = [];
  for (let t = Math.floor(a / step) * step; t < b + step; t += step) {
    ticks.push(unit === 'hours' ? t / 60 : t);
    if (t >= b) break;
  }
  return ticks.length >= 2 ? ticks : [ticks[0], ticks[0] + (unit === 'hours' ? step / 60 : step)];
}

function tickText(t, unit) {
  if (isLength(unit)) return kit.formatDuration(minutesOf(t, unit));
  if (unit === 'dollars') return kit.formatMoney(t);
  return kit.formatNumber(t);
}

/* Whether a change is too small to say: under half a minute for a length, else under 0.5% of the larger value. */
function tiny(a, b, unit) {
  const d = b - a;
  if (isLength(unit)) return Math.abs(minutesOf(d, unit)) < 0.5;
  return Math.abs(d) / Math.max(Math.abs(a), Math.abs(b), 1e-9) < 0.005;
}

/* A size of change in the unit, with no sign: 26 min, $40, 1,200 steps, 12. */
function amount(d, unit) {
  const a = Math.abs(d);
  if (isLength(unit)) return kit.formatDuration(minutesOf(a, unit));
  return kit.formatValue(a, unit);
}

/* The change from then to now in plain words, by how much and which way, never whether that is good. */
function changeWords(a, b, unit) {
  if (a === null || b === null) return '';
  if (tiny(a, b, unit)) return 'about the same';
  const d = b - a;
  return `${amount(d, unit)} ${d > 0 ? 'more' : unit === 'steps' ? 'fewer' : 'less'}`;
}

/* The change as the end of its row writes it, signed: +7 min, −26 min, +$40, −1,200 steps. */
function changeMark(a, b, unit) {
  if (a === null || b === null) return '';
  const d = b - a;
  if (isLength(unit)) return kit.formatDuration(minutesOf(d, unit), { signed: true });
  const sign = tiny(a, b, unit) ? '' : d > 0 ? '+' : MINUS;
  return `${sign}${amount(d, unit)}`;
}

/* ---------- the model ---------- */
function model(out) {
  const columns = Array.isArray(out && out.columns) ? out.columns : [];
  const all = Array.isArray(out && out.rows) ? out.rows : [];
  const [catCol, thenCol, nowCol] = columns;
  const num = (v) => (typeof v === 'number' && Number.isFinite(v) ? v : null);
  const rows = all.slice(0, MAX_ROWS).map((r) => ({ label: (r ? kit.formatCell(r[catCol]) : '') || '-', a: r ? num(r[thenCol]) : null, b: r ? num(r[nowCol]) : null }));
  const unit = kit.unitOf(out, columns.slice(0, 3));
  const values = rows.flatMap((r) => [r.a, r.b]).filter((v) => v !== null);
  let ticks = [0, 1];
  if (values.length) {
    const lo = Math.min(...values), hi = Math.max(...values);
    ticks = isLength(unit) ? durationTicks(lo, hi === lo ? lo + (unit === 'hours' ? 0.5 : 30) : hi, unit) : kit.niceTicks(lo, hi, 4);
    if (ticks.length < 2) ticks = [lo, hi === lo ? lo + 1 : hi];
  }
  rows.forEach((r) => { r.change = changeWords(r.a, r.b, unit); r.mark = changeMark(r.a, r.b, unit); });
  /* the row that moved most, when it moved more than a trace */
  let most = -1;
  rows.forEach((r, i) => {
    if (r.a === null || r.b === null || tiny(r.a, r.b, unit)) return;
    if (most < 0 || Math.abs(r.b - r.a) > Math.abs(rows[most].b - rows[most].a)) most = i;
  });
  return { columns, rows, catCol, thenCol, nowCol, unit, ticks, most, lo: ticks[0], hi: ticks[ticks.length - 1], tier: tierFor(Math.max(1, rows.length)) };
}

/* The sentence at rest: the row that moved most, then how close the others came. */
function insight(M) {
  if (M.most < 0) {
    const both = M.rows.filter((r) => r.a !== null && r.b !== null);
    return both.length ? [[both.length > 1 ? 'Every row about the same' : `${both[0].label} about the same`]] : [];
  }
  const top = M.rows[M.most];
  const lead = [`${top.label} `, { b: top.change }];
  const others = M.rows.filter((r, i) => i !== M.most && r.a !== null && r.b !== null);
  if (!others.length) return [lead];
  if (others.length === 1) return [lead, [...lead, `, ${others[0].label} ${others[0].change}`]];
  const far = Math.max(...others.map((r) => (tiny(r.a, r.b, M.unit) ? 0 : Math.abs(r.b - r.a))));
  const rest = far === 0 ? ', the others about the same' : `, the others within ${amount(far, M.unit)}`;
  return [lead, [...lead, rest]];
}

function ariaLabel(M) {
  if (!M.rows.length) return 'Dumbbell plot, with no rows';
  const a = kit.columnLabel(M.thenCol || 'then'), b = kit.columnLabel(M.nowCol || 'now');
  const by = kit.columnLabel(M.catCol || 'category').toLowerCase();
  const rows = M.rows.map((r) => `${r.label}: ${a} ${kit.formatValue(r.a, M.unit)}, ${b} ${kit.formatValue(r.b, M.unit)}${r.change ? `, ${r.change}` : ''}`);
  const most = M.most >= 0 ? ` ${M.rows[M.most].label} moved most.` : '';
  return `Dumbbell plot of ${a} against ${b} for each ${by}, with the change at the end of each row. ${rows.join('; ')}.${most}`;
}

/* The readout's marks: the earlier moment's hollow dot and the later one's solid dot in the primary. */
const SW_THEN = '<svg class="vk-sw" width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><circle cx="5" cy="5" r="3.6" style="fill:var(--vk-page);stroke:var(--vk-subtle);stroke-width:1.5"/></svg>';
const SW_NOW = '<svg class="vk-sw" width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><circle cx="5" cy="5" r="4" style="fill:var(--vk-s0)"/></svg>';

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  kit.ensureCss('compare', CSS);
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-compare');
  el.appendChild(root);
  let out = output || {};
  let tokens = kit.readTokens(root);
  let M = model(out);
  const parts = kit.block(root, {
    plotHeight: plotHeight(rowsIn(out)), readout: true, foot: opts.foot !== false,
    hint: 'Use the arrow keys to read each row.',
  });
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  const layer = kit.h('div', 'vk-compare-rows', { 'aria-hidden': 'true' });
  parts.plot.append(canvas, layer);

  let width = 0;
  let right = RIGHT_GUESS;
  let rowEls = [];
  let hover = null, hoverFrom = null;
  const ring = { x: 1, v: 0 }, dim = { x: 0, v: 0 };
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let born = [];
  let clock = 0, revealAt = 0;
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);
  const measure = kit.h('canvas').getContext('2d');

  /* ---------- geometry ---------- */
  const n = () => Math.max(1, M.rows.length);
  const H = () => plotHeight(n());
  const rowY = (i) => TOP + M.tier.pitch * (i + 0.5);
  const L = () => spineX(width);
  const R = () => Math.max(L() + 1, width - right);
  const X = (v) => { const l = L(), r = R(); return l + ((v - M.lo) / (M.hi - M.lo || 1)) * (r - l); };
  const markFont = (T, i) => (i === M.most ? `500 ${kit.labelFont(T)}` : kit.labelFont(T));

  /* The change column fits the widest change, from RIGHT_MIN to RIGHT_MAX. */
  function fitRight() {
    if (!measure || !M.rows.length) { right = RIGHT_GUESS; return; }
    let w = 0;
    M.rows.forEach((r, i) => { if (r.mark) { measure.font = markFont(tokens, i); w = Math.max(w, measure.measureText(r.mark).width); } });
    right = kit.clamp(Math.ceil(w) + CHANGE_GAP + 2, RIGHT_MIN, RIGHT_MAX);
  }

  function buildRows() {
    layer.textContent = '';
    rowEls = M.rows.map((r, i) => {
      const lab = kit.h('span', i === M.most ? 'vk-compare-lab vk-most' : 'vk-compare-lab');
      lab.textContent = r.label;
      lab.style.top = `${rowY(i) - M.tier.line / 2}px`;
      lab.style.height = lab.style.lineHeight = `${M.tier.line}px`;
      layer.appendChild(lab);
      return { lab, a: -1 };
    });
    sizeLabels();
  }
  function sizeLabels() {
    const w = Math.max(0, L() - LABEL_GAP);
    for (const e of rowEls) e.lab.style.width = `${w}px`;
  }

  function growth(i) {
    if (mode === 'none' || reduced()) return 1;
    if (born[i] === undefined) return 0;
    return Math.max(0, kit.stepSpring(clock - born[i], 0.45, 0.1));
  }

  /* ---------- drawing ---------- */
  function draw() {
    if (!width) return;
    const ctx = kit.fitCanvas(canvas, width, H());
    const T = tokens;
    if (!M.rows.length) return;
    const live = mode === 'live';
    const clipX = live && reveal < Infinity ? reveal + 3 : Infinity;
    const labelA = live && !reduced() ? kit.seg(clock - revealAt, 0, 0.3) : 1;
    const l = L(), r = R(), floor = floorY(n()), top = TOP;
    const hv = hover;
    const dimA = hv !== null ? kit.lerp(1, 0.4, dim.x) : 1;

    /* the dotted rules at each tick and the floor, arriving behind the frame's sweep */
    ctx.save();
    if (clipX < Infinity) { ctx.beginPath(); ctx.rect(0, 0, clipX, H()); ctx.clip(); }
    for (const t of M.ticks) {
      const x = Math.round(X(t)) + 0.5;
      if (Math.abs(x - l) < 2) continue;
      kit.dotted(ctx, x, floor, x, top, { gap: 5, width: 1.1, color: T.borderStrong });
    }
    ctx.fillStyle = T.borderStrong;
    ctx.fillRect(l, floor, r - l, 1);
    ctx.restore();

    /* the tick labels, centered under their ticks, each fading in once the dot has passed it */
    ctx.save();
    ctx.font = kit.labelFont(T); ctx.fillStyle = T.muted; ctx.textBaseline = 'alphabetic'; ctx.textAlign = 'left';
    let lastEnd = -Infinity;
    for (const t of M.ticks) {
      const x = X(t), text = tickText(t, M.unit), w = ctx.measureText(text).width;
      const x0 = kit.clamp(x - w / 2, 0, width - w);
      if (x0 < lastEnd + 8) continue;
      lastEnd = x0 + w;
      const a = labelA * (clipX < Infinity ? kit.seg(clipX - x, 0, 24) : 1);
      if (a <= 0) continue;
      ctx.globalAlpha = a;
      ctx.fillText(text, x0, H() - 6);
    }
    ctx.restore();

    /* the spine: fine dots from the floor to the top with an ink dot at each end */
    kit.dotAxis(ctx, T, l, top, floor);

    /* each row: the line, the earlier dot hollow and the later dot solid, then its change at the right edge */
    const page = T.rgb.page, s0 = T.rgb.s0, subtle = T.rgb.subtle, muted = T.rgb.muted;
    for (let i = 0; i < M.rows.length; i++) {
      const row = M.rows[i], y = rowY(i), most = i === M.most;
      const a = hv !== null && hv !== i ? dimA : 1;
      const xa = row.a === null ? null : X(row.a), xb = row.b === null ? null : X(row.b);
      const first = Math.min(xa ?? Infinity, xb ?? Infinity);
      if (live && born[i] === undefined && first !== Infinity && (reveal === Infinity || reveal >= first)) born[i] = clock;
      const g = growth(i);
      const lineC = most ? s0 : [...subtle.slice(0, 3), subtle[3] * 0.75];
      const thenC = most ? s0 : subtle, nowC = most ? s0 : muted;
      if (xa !== null && xb !== null && g > 0) {
        /* the line grows with the sweep, under the dots */
        const x0 = Math.min(xa, xb), x1 = Math.min(Math.max(xa, xb), clipX);
        if (x1 > x0) {
          ctx.strokeStyle = kit.rgba(lineC, lineC[3] * a); ctx.lineWidth = LINE_W; ctx.lineCap = 'butt';
          ctx.beginPath(); ctx.moveTo(x0, y); ctx.lineTo(x1, y); ctx.stroke();
        }
      }
      const shown = (x) => x !== null && x <= clipX;
      const k = kit.clamp(g * 3, 0, 1);
      if (shown(xa) && k > 0.03) {
        ctx.fillStyle = kit.rgba(page);
        ctx.strokeStyle = kit.rgba(thenC, thenC[3] * a); ctx.lineWidth = 1.5;
        ctx.beginPath(); ctx.arc(xa, y, THEN_R * k, 0, TAU); ctx.fill(); ctx.stroke();
      }
      if (shown(xb) && k > 0.03) {
        ctx.fillStyle = kit.rgba(nowC, nowC[3] * a);
        ctx.beginPath(); ctx.arc(xb, y, (most ? MOST_R : NOW_R) * k + (hv === i ? 0.3 : 0), 0, TAU); ctx.fill();
      }
      if (hv === i) {
        const at = xb !== null ? xb : xa;
        if (at !== null) {
          const ringC = most ? s0 : T.rgb.ink;
          const rad = MOST_R + 1.5 + 3.5 * ring.x;
          ctx.strokeStyle = kit.rgba(ringC, ringC[3] * 0.85); ctx.lineWidth = 1;
          ctx.beginPath(); ctx.arc(at, y, rad, 0, TAU); ctx.stroke();
        }
      }
      if (row.mark) {
        const ma = labelA * a * (clipX < Infinity ? 0 : 1);
        if (ma > 0) {
          ctx.save();
          ctx.globalAlpha = ma;
          ctx.font = markFont(T, i); ctx.fillStyle = most ? T.s0 : T.muted;
          ctx.textAlign = 'right'; ctx.textBaseline = 'middle';
          ctx.fillText(row.mark, width - 2, y + 0.5);
          ctx.restore();
        }
      }
      const e = rowEls[i];
      if (e) {
        const la = labelA * a;
        if (Math.abs(la - e.a) > 0.004) { e.a = la; e.lab.style.opacity = la >= 0.999 ? '' : la.toFixed(3); }
      }
    }
  }

  /* ---------- the readout ---------- */
  function readout() {
    const node = parts.readout;
    if (!node) return;
    if (!M.rows.length) { kit.setReadout(node, []); return; }
    const a = kit.columnLabel(M.thenCol || 'then'), b = kit.columnLabel(M.nowCol || 'now');
    if (hover === null) {
      const legend = [{ swatch: SW_THEN, label: a }, { swatch: SW_NOW, label: b }];
      const sentences = insight(M);
      if (!sentences.length) { kit.fitReadout(node, [legend]); return; }
      /* the longest sentence first, then shorter ones, then the sentence without the moments' names */
      const levels = sentences.slice().reverse().map((bits) => [...legend, kit.sentence(bits)]);
      kit.fitReadout(node, [...levels, [kit.sentence(sentences[0])]]);
      return;
    }
    const r = M.rows[hover];
    const va = kit.formatValue(r.a, M.unit), vb = kit.formatValue(r.b, M.unit);
    const change = r.change ? [{ label: r.change }] : [];
    kit.fitReadout(node, [
      [{ when: r.label }, { swatch: SW_THEN, label: a, value: va }, { swatch: SW_NOW, label: b, value: vb }, ...change],
      [{ when: r.label }, { value: `${va} to ${vb}` }, ...change],
      [{ when: r.label }, { swatch: SW_NOW, value: vb }, ...change],
      [{ when: r.label }, ...change],
    ]);
  }

  function setHover(i, from) {
    if (i === hover) { hoverFrom = from; return; }
    hover = i; hoverFrom = from;
    if (i !== null) { ring.x = reduced() ? 1 : 0; ring.v = 0; }
    readout();
    loop.wake();
  }

  /* ---------- the loop ---------- */
  function step(dt) {
    clock += dt;
    let moving = false;
    const target = hover !== null ? 1 : 0;
    if (reduced()) { ring.x = 1; ring.v = 0; dim.x = target; dim.v = 0; }
    else {
      kit.springTo(ring, 1, dt, 0.28, 0.15);
      kit.springTo(dim, target, dt, 0.2, 0);
      moving = ring.x !== 1 || dim.x !== target;
    }
    if (mode === 'live' && !reduced()) {
      if (clock - revealAt < 0.35 || reveal < Infinity) moving = true;
      for (let i = 0; i < born.length; i++) if (born[i] !== undefined && clock - born[i] < 1.2) { moving = true; break; }
    }
    draw();
    return moving;
  }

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
    if (mode === 'none') { mode = 'live'; revealAt = clock; }
    reveal = reduced() ? Infinity : x;
    rowsWait(reveal < Infinity);
    loop.wake();
  }

  /* ---------- pointer and keys ---------- */
  const rowAt = (py) => (M.rows.length ? kit.clamp(Math.floor((py - TOP) / M.tier.pitch), 0, M.rows.length - 1) : null);
  const pick = (e) => { const r = canvas.getBoundingClientRect(); return rowAt(e.clientY - r.top); };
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
  const onKey = (e) => {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const count = M.rows.length;
    if (!count) return;
    const i = hover;
    let j;
    switch (e.key) {
      case 'ArrowDown': case 'ArrowRight': j = i === null ? 0 : Math.min(count - 1, i + 1); break;
      case 'ArrowUp': case 'ArrowLeft': j = i === null ? count - 1 : Math.max(0, i - 1); break;
      case 'Home': j = 0; break;
      case 'End': j = count - 1; break;
      case 'Escape':
        if (i === null) return;
        e.preventDefault(); setHover(null, 'key'); return;
      default: return;
    }
    e.preventDefault();
    setHover(j, 'key');
  };
  const onBlur = () => { if (hoverFrom === 'key' || hoverFrom === 'touch') setHover(null, null); };
  parts.plot.addEventListener('pointermove', onMove);
  parts.plot.addEventListener('pointerdown', onDown);
  parts.plot.addEventListener('pointerleave', onLeave);
  parts.plot.addEventListener('keydown', onKey);
  parts.plot.addEventListener('blur', onBlur);

  /* ---------- setup and the handle ---------- */
  function apply() {
    M = model(out);
    fitRight();
    born = [];
    hover = null; hoverFrom = null;
    parts.plot.style.height = `${H()}px`;
    buildRows();
    kit.setLabel(parts.plot, ariaLabel(M));
    readout();
    kit.foot(parts.foot, out, opts);
    if (mode === 'live') rowsWait(reveal < Infinity);
    draw();
  }
  const stopWidth = kit.observeWidth(parts.plot, (w) => { width = w; sizeLabels(); readout(); draw(); });
  const stopTheme = kit.watchTheme(root, () => {
    const t = kit.readTokens(root);
    if (t.signature !== tokens.signature) { tokens = t; fitRight(); draw(); }
  });
  const stopDpr = kit.watchDpr(() => draw());
  const stopMotion = kit.watchReducedMotion(() => { if (reduced() && reveal < Infinity) setReveal(Infinity); else loop.wake(); });
  apply();
  if (mode === 'live') { revealAt = clock; if (reduced()) setReveal(Infinity); loop.wake(); }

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
