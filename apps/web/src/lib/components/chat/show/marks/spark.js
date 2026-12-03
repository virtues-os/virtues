// @ts-nocheck
// Ported from the dot labs chart kit (charts/spark.js in the design folder), then redrawn as the owner's v2 pick.
// Plain JavaScript drawn on a canvas; ShowSeries.svelte mounts it after the paragraph that quotes the figures.
// Type checking is off because the module is untyped JS, not because of an error.

/* spark.js: the sparklines. A row of small trends under the reply's sentence, one for each figure it quotes.

   It takes number.js's contract: a numbers result whose `series` field maps each figure's column to the rows that
   figure summarizes (charts/entries/number.json). The call adds mark "spark", so the client draws sparklines where
   it would otherwise make the figures open. The sentence stays plain prose: the module never touches it. It only
   reads which figures the sentence quotes, in the order it quotes them, and the unit each is quoted in.
   - Under the paragraph sits a row with one cell per figure. A cell is the figure's name over its spark, and the
     spark ends on the figure, written in its unit ("7 h 12 min", "41 min"). The cells share the row in columns of
     at least 168px, so a narrow column wraps them onto a second line.
   - A trend is a solid line through the rows, spaced by day: gray for the rows shown around the figure's rows and
     the primary for the rows the figure summarizes, ending in a dot in the primary on the last row. A stretch of
     more than three usual gaps with no rows breaks the line.
   - A figure whose series steps from one level to another (last month's level, then this week's) is a comparison.
     It gets two joined dots: a hollow gray dot for the earlier level and a dot in the primary for the latest, named
     "Against October", and it ends on the figure, signed when the figure is the difference ("+24 min").
   - The cells' heights are fixed, and nothing moves after they are laid out: resting on a spark or focusing it lays
     a small label over the name above it, out of the flow.
   - Resting on it or focusing it reads the trend in words, such as "Oct 18 to Nov 16: between 5 h 48 min and
     8 h 6 min, with no steady rise or fall. Last, Nov 16: 6 h 45 min." A comparison reads its levels: "October:
     6 h 48 min. Nov 10 to Nov 16: 7 h 12 min." Values take the unit the series' column names give, else the unit
     the figure is quoted in, and lengths are written by kit.formatDuration.
   - A spark is role img with its name, figure and that sentence as its aria-label, and it takes focus. The left
     and right arrow keys step through the rows (or the levels), a ring marks the one read and an aria-live region
     reads it; Home and End jump to the ends and Escape clears. Enter, or a click, calls onOpenRows with the
     series' ref when both are given.
   - Each spark draws itself left to right once when it mounts, 0.55 s, a little after the one before it; under
     reduced motion it is there at once.
   The row closes with the foot: "From your records" and "See the rows" for the whole result.

   mount(el, output, options) -> { update(output, patch), destroy(), plot, sparks }
     el        an empty element right after the paragraph. The row is drawn here.
     output    the numbers result with `series`, and mark "spark".
     options   reply, figures and the shared options, exactly as number.js reads them: the figures are the
               [data-vk-figure] elements in the reply, or the `figures` option, or found in the reply's text by value.
     sparks    the spark elements drawn, one per figure; none when the reply quotes no figure that has a series.
   Heights: nothing is drawn where the call sits, so blockHeight is 0. A row of sparks is rowHeight(): the 16px
   name, a 4px gap and the 34px spark, then the 26px foot. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'spark', kinds: ['numbers'], marks: ['spark'] });

const H = 34, NAME_H = 16, NAME_GAP = 4;
const W_TREND = 120, W_PAIR = 104;
const LINE_W = 1.5, END_R = 2.5;
const PAIR = Object.freeze({ x0: 10, x1: 100, hi: 12, lo: 22, early: 3.5, late: 4 });
const DRAW_S = 0.55, STAGGER = 0.12;
const TAU = Math.PI * 2;
const HINT_KEYS = 'Use the left and right arrow keys to read each row.';
const HINT_ROWS = ' Press Enter to see the rows.';

export function blockHeight() {
  return 0;
}

export function rowHeight(options = {}) {
  return NAME_H + NAME_GAP + H + (options.foot === false ? 0 : kit.ROWS.foot);
}

export function box(width = W_TREND) {
  return { left: 1.5, right: width - END_R - 1.5, top: END_R + 2.5, bottom: H - END_R - 2.5, width, height: H };
}

/* ---------- the series, as number.js reads it ---------- */

