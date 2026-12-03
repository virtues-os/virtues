// @ts-nocheck
// Ported from the dot labs chart kit (charts/list.js in the design folder), then redrawn as the owner's v2 pick.
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* list.js: the sorted bar list. Named categories as a short list, largest first, each with its value, its share of
   the total and a bar.

   mark "list".
   - Two columns: the first is the label, the second the value, a number or null. 2 to 20 rows, drawn in the order
     the query returns them, which is largest first; the client never re-sorts what the box sent.
   - Values are written in their unit (kit.unitOf and kit.formatValue): $1,450 when the call's unit is USD or the
     value column or title is about money, 6 h 55 min for hours, 8,210 steps, or a plain number.
   - Each row is the label with its value at the right, in tabular figures, then its share of the total in a column
     of its own, then the bar under them. The label has the row's width less the value, so a long label stays
     readable; one that still does not fit ends in an ellipsis and is read whole in the readout and the figure's
     label.
   - The bar is a solid 6px bar in the primary on a gray track, with round ends. The track is the scale: the
     longest bar fills it, and bars start at zero.
   - A total and the shares are written only when the values add up: none is below zero, and neither the unit nor
     the value column or title says the values are averages, rates or shares (bpm, average, mean, per, percent).
     Otherwise the share column is left out and the bars run to the right edge.
   - At rest the readout says the total and, when the largest row is about a third of it or more, names that row:
     "$2,892 in all, Rent is half". Rest on a row, or tab to the list and use the arrow keys: the other rows dim,
     and the readout names the row, its value and its share of the total. Home and End jump to the ends and Escape
     clears it.
   - The list is never a ranking of people: no rank numbers, no "top", no medals. The tool's sentence says so, and
     the show.rs check refuses the usual shape of one.
   Height: the rows set it. Before the result arrives the block is drawn for seven rows; a result with another
   count settles it once, as the rows land. Rows are 34px apart up to 8 rows, 31px up to 12 and 28px up to 20.
   Block: readout 26 + plot (248 for seven rows) + foot 26 = 300px.

   Contract: see the top of kit.js. While a query runs past 300 ms the frame's dot runs along the last bar's track
   (box.bottom). When the rows arrive the bars fill as the frame's sweep passes, through setReveal. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'list', kinds: ['chart'], marks: ['list'] });

const MAX_ROWS = 20;
const NOMINAL = 7;             /* the rows a list is drawn for before its result says how many */
const TOP = 6, BOTTOM = 12;
const SHARE_W = 48;            /* the share column, right of the track, its gap included */
const BAR_H = 6;
/* Row pitch by count: the label's line, then the bar's center under it. */
const TIERS = Object.freeze([
  Object.freeze({ upTo: 8, pitch: 34, line: 20, bar: 26 }),
  Object.freeze({ upTo: 12, pitch: 31, line: 20, bar: 25 }),
  Object.freeze({ upTo: MAX_ROWS, pitch: 28, line: 18, bar: 22 }),
]);
/* Values that do not add up into a total: averages, rates and shares. */
const NOT_ADDITIVE = /\b(avg|average|averages|mean|median|typical|usual|rate|per|percent|percentage|share)\b|%/i;
/* The fractions the readout names in words, and how near a share has to be to one of them. */
const FRACTIONS = Object.freeze([[1 / 3, 'a third'], [1 / 2, 'half'], [2 / 3, 'two thirds'], [3 / 4, 'three quarters']]);
const NEAR = 0.015, ABOUT = 0.04;
const NAME_SHARE = 0.3;        /* the largest row is named at rest when its share is at least this */

const tierFor = (n) => TIERS.find((t) => n <= t.upTo) || TIERS[TIERS.length - 1];
const rowsIn = (input) => (input && Array.isArray(input.rows) && input.rows.length ? kit.clamp(input.rows.length, 1, MAX_ROWS) : NOMINAL);
const plotHeight = (n) => { const t = tierFor(n); return TOP + (n - 1) * t.pitch + t.bar + BOTTOM; };

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + plotHeight(rowsIn(input)) + (options.foot === false ? 0 : kit.ROWS.foot);
}

export function box(width, input) {
  const n = rowsIn(input), t = tierFor(n);
  return { left: 0, right: Math.max(1, width - SHARE_W), top: TOP + t.bar, bottom: TOP + (n - 1) * t.pitch + t.bar, width, height: plotHeight(n) };
}

const CSS = `
.vk-list .vk-list-rows { position: absolute; inset: 0; pointer-events: none; }
.vk-list .vk-list-row {
  position: absolute; left: 0; right: 0;
  display: grid; grid-template-columns: minmax(0, 1fr) auto; column-gap: 12px; align-items: baseline;
  font-family: var(--vk-sans); font-size: 13px; color: var(--vk-ink); white-space: nowrap;
}
.vk-list .vk-list-row.vk-shares { grid-template-columns: minmax(0, 1fr) auto ${SHARE_W - 12}px; }
.vk-list .vk-list-lab { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.vk-list .vk-list-val, .vk-list .vk-list-share { font-variant-numeric: lining-nums tabular-nums; }
.vk-list .vk-list-share { text-align: right; font-size: 12px; color: var(--vk-subtle); }
`;