function dayNumber(v) {
  const [y, m, d] = String(v).split('-').map(Number);
  return Math.round(Date.UTC(y, m - 1, d) / 864e5);
}

const num = (v) => (typeof v === 'number' && Number.isFinite(v) ? v : null);

function seriesModel(s) {
  const columns = Array.isArray(s && s.columns) ? s.columns : [];
  const rows = Array.isArray(s && s.rows) ? s.rows : [];
  const xKey = columns[0];
  const vKey = columns.slice(1).find((c) => c !== 'figure') || null;
  const fKey = columns.includes('figure') ? 'figure' : null;
  const xs = rows.map((r) => r[xKey]);
  const dates = rows.length > 0 && kit.isDateColumn(xs) && xs.every((v) => typeof v === 'string');
  const slot = dates ? (() => { const d = xs.map(dayNumber), f = Math.min(...d); return d.map((x) => x - f); })() : rows.map((_, i) => i);
  const values = rows.map((r) => num(r[vKey]));
  const levels = rows.map((r) => (fKey ? num(r[fKey]) : null));
  const order = rows.map((_, i) => i).sort((a, b) => slot[a] - slot[b]);
  const marks = order.filter((i) => values[i] !== null);
  /* runs of one level in slot order: one run is a trend's figure rows, two or more make a comparison */
  const runs = [];
  for (const i of order) {
    const lv = levels[i];
    if (lv === null) continue;
    const last = runs[runs.length - 1];
    if (last && Math.abs(last.level - lv) <= Math.max(1e-9, Math.abs(lv) * 1e-6)) last.rows.push(i);
    else runs.push({ level: lv, rows: [i] });
  }
  const lo = marks.length ? Math.min(...marks.map((i) => values[i])) : 0;
  const hi = marks.length ? Math.max(...marks.map((i) => values[i])) : 1;
  const span = marks.length ? slot[marks[marks.length - 1]] - slot[marks[0]] : 0;
  /* the usual distance between rows, in slots; a stretch of more than three of it breaks the line */
  const gaps = marks.slice(1).map((i, k) => slot[i] - slot[marks[k]]).sort((a, b) => a - b);
  const gap = gaps.length ? Math.max(1, gaps[Math.floor(gaps.length / 2)]) : 1;
  return { columns, rows, xKey, vKey, xs, dates, slot, values, levels, marks, runs, lo, hi, span, gap, ref: s && s.ref };
}

/* ---------- figures in plain prose, found by their value (number.js's matcher) ---------- */

/* ---------- values in words ---------- */

const KIT_UNITS = ['hours', 'minutes', 'dollars', 'steps', 'bpm'];
/* kit.formatValue, with a percent written against its number and a word made singular for 1 */
function formatIn(v, unit) {
  if (!Number.isFinite(v)) return '-';
  if (unit === '%') return `${kit.formatNumber(v)}%`;
  if (unit && !KIT_UNITS.includes(unit) && Math.abs(v) === 1) return `${kit.formatNumber(v)} ${unit.replace(/s$/, '')}`;
  return kit.formatValue(v, unit);
}
/* a difference, with its sign: +24 min, +$120, -3 */
function formatSigned(v, unit) {
  if (unit === 'hours') return kit.formatDuration(v * 60, { signed: true });
  if (unit === 'minutes') return kit.formatDuration(v, { signed: true });
  const text = formatIn(Math.abs(v), unit);
  return v > 0 ? `+${text}` : v < 0 ? `−${text}` : text;
}
/* a difference in the series' unit, written in the figure's */
function convert(v, from, to) {
  if (from === 'hours' && to === 'minutes') return v * 60;
  if (from === 'minutes' && to === 'hours') return v / 60;
  return v;
}

function trend(M, fmt) {
  const P = M.marks;
  if (P.length < 2) return '';
  const fx = (i) => kit.formatX(M.xs[i], M.dates);
  const first = P[0], last = P[P.length - 1];
  const xs = P.map((i) => M.slot[i]), ys = P.map((i) => M.values[i]);
  const n = P.length, mx = xs.reduce((a, b) => a + b, 0) / n, my = ys.reduce((a, b) => a + b, 0) / n;
  let sxx = 0, sxy = 0, syy = 0;
  for (let k = 0; k < n; k++) { sxx += (xs[k] - mx) ** 2; sxy += (xs[k] - mx) * (ys[k] - my); syy += (ys[k] - my) ** 2; }
  const slope = sxx ? sxy / sxx : 0;
  const sd = Math.sqrt(syy / n);
  const change = slope * (xs[n - 1] - xs[0]);
  const lowest = P.reduce((a, i) => (M.values[i] < M.values[a] ? i : a), P[0]);
  const highest = P.reduce((a, i) => (M.values[i] > M.values[a] ? i : a), P[0]);
  const range = `${fx(first)} to ${fx(last)}`;
  const tail = `Last, ${fx(last)}: ${fmt(M.values[last])}.`;
  if (sd === 0) return `${range}: ${fmt(M.values[first])} on every row. ${tail}`;
  if (Math.abs(change) < 0.6 * sd) return `${range}: between ${fmt(M.values[lowest])} and ${fmt(M.values[highest])}, with no steady rise or fall. ${tail}`;
  const a = my + slope * (xs[0] - mx), b = my + slope * (xs[n - 1] - mx);
  return `${range}: ${change > 0 ? 'rising' : 'falling'}, from about ${fmt(a)} to about ${fmt(b)}. ${tail}`;
}

function sparkCss() {
  return `
.vk.vk-spark-root{margin:2px 0 14px}
.vk-spark-row{display:grid;grid-template-columns:repeat(auto-fill,minmax(168px,1fr));gap:10px 24px}
.vk-spark-cell{display:flex;flex-direction:column;gap:${NAME_GAP}px;min-width:0}
.vk-spark-name{height:${NAME_H}px;font-size:12px;line-height:${NAME_H}px;color:var(--vk-muted);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.vk-spark-line{display:flex;align-items:center;gap:8px;height:${H}px;min-width:0}
.vk-spark{position:relative;flex:0 1 ${W_TREND}px;min-width:40px;height:${H}px;border-radius:2px;outline:none;-webkit-tap-highlight-color:transparent;user-select:none;-webkit-user-select:none}
.vk-spark.vk-spark-pair{flex-basis:${W_PAIR}px}
.vk-spark.vk-spark-rows{cursor:pointer}
.vk-spark:focus-visible{outline:2px solid var(--vk-focus);outline-offset:2px}
.vk-spark>canvas{position:absolute;left:0;top:0;display:block}
.vk-spark-value{flex:none;font-size:12px;line-height:16px;color:var(--vk-ink);font-variant-numeric:tabular-nums;white-space:nowrap}
.vk-spark-tip{position:absolute;left:0;bottom:calc(100% + 8px);z-index:3;width:max-content;max-width:300px;margin:0;padding:5px 9px;border:1px solid var(--vk-border);border-radius:var(--vk-radius-sm);background:var(--vk-background);color:var(--vk-ink);font-family:var(--vk-sans);font-style:normal;font-weight:400;font-size:13px;line-height:18px;letter-spacing:normal;white-space:normal;text-align:left;font-variant-numeric:tabular-nums;pointer-events:none;visibility:hidden;opacity:0;transform:translateY(2px);transition:opacity .16s cubic-bezier(.2,0,0,1),transform .16s cubic-bezier(.2,0,0,1),visibility 0s linear .16s}
.vk-spark-tip.vk-on{visibility:visible;opacity:1;transform:none;transition:opacity .16s cubic-bezier(.2,0,0,1),transform .16s cubic-bezier(.2,0,0,1),visibility 0s}
@media (prefers-reduced-motion: reduce){.vk-spark-tip,.vk-spark-tip.vk-on{transition:none;transform:none}}`;
}