/* ---------- the model ---------- */
function model(out) {
  const columns = Array.isArray(out && out.columns) ? out.columns : [];
  const all = Array.isArray(out && out.rows) ? out.rows : [];
  const labelCol = columns[0], valueCol = columns[1];
  const unit = kit.unitOf(out, columns.slice(0, 2));
  const rows = all.slice(0, MAX_ROWS).map((r) => {
    const raw = r ? r[valueCol] : null;
    const v = typeof raw === 'number' && Number.isFinite(raw) ? raw : null;
    const name = r ? kit.formatCell(r[labelCol]) : '';
    return { label: name || '-', value: v, text: kit.formatValue(v, unit), share: null, shareText: '' };
  });
  const values = rows.map((r) => r.value).filter((v) => v !== null);
  const max = Math.max(0, ...values);
  const total = values.reduce((s, v) => s + v, 0);
  const words = `${valueCol || ''} ${out && typeof out.title === 'string' ? out.title : ''}`;
  const additive = values.length > 1 && total > 0 && values.every((v) => v >= 0) && unit !== 'bpm' && !NOT_ADDITIVE.test(words);
  let largest = -1;
  if (additive) {
    rows.forEach((r, i) => {
      if (r.value === null) return;
      r.share = r.value / total;
      r.shareText = r.share > 0 && r.share < 0.005 ? '<1%' : `${Math.round(r.share * 100)}%`;
      if (largest < 0 || r.value > rows[largest].value) largest = i;
    });
  }
  return { columns, rows, labelCol, valueCol, unit, max, total: additive ? total : null, largest, tier: tierFor(Math.max(1, rows.length)) };
}

/* A share in words: "half", "about a third", or "41%". */
function shareWords(s) {
  for (const [f, word] of FRACTIONS) {
    if (Math.abs(s - f) <= NEAR) return word;
    if (Math.abs(s - f) <= ABOUT) return `about ${word}`;
  }
  return `${Math.round(s * 100)}%`;
}

/* The sentence at rest, shortest first: the total, then the total with the largest row when it is a third or more. */
function insight(M) {
  if (M.total === null) return [];
  const lead = [{ b: kit.formatValue(M.total, M.unit) }, ' in all'];
  const top = M.largest >= 0 ? M.rows[M.largest] : null;
  if (!top || top.share < NAME_SHARE) return [lead];
  return [lead, [...lead, `, ${top.label} is ${shareWords(top.share)}`]];
}