/* ---------- the component ---------- */

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  kit.ensureCss('spark', sparkCss());
  let opts = { ...options };
  let out = output || {};
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());

  const root = kit.h('div', 'vk vk-spark-root');
  const row = kit.h('div', 'vk-spark-row');
  const foot = opts.foot === false ? null : kit.h('div', 'vk-foot');
  const live = kit.h('span', 'vk-sr', { 'aria-live': 'polite', 'aria-atomic': 'true' });
  const hintKeys = kit.h('span', 'vk-sr', { id: kit.uid('vk-spark-hint') });
  hintKeys.textContent = HINT_KEYS;
  const hintRows = kit.h('span', 'vk-sr', { id: kit.uid('vk-spark-hint') });
  hintRows.textContent = HINT_KEYS + HINT_ROWS;
  for (const part of [row, foot, live, hintKeys, hintRows]) if (part) root.appendChild(part);
  el.appendChild(root);

  let tokens = kit.readTokens(root);
  let sparks = [];     /* { column, M, pair, points, fmt, words, cell, el, canvas, tip, value, w, born, focus, show, from, stop } */
  let clock = 0;
  const loop = kit.loop(step);

  /* ---------- finding the figures the sentence quotes, without touching it ---------- */
  const seriesOf = (column) => (out && out.series && out.series[column]) || null;
  const prose = () => (opts.reply && opts.reply.nodeType === 1 ? opts.reply : null);
  function resolveColumn(v) {
    if (typeof v !== 'string' || !v) return null;
    if (seriesOf(v)) return v;
    if (/^\d+$/.test(v)) { const c = (out.columns || [])[Number(v) - 1]; return c && seriesOf(c) ? c : null; }
    return null;
  }
  /* Each figure as { column, text }, in the order the sentence quotes them. */
  function findFigures() {
    const f = opts.figures, reply = prose();
    const marked = reply ? [...reply.querySelectorAll('[data-vk-figure]')] : [];
    const fromEls = (els) => els.filter((e) => e && e.nodeType === 1)
      .map((e) => ({ column: resolveColumn(e.getAttribute('data-vk-figure')), text: e.textContent.trim() }));
    let list = [];
    if (Array.isArray(f)) list = fromEls(f);
    else if (marked.length && !(f && typeof f === 'object')) list = fromEls(marked);
    else if (reply) {
      const text = reply.textContent || '';
      const taken = [];
      const free = (at, end) => !taken.some(([a, z]) => at < z && end > a);
      const row0 = (out.rows || [])[0] || {};
      for (const column of out.columns || []) {
        if (!seriesOf(column)) continue;
        let at = -1, said = '';
        if (f && typeof f === 'object') {
          said = f[column] === undefined ? '' : String(f[column]);
          at = said ? text.indexOf(said) : -1;
        } else if (typeof row0[column] === 'number') {
          const hit = kit.figureCandidates(text).find((c) => free(c.at, c.end) && c.values.some((v) => kit.sameValue(v, row0[column])));
          if (hit) { at = hit.at; said = text.slice(hit.at, hit.end); }
        }
        if (at < 0 || !free(at, at + said.length)) continue;
        taken.push([at, at + said.length]);
        list.push({ column, text: said, at });
      }
      list.sort((a, b) => a.at - b.at);
    }
    const seen = new Set();
    return list.filter((g) => g.column && !seen.has(g.column) && seen.add(g.column));
  }

  /* ---------- building the row ---------- */
  function build() {
    clear();
    const row0 = (out.rows || [])[0] || {};
    for (const g of findFigures()) {
      const M = seriesModel(seriesOf(g.column));
      if (!M.vKey) continue;
      const pair = M.runs.length > 1;
      if (!pair && M.marks.length < 2) continue;
      const figure = num(row0[g.column]);
      const figUnit = kit.figureUnit(g.text, figure) || null;
      const unit = kit.unitOf(null, M.columns) || figUnit;
      const fmt = (v) => formatIn(v, unit);
      let name, value, words, points;
      if (pair) {
        const first = M.runs[0], last = M.runs[M.runs.length - 1];
        const runName = (r) => kit.windowName(r.rows.map((i) => M.xs[i]), M.dates);
        name = `Against ${runName(first)}`;
        const diff = convert(last.level - first.level, unit, figUnit || unit);
        const isDiff = figure !== null && Math.abs(Math.abs(figure) - Math.abs(diff)) <= Math.max(Math.abs(diff) * 0.02, 1e-6);
        value = figure === null ? fmt(last.level) : isDiff ? formatSigned(Math.sign(diff) * Math.abs(figure), figUnit || unit) : formatIn(figure, figUnit || unit);
        points = M.runs.map((r) => ({ when: runName(r), v: r.level }));
        words = points.map((p) => `${p.when}: ${fmt(p.v)}.`).join(' ');
      } else {
        name = kit.columnLabel(g.column);
        value = figure === null ? fmt(M.values[M.marks[M.marks.length - 1]]) : formatIn(figure, figUnit || unit);
        points = M.marks.map((i) => ({ when: kit.formatX(M.xs[i], M.dates), v: M.values[i] }));
        words = trend(M, fmt);
      }
      const rows = !!(M.ref && typeof opts.onOpenRows === 'function');
      const cell = kit.h('div', 'vk-spark-cell');
      const nameEl = kit.h('div', 'vk-spark-name', { 'aria-hidden': 'true' });
      nameEl.textContent = name;
      const line = kit.h('div', 'vk-spark-line');
      const sp = kit.h('span', `vk-spark${pair ? ' vk-spark-pair' : ''}${rows ? ' vk-spark-rows' : ''}`, {
        role: 'img', tabindex: '0', 'aria-label': ariaLabel(M, name, value, words, pair),
        'aria-describedby': (rows ? hintRows : hintKeys).id,
      });
      const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
      const tip = kit.h('span', 'vk-spark-tip', { 'aria-hidden': 'true' });
      sp.append(canvas, tip);
      const valueEl = kit.h('span', 'vk-spark-value', { 'aria-hidden': 'true' });
      valueEl.textContent = value;
      line.append(sp, valueEl);
      cell.append(nameEl, line);
      row.appendChild(cell);
      const S = { column: g.column, M, pair, points, fmt, words, cell, el: sp, canvas, tip, value: valueEl, rows, w: 0,
        born: clock + sparks.length * STAGGER, focus: null, show: false, from: null };
      wire(S);
      sparks.push(S);
    }
    if (foot) kit.foot(foot, out, opts);
    root.style.display = sparks.length ? '' : 'none';
    loop.wake();
  }

  function ariaLabel(M, name, value, words, pair) {
    if (pair) return `${name}, ${value}. ${words}`;
    const what = kit.columnLabel(M.vKey || 'value');
    const inFig = M.marks.filter((i) => M.levels[i] !== null);
    const fx = (i) => kit.formatX(M.xs[i], M.dates);
    const own = inFig.length && inFig.length < M.marks.length
      ? ` The rows the figure sums up, ${fx(inFig[0])} to ${fx(inFig[inFig.length - 1])}, are drawn in the accent.`
      : '';
    return `${name}, ${value}. Sparkline of ${what.charAt(0).toLowerCase() + what.slice(1)}. ${words}${own}`;
  }

  function wire(S) {
    const show = (on, from) => {
      S.show = on; S.from = on ? from : null;
      if (on) { tipText(S); placeTip(S); }
      S.tip.classList.toggle('vk-on', on);
    };
    const onEnter = (e) => { if (e.pointerType !== 'touch') show(true, 'pointer'); };
    const onLeave = (e) => { if (e.pointerType !== 'touch' && S.from === 'pointer' && document.activeElement !== S.el) show(false); };
    const onDown = (e) => {
      if (e.pointerType !== 'touch') return;
      if (S.show && S.from === 'touch') show(false); else show(true, 'touch');
    };
    const onClick = () => { if (S.rows) opts.onOpenRows(S.M.ref); };
    const onFocus = () => show(true, 'focus');
    const onKey = (e) => { if (e.key === 'Enter' && S.rows) { e.preventDefault(); opts.onOpenRows(S.M.ref); } };
    S.el.addEventListener('pointerenter', onEnter);
    S.el.addEventListener('pointerleave', onLeave);
    S.el.addEventListener('pointerdown', onDown);
    S.el.addEventListener('click', onClick);
    S.el.addEventListener('focus', onFocus);
    S.el.addEventListener('keydown', onKey);
    const stopKeys = kit.keyNav(S.el, {
      count: () => S.points.length,
      get: () => S.focus,
      set: (k, why) => {
        if (why === 'blur') { S.focus = null; show(false); draw(S); return; }
        S.focus = k;
        if (k === null) { live.textContent = ''; show(true, 'focus'); draw(S); return; }
        live.textContent = reading(S, k);
        show(true, 'key');
        draw(S);
      },
      page: 7,
    });
    const stopWidth = kit.observeWidth(S.el, (w) => { S.w = w; draw(S); });
    S.stop = () => {
      stopKeys(); stopWidth();
      S.el.removeEventListener('pointerenter', onEnter);
      S.el.removeEventListener('pointerleave', onLeave);
      S.el.removeEventListener('pointerdown', onDown);
      S.el.removeEventListener('click', onClick);
      S.el.removeEventListener('focus', onFocus);
      S.el.removeEventListener('keydown', onKey);
    };
  }

  const reading = (S, k) => `${S.points[k].when}: ${S.fmt(S.points[k].v)}`;
  function tipText(S) {
    const text = S.focus !== null ? reading(S, S.focus) : S.words;
    if (S.tip.textContent !== text) S.tip.textContent = text;
  }

  /* The label sits over the name above the spark and stays inside the row. */
  function placeTip(S) {
    S.tip.style.left = '0px';
    const bound = row.getBoundingClientRect();
    const sr = S.el.getBoundingClientRect(), tr = S.tip.getBoundingClientRect();
    let shift = 0;
    if (tr.right > bound.right) shift = bound.right - tr.right;
    if (sr.left + shift < bound.left) shift = bound.left - sr.left;
    S.tip.style.left = `${Math.round(shift)}px`;
  }

  /* ---------- drawing ---------- */
  function progress(S) {
    if (reduced()) return 1;
    return kit.ease.out(kit.seg(clock - S.born, 0, DRAW_S));
  }

  /* Where each point sits: a trend's rows by day across the spark, a comparison's levels at two fixed places. */
  function layout(S) {
    const M = S.M, w = S.w;
    if (S.pair) {
      const n = S.points.length;
      const x1 = Math.min(PAIR.x1, w - PAIR.late - 1.5);
      const lo = Math.min(...S.points.map((p) => p.v)), hi = Math.max(...S.points.map((p) => p.v));
      return S.points.map((p, k) => ({
        x: PAIR.x0 + (n > 1 ? k / (n - 1) : 0) * (x1 - PAIR.x0),
        y: hi === lo ? (PAIR.hi + PAIR.lo) / 2 : PAIR.lo - ((p.v - lo) / (hi - lo)) * (PAIR.lo - PAIR.hi),
      }));
    }
    const b = box(w), P = M.marks, span = M.span || 1;
    return P.map((i) => ({
      x: b.left + ((M.slot[i] - M.slot[P[0]]) / span) * (b.right - b.left),
      y: M.hi === M.lo ? (b.top + b.bottom) / 2 : b.bottom - ((M.values[i] - M.lo) / (M.hi - M.lo)) * (b.bottom - b.top),
    }));
  }

  function draw(S) {
    if (!S.w) return;
    const ctx = kit.fitCanvas(S.canvas, S.w, H);
    const T = tokens, M = S.M;
    const pts = layout(S);
    const end = pts[pts.length - 1];
    const p = progress(S);
    const clipX = pts[0].x + p * (end.x - pts[0].x + END_R + 2) + 0.5;
    const endG = reduced() ? 1 : kit.clamp(kit.stepSpring(clock - S.born - DRAW_S * 0.85, 0.3, 0.25), 0, 1.25);
    ctx.save();
    ctx.beginPath(); ctx.rect(0, 0, clipX, H); ctx.clip();
    ctx.lineWidth = LINE_W; ctx.lineJoin = 'round'; ctx.lineCap = 'round';
    if (S.pair) {
      /* two joined dots: the earlier levels hollow and gray, the latest filled in the primary */
      ctx.strokeStyle = T.subtle;
      ctx.beginPath(); pts.forEach((q, k) => (k ? ctx.lineTo(q.x, q.y) : ctx.moveTo(q.x, q.y))); ctx.stroke();
      ctx.fillStyle = T.page;
      for (const q of pts.slice(0, -1)) { ctx.beginPath(); ctx.arc(q.x, q.y, PAIR.early, 0, TAU); ctx.fill(); ctx.stroke(); }
    } else {
      /* the line: gray between the rows around the figure's, the primary from the figure's first row on */
      const P = M.marks;
      const paths = { out: new Path2D(), in: new Path2D() };
      for (let k = 1; k < P.length; k++) {
        if (M.slot[P[k]] - M.slot[P[k - 1]] > 3 * M.gap) continue;
        const path = M.levels[P[k - 1]] !== null ? paths.in : paths.out;
        path.moveTo(pts[k - 1].x, pts[k - 1].y); path.lineTo(pts[k].x, pts[k].y);
      }
      ctx.strokeStyle = kit.rgba(T.rgb.subtle, T.rgb.subtle[3] * 0.85); ctx.stroke(paths.out);
      ctx.strokeStyle = T.primary; ctx.stroke(paths.in);
    }
    ctx.restore();
    if (endG > 0) {
      ctx.fillStyle = T.primary;
      ctx.beginPath(); ctx.arc(end.x, end.y, (S.pair ? PAIR.late : END_R) * endG, 0, TAU); ctx.fill();
    }
    if (S.focus !== null) {
      const q = pts[S.focus];
      ctx.lineWidth = 1;
      ctx.strokeStyle = kit.rgba(T.rgb.ink, T.rgb.ink[3] * 0.9);
      ctx.beginPath(); ctx.arc(q.x, q.y, (S.pair ? PAIR.late : END_R) + 2, 0, TAU); ctx.stroke();
    }
    /* the figure sits level with the dot it ends on */
    const shift = `translateY(${Math.round(kit.clamp(end.y - H / 2, -9, 9))}px)`;
    if (S.value.style.transform !== shift) S.value.style.transform = shift;
  }

  /* ---------- the loop: runs only while a spark draws itself ---------- */
  function step(dt) {
    clock += dt;
    let moving = false;
    for (const S of sparks) {
      draw(S);
      if (!reduced() && clock - S.born < DRAW_S + 0.6) moving = true;
    }
    return moving;
  }

  /* ---------- teardown ---------- */
  function clear() {
    for (const S of sparks) { S.stop(); S.cell.remove(); }
    sparks = [];
    live.textContent = '';
  }

  const stopTheme = kit.watchTheme(root, () => {
    const t = kit.readTokens(root);
    if (t.signature !== tokens.signature) { tokens = t; for (const S of sparks) draw(S); }
  });
  const stopDpr = kit.watchDpr(() => { for (const S of sparks) draw(S); });
  const stopMotion = kit.watchReducedMotion(() => loop.wake());
  build();

  return {
    get plot() { return sparks.length ? sparks[0].el : null; },
    get sparks() { return sparks.map((S) => S.el); },
    update(next, patch) {
      if (patch) opts = { ...opts, ...patch };
      out = next || {};
      build();
    },
    destroy() {
      loop.stop(); stopTheme(); stopDpr(); stopMotion();
      clear();
      root.remove();
    },
  };
}