function ariaLabel(M) {
  if (!M.rows.length) return 'Sorted bar list with no rows';
  const what = kit.columnLabel(M.valueCol || 'value'), by = kit.columnLabel(M.labelCol || 'label').toLowerCase();
  const rows = M.rows.map((r) => `${r.label}, ${r.text}${r.shareText ? `, ${r.shareText}` : ''}`).join('; ');
  const total = M.total !== null ? ` ${kit.formatValue(M.total, M.unit)} in all.` : '';
  return `Sorted bar list of ${what} by ${by}, largest first: ${rows}.${total}`;
}

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  kit.ensureCss('list', CSS);
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-list');
  el.appendChild(root);
  let out = output || {};
  let M = model(out);
  const parts = kit.block(root, {
    plotHeight: plotHeight(rowsIn(out)), readout: true, foot: opts.foot !== false,
    hint: 'Use the arrow keys to read each row.',
  });
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  const layer = kit.h('div', 'vk-list-rows', { 'aria-hidden': 'true' });
  parts.plot.append(canvas, layer);

  let width = 0;
  let tokens = kit.readTokens(root);
  let rowEls = [];
  let hover = null, hoverFrom = null;
  const dim = { x: 0, v: 0 };
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let clock = 0, revealAt = 0;
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);

  /* ---------- geometry ---------- */
  const H = () => plotHeight(Math.max(1, M.rows.length));
  const rowTop = (i) => TOP + i * M.tier.pitch;
  const barY = (i) => rowTop(i) + M.tier.bar;
  const trackEnd = () => Math.max(BAR_H, width - (M.total !== null ? SHARE_W : 0));
  const xOf = (v) => (M.max > 0 ? kit.clamp(v, 0, M.max) / M.max : 0) * trackEnd();

  function buildRows() {
    layer.textContent = '';
    rowEls = M.rows.map((r, i) => {
      const row = kit.h('div', M.total !== null ? 'vk-list-row vk-shares' : 'vk-list-row');
      row.style.top = `${rowTop(i)}px`;
      row.style.height = row.style.lineHeight = `${M.tier.line}px`;
      const lab = kit.h('span', 'vk-list-lab');
      lab.textContent = r.label;
      const val = kit.h('span', 'vk-list-val');
      val.textContent = r.text;
      row.append(lab, val);
      if (M.total !== null) {
        const share = kit.h('span', 'vk-list-share');
        share.textContent = r.shareText;
        row.appendChild(share);
      }
      layer.appendChild(row);
      return { row, a: -1 };
    });
  }

  /* ---------- drawing ---------- */
  /* A 6px bar with round ends from x0 to x1; a bar shorter than its own height is a round dot. */
  function bar(ctx, x0, x1, y) {
    const r = BAR_H / 2;
    ctx.beginPath(); ctx.moveTo(x0 + r, y); ctx.lineTo(Math.max(x0 + r, x1 - r), y); ctx.stroke();
  }

  function draw() {
    if (!width) return;
    const height = H();
    const ctx = kit.fitCanvas(canvas, width, height);
    const T = tokens, n = M.rows.length;
    if (!n) return;
    const live = mode === 'live';
    const rx = live ? reveal : Infinity;
    const labelA = live && !reduced() ? kit.seg(clock - revealAt, 0, 0.3) : 1;
    const R = trackEnd();
    const hv = hover;
    const dimA = hv !== null ? kit.lerp(1, 0.45, dim.x) : 1;
    const P = T.rgb.s0, track = T.rgb.borderSubtle;
    ctx.lineWidth = BAR_H; ctx.lineCap = 'round';
    for (let i = 0; i < n; i++) {
      const r = M.rows[i], y = barY(i);
      const a = hv !== null && hv !== i ? dimA : 1;
      /* the track arrives behind the sweep, and the bar fills it as the sweep passes */
      const end = Math.min(R, rx + 3);
      if (end > 0) { ctx.strokeStyle = kit.rgba(track, track[3] * a); bar(ctx, 0, end, y); }
      if (r.value !== null && r.value > 0) {
        const hx = Math.min(xOf(r.value), rx + 3);
        if (hx > 0) { ctx.strokeStyle = kit.rgba(P, P[3] * a); bar(ctx, 0, hx, y); }
      }
      /* the row's words arrive with the chart, and dim with its bar */
      const e = rowEls[i];
      if (e) {
        const la = labelA * a;
        if (Math.abs(la - e.a) > 0.004) { e.a = la; e.row.style.opacity = la >= 0.999 ? '' : la.toFixed(3); }
      }
    }
  }

  /* ---------- the readout ---------- */
  function readout() {
    const node = parts.readout;
    if (!node) return;
    if (!M.rows.length) { kit.setReadout(node, []); return; }
    if (hover === null) {
      const sentences = insight(M);
      if (!sentences.length) { kit.fitReadout(node, [[{ label: kit.columnLabel(M.valueCol || 'value') }]]); return; }
      kit.fitReadout(node, sentences.slice().reverse().map((bits) => [kit.sentence(bits)]));
      return;
    }
    /* the row, its value, then its share of the total; a label too long for the line goes muted and is cut */
    const r = M.rows[hover];
    const share = r.shareText ? [{ label: `${r.shareText} of ${kit.formatValue(M.total, M.unit)}` }] : [];
    kit.fitReadout(node, [
      [{ when: r.label }, { value: r.text }, ...share],
      [{ when: r.label }, { value: r.text }],
      [{ label: r.label, value: r.text }],
    ]);
  }

  function setHover(i, from) {
    if (i === hover) { hoverFrom = from; return; }
    hover = i; hoverFrom = from;
    readout();
    loop.wake();
  }

  /* ---------- the loop: runs while rows dim or bars arrive ---------- */
  function step(dt) {
    clock += dt;
    let moving = false;
    const target = hover !== null ? 1 : 0;
    if (reduced()) { dim.x = target; dim.v = 0; }
    else {
      kit.springTo(dim, target, dt, 0.2, 0);
      moving = dim.x !== target;
    }
    if (mode === 'live' && !reduced() && (clock - revealAt < 0.35 || reveal < Infinity)) moving = true;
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
  function rowAt(py) {
    const n = M.rows.length;
    if (!n) return null;
    return kit.clamp(Math.floor((py - TOP + 2) / M.tier.pitch), 0, n - 1);
  }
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
  /* Up and down move through the rows, as left and right do. */
  const onKey = (e) => {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const n = M.rows.length;
    if (!n) return;
    const i = hover;
    let j;
    switch (e.key) {
      case 'ArrowDown': case 'ArrowRight': j = i === null ? 0 : Math.min(n - 1, i + 1); break;
      case 'ArrowUp': case 'ArrowLeft': j = i === null ? n - 1 : Math.max(0, i - 1); break;
      case 'Home': j = 0; break;
      case 'End': j = n - 1; break;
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
    hover = null; hoverFrom = null;
    parts.plot.style.height = `${H()}px`;
    buildRows();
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
