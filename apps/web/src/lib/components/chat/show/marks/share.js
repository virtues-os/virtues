// @ts-nocheck
// Ported from the dot labs chart kit (charts/share.js in the design folder), then redrawn as the owner's v4 pick.
// Plain JavaScript drawn on a canvas; Show.svelte mounts it through ShowMark.svelte.
// Type checking is off because the module is untyped JS, not because of an error.

/* share.js: the 100% bar. One bar split into the shares of a whole, each part named on the bar or just under it.

   mark "share". It does the job of a pie or a donut and reads more exactly, because shares are compared as lengths
   along one line rather than as angles.
   - Two columns: the first is the label, the second the value, a number. 2 to 8 rows, drawn left to right in the
     order the query returns them. Each value is drawn as its share of the rows' total; a null counts as 0.
   - The leftover part is found by its name: Elsewhere, Other, Everything else, The rest, Unknown, Uncategorized
     and the like. It is drawn last whatever its place in the rows, as a dot screen of subtle ink (kit.dotScreen),
     so a gray that would be hard to look at reads as texture. With no leftover, every part is solid.
   - The other parts are solid tints of the primary, darkest first, mixed toward the page, so the parts are told
     apart by strength and never by a second hue. 2px of page separate them.
   - A part is named on the bar with its share, "Home 56%", in the page color or ink, whichever stands out more on
     its tint. The leftover's name sits on a chip of the page color over its dots. A part too narrow for its name
     points down to it with a dotted line: the names below stand on a staircase, the leftmost lowest, so no
     pointer crosses a name. A part of a quarter or more is always named on the bar, its name cut short if it has
     to be, so the block's height is set by the rows alone: one step of the staircase for each part under a
     quarter.
   - The percents are rounded so they add up to 100; a part under half a percent reads "<1%".
   - At rest the readout says the shares in a sentence: the largest part, the parts between, and the leftover, as
     "Home 56% · the three named places 18% · elsewhere 26%". With no leftover it names the largest parts and puts
     the rest together, as "Home 56% · Work 30% · the other two 14%".
   - Rest on a part or its name, or tab to the bar and use the arrow keys: the other parts dim, two ink dots
     joined by fine dots mark the part's span over the bar, and the readout names it with its share and its value
     in its unit, as "The allotment  8%  Waking hours 9 h 30 min". Home and End jump to the ends and Escape clears
     it.
   - A short spine of fine dots with an ink dot at its top and its foot stands at the bar's left end (kit.dotAxis).
     While the query runs the frame's dot runs the bar's lower edge; the bar fills as the frame's sweep passes and
     each part's name arrives with it.
   Height: the parts under a quarter set it. Before the result arrives the block is drawn for three of them.
   Block: readout 26 + plot (50 + 30 + 18 a step after the first, 116 for three) + foot 26.

   Contract: see the top of kit.js. */
import * as kit from './kit.js';

export const meta = Object.freeze({ name: 'share', kinds: ['chart'], marks: ['share'] });

const MAX_PARTS = 8;
const NOMINAL_STEPS = 3;       /* the staircase a share bar is drawn for before its result says how many */
const SMALL = 0.25;            /* a part under this share may need a step of the staircase */
const BAR_TOP = 10, BAR_H = 40;
const SPINE_X = 2;             /* the spine at the bar's left end */
const BAR_L = 8;               /* the bar starts here */
const RIGHT = 2;
const GAP = 2;                 /* page between two parts */
const INSIDE = 10;             /* a name on the bar starts this far into its part */
const CHIP_PAD = 6, CHIP_H = 20, CHIP_R = 4;
const POINTER_TOP = 4;         /* a pointer starts this far under the bar */
const STEP_FIRST = 24, STEP = 18; /* the first name's baseline under the bar, and each step down */
const POINTER_END = 13;        /* a pointer stops this far above its name's baseline */
const NAME_GAP = 4;            /* between a pointer and its name */
const FOOT_ROOM = 6;           /* under the lowest name */
const MARK_Y = BAR_TOP - 5;    /* the span you rest on is marked here, over the bar */
const TINT_MAX = 0.75, TINT_CURVE = 1.2;
const NAME_SHORT = 16;          /* the longest name the readout keeps whole in a narrow column */
/* the leftover's screen: subtle ink at 70% on a ground three quarters of the way from the page to the subtle border */
const DOT_INK = 0.7, GROUND = 0.75;
const TAU = Math.PI * 2;
/* the names a leftover part goes by */
const LEFTOVER = /^(elsewhere|everywhere else|somewhere else|anywhere else|other|others|other places|all others?|everything else|the rest|rest|unknown|uncategori[sz]ed|not categori[sz]ed|unassigned|unlabell?ed|unaccounted( for)?|misc|miscellaneous)$/;
const COUNT_WORDS = Object.freeze(['', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight']);
/* label columns too general to stand in a sentence ("the three named labels") */
const GENERIC = /^(label|name|names|part|parts|group|key|kind|type|bucket|item|items|x|value|category_name)$/;

const isLeftover = (label) => LEFTOVER.test(String(label || '').trim().toLowerCase().replace(/[.:!]+$/, ''));
const stepsFor = (rows) => rows.filter((r) => r.value > 0 && r.share < SMALL).length;

/* The parts in drawing order, with their shares and percents: the leftover, if any, moves to the end. */
function partsOf(out) {
  const columns = Array.isArray(out && out.columns) ? out.columns : [];
  const all = Array.isArray(out && out.rows) ? out.rows : [];
  const labelCol = columns[0], valueCol = columns[1];
  let parts = all.slice(0, MAX_PARTS).map((r) => {
    const raw = r ? r[valueCol] : null;
    const v = typeof raw === 'number' && Number.isFinite(raw) && raw > 0 ? raw : 0;
    const name = r ? kit.formatCell(r[labelCol]) : '';
    return { label: name || '-', value: v, raw: typeof raw === 'number' && Number.isFinite(raw) ? raw : null, leftover: false };
  });
  let lo = -1;
  parts.forEach((p, i) => { if (isLeftover(p.label)) lo = i; });
  if (lo >= 0) {
    const left = parts[lo];
    left.leftover = true;
    parts = parts.filter((p, i) => i !== lo).concat([left]);
  }
  const total = parts.reduce((a, p) => a + p.value, 0);
  const shares = parts.map((p) => (total > 0 ? p.value / total : 0));
  const pct = total > 0 ? percents(shares) : parts.map(() => 0);
  parts.forEach((p, i) => { p.share = shares[i]; p.pct = pct[i]; p.pctText = p.value > 0 && pct[i] === 0 ? '<1%' : `${pct[i]}%`; });
  return { columns, parts, labelCol, valueCol, total };
}

const stepsIn = (input) => (input && Array.isArray(input.rows) && input.rows.length ? stepsFor(partsOf(input).parts) : NOMINAL_STEPS);
const plotHeight = (steps) => BAR_TOP + BAR_H + (steps > 0 ? STEP_FIRST + (steps - 1) * STEP + FOOT_ROOM : 10);

export function blockHeight(input, options = {}) {
  return kit.ROWS.readout + plotHeight(stepsIn(input)) + (options.foot === false ? 0 : kit.ROWS.foot);
}

export function box(width, input) {
  return { left: SPINE_X, right: Math.max(SPINE_X + 1, width - RIGHT), top: BAR_TOP, bottom: BAR_TOP + BAR_H, width, height: plotHeight(stepsIn(input)) };
}

/* ---------- the model ---------- */

/* Whole percents that add up to 100: each share's floor, then the largest remainders get the leftover points. */
function percents(shares) {
  const raw = shares.map((s) => s * 100);
  const out = raw.map(Math.floor);
  let left = 100 - out.reduce((a, b) => a + b, 0);
  const order = raw.map((v, i) => i).sort((a, b) => (raw[b] - out[b]) - (raw[a] - out[a]));
  for (let k = 0; k < order.length && left > 0; k++, left--) out[order[k]] += 1;
  return out;
}

function model(out) {
  const M = partsOf(out);
  M.unit = kit.unitOf(out, M.columns);
  M.steps = stepsFor(M.parts);
  /* each named part's tint toward the page, darkest first */
  const named = M.parts.filter((p) => !p.leftover);
  named.forEach((p, i) => { p.tint = named.length > 1 ? TINT_MAX * (i / (named.length - 1)) ** TINT_CURVE : 0; });
  return M;
}

/* The plural a label column stands for in the readout ("places"), or '' when it is too general to say. */
function nounOf(column) {
  const c = String(column || '').trim().toLowerCase();
  if (!/^[a-z]{3,14}$/.test(c) || GENERIC.test(c)) return '';
  if (/[^aeiou]y$/.test(c)) return `${c.slice(0, -1)}ies`;
  if (/(s|x|z|ch|sh)$/.test(c)) return `${c}es`;
  return `${c}s`;
}
/* A leftover's name mid-sentence: "Elsewhere" becomes "elsewhere"; a name with capitals inside stays. */
const lower = (s) => (/^[A-Z][a-z' ]*$/.test(s) ? s.charAt(0).toLowerCase() + s.slice(1) : s);
const sumPct = (ps) => ps.reduce((a, p) => a + p.pct, 0);

/* The readout's sentence at rest, as pieces: [name, percent] pairs. The whole sentence comes first; the shorter
   forms are for a narrow column. */
function restSentences(M) {
  const live = M.parts.filter((p) => p.value > 0);
  if (!live.length) return [];
  const named = live.filter((p) => !p.leftover).sort((a, b) => b.value - a.value);
  const left = live.find((p) => p.leftover) || null;
  const pair = (name, pct) => [name, `${pct}%`];
  const forms = [];
  if (left) {
    const lead = named[0] || null, rest = named.slice(1);
    const head = lead ? [pair(lead.label, lead.pct)] : [];
    const tail = [pair(lower(left.label), left.pct)];
    const noun = nounOf(M.labelCol), n = COUNT_WORDS[rest.length] || String(rest.length);
    const middle = rest.length === 1 ? [pair(rest[0].label, rest[0].pct)]
      : rest.length > 1 ? [pair(noun ? `the ${n} named ${noun}` : `the other ${n}`, sumPct(rest))] : [];
    forms.push([...head, ...middle, ...tail]);
  } else {
    if (named.length <= 3) forms.push(named.map((p) => pair(p.label, p.pct)));
    else {
      const others = named.slice(2), n = COUNT_WORDS[others.length] || String(others.length);
      forms.push([pair(named[0].label, named[0].pct), pair(named[1].label, named[1].pct), pair(`the other ${n}`, sumPct(others))]);
    }
  }
  /* a narrow column cuts the long names short and keeps every share, so the sentence still adds up to the whole */
  forms.push(forms[0].map(([name, pct]) => [name.length > NAME_SHORT ? `${name.slice(0, NAME_SHORT - 1).trimEnd()}…` : name, pct]));
  return forms;
}

function ariaLabel(M) {
  if (!M.parts.length) return '100% bar with no rows';
  if (!(M.total > 0)) return `100% bar of ${kit.columnLabel(M.valueCol || 'value')}, with nothing to divide`;
  const what = kit.columnLabel(M.valueCol || 'value'), by = kit.columnLabel(M.labelCol || 'label').toLowerCase();
  const left = M.parts.find((p) => p.leftover && p.value > 0);
  return `100% bar of ${what} by ${by}: ${M.parts.map((p) => `${p.label}, ${p.pctText}`).join('; ')}.${left ? ` ${left.label} is drawn last, as a screen of dots.` : ''}`;
}

const sentence = (pairs) => kit.sentence(pairs.flatMap(([name, pct], i) => [`${i ? ' · ' : ''}${name} `, { b: pct }]));

/* Relative luminance of [r, g, b, a] laid over a page, for picking a name's color on a tint. */
function luminance(c) {
  const ch = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
  return 0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2]);
}
const contrast = (a, b) => { const la = luminance(a), lb = luminance(b); return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05); };

export function mount(el, output, options = {}) {
  kit.ensureStyles();
  let opts = { ...options };
  const root = kit.h('div', 'vk vk-share');
  el.appendChild(root);
  let out = output || {};
  let M = model(out);
  const parts = kit.block(root, {
    plotHeight: plotHeight(stepsIn(out)), readout: true, foot: opts.foot !== false,
    hint: 'Use the arrow keys to read each part.',
  });
  const canvas = kit.h('canvas', null, { 'aria-hidden': 'true' });
  parts.plot.appendChild(canvas);

  let width = 0;
  let tokens = kit.readTokens(root);
  let hover = null, hoverFrom = null;
  const mark = { x: 1, v: 0 }, dim = { x: 0, v: 0 };
  let mode = Number.isFinite(opts.reveal) ? 'live' : 'none';
  let reveal = Number.isFinite(opts.reveal) ? opts.reveal : Infinity;
  let clock = 0, revealAt = 0;
  let layout = null, layoutKey = '';
  let screen = null, screenKey = '';
  const measure = kit.h('canvas').getContext('2d');
  const reduced = () => (typeof opts.reduced === 'boolean' ? opts.reduced : kit.prefersReducedMotion());
  const loop = kit.loop(step);

  /* ---------- geometry ---------- */
  const H = () => plotHeight(M.steps);
  const bot = BAR_TOP + BAR_H;
  const stepY = (d) => bot + STEP_FIRST + d * STEP;
  function spans() {
    const R = Math.max(BAR_L + 1, width - RIGHT);
    const live = M.parts.filter((p) => p.value > 0).length;
    const room = Math.max(1, R - BAR_L - GAP * Math.max(0, live - 1));
    const list = [];
    let x = BAR_L;
    for (const p of M.parts) {
      if (!(p.value > 0) || !(M.total > 0)) { list.push(null); continue; }
      /* a part is at least 2px wide, so the smallest still shows */
      const w = Math.max(2, room * p.share);
      list.push([x, Math.min(R, x + w)]);
      x += w + GAP;
    }
    return list;
  }

  const fillOf = (p) => (p.leftover ? null : kit.mix(tokens.rgb.s0, tokens.rgb.page, p.tint));

  /* Where every name goes for this width and theme: on its part, on a chip over the leftover, or down a step of
     the staircase with a pointer. */
  function place() {
    const key = `${width}|${tokens.signature}`;
    if (layout && layoutKey === key) return layout;
    const sp = spans();
    const font = kit.labelFont(tokens), bold = `500 ${font}`;
    const wOf = (t, f) => { measure.font = f; return measure.measureText(t).width; };
    const names = M.parts.map((p, i) => {
      const s = sp[i];
      if (!s) return null;
      const pw = s[1] - s[0];
      const nameW = wOf(`${p.label} `, font), pctW = wOf(p.pctText, bold);
      const need = p.leftover ? nameW + pctW + CHIP_PAD * 2 + 8 * 2 : nameW + pctW + INSIDE * 2;
      if (need <= pw) return { kind: p.leftover ? 'chip' : 'on', text: p.label, w: nameW + pctW };
      if (p.share >= SMALL) {
        /* no step is kept for a part this large: its name is cut short to fit on the bar */
        const room = pw - (p.leftover ? CHIP_PAD * 2 + 16 : INSIDE * 2) - pctW;
        let text = p.label;
        while (text.length > 1 && wOf(`${text}… `, font) > room) text = text.slice(0, -1).trimEnd();
        const cut = wOf(`${text}… `, font) <= room ? `${text}…` : '';
        return { kind: p.leftover ? 'chip' : 'on', text: cut, w: (cut ? wOf(`${cut} `, font) : 0) + pctW };
      }
      return { kind: 'below', text: p.label, w: nameW + pctW, cx: (s[0] + s[1]) / 2 };
    });
    /* The names below all start right of their pointers when they all fit that way, else all end left of them, so
       the staircase runs one way and no two names need each other's step. Only when neither fits does each name
       pick its own side. */
    const below = names.map((n, i) => (n && n.kind === 'below' ? i : -1)).filter((i) => i >= 0);
    const right = (n) => n.cx + NAME_GAP, leftOf = (n) => n.cx - NAME_GAP - n.w;
    const allRight = below.every((i) => right(names[i]) + names[i].w <= width - 2);
    const allLeft = below.every((i) => leftOf(names[i]) >= 0);
    for (const i of below) {
      const n = names[i];
      if (allRight) n.x0 = right(n);
      else if (allLeft) n.x0 = leftOf(n);
      else n.x0 = right(n) + n.w <= width - 2 ? right(n) : Math.max(0, leftOf(n));
      n.x1 = n.x0 + n.w;
    }
    /* The steps: a pointer must never cross a name, so a part whose pointer runs under another's name stands on a
       higher step. Each step from the deepest up goes to the part that the fewest of the rest would cross, the
       leftmost of them when several tie. */
    const covers = (j, k) => j !== k && names[j].x0 - 3 <= names[k].cx && names[k].cx <= names[j].x1 + 3;
    const left = below.slice();
    for (let d = below.length - 1; d >= 0; d--) {
      let k = left[0], least = Infinity;
      for (const c of left) {
        const n = left.filter((j) => covers(j, c)).length;
        if (n < least) { least = n; k = c; }
      }
      names[k].depth = d;
      left.splice(left.indexOf(k), 1);
    }
    layout = { sp, names };
    layoutKey = key;
    return layout;
  }

  function dots(ctx) {
    const key = `${tokens.signature}|${kit.dpr()}`;
    if (!screen || screenKey !== key) {
      screen = kit.dotScreen(ctx, kit.rgba(tokens.rgb.subtle, tokens.rgb.subtle[3] * DOT_INK), { pitch: 5, r: 1.25, ground: kit.rgba(kit.mix(tokens.rgb.page, tokens.rgb.borderSubtle, GROUND)) });
      screenKey = key;
    }
    return screen;
  }

  /* ---------- drawing ---------- */
  function draw() {
    if (!width) return;
    const ctx = kit.fitCanvas(canvas, width, H());
    const T = tokens, n = M.parts.length;
    if (!n) return;
    const live = mode === 'live';
    const rx = live ? reveal : Infinity;
    const labelA = live && !reduced() ? kit.seg(clock - revealAt, 0, 0.3) : 1;
    const { sp, names } = place();
    const hv = hover;
    const dimA = hv !== null ? kit.lerp(1, 0.32, dim.x) : 1;
    const top = BAR_TOP;
    const font = kit.labelFont(T), bold = `500 ${font}`;

    kit.dotAxis(ctx, T, SPINE_X, top, bot);

    for (let i = 0; i < n; i++) {
      const s = sp[i], p = M.parts[i];
      if (!s || s[0] > rx + 3) continue;
      const a = hv !== null && hv !== i ? dimA : 1;
      const x1 = Math.min(s[1], rx + 3);
      ctx.save();
      ctx.globalAlpha = a;
      if (p.leftover) {
        ctx.fillStyle = dots(ctx) || T.borderSubtle;
        ctx.fillRect(s[0], top, x1 - s[0], BAR_H);
      } else {
        ctx.fillStyle = kit.rgba(fillOf(p));
        ctx.fillRect(s[0], top, x1 - s[0], BAR_H);
      }
      ctx.restore();
    }

    /* the names, each arriving once the sweep has passed its part */
    for (let i = 0; i < n; i++) {
      const s = sp[i], nm = names[i], p = M.parts[i];
      if (!s || !nm) continue;
      const shown = (rx === Infinity ? 1 : kit.seg(rx - s[0], 0, 24)) * labelA;
      if (shown <= 0) continue;
      const a = shown * (hv !== null && hv !== i ? dimA : 1);
      ctx.save();
      ctx.globalAlpha = a;
      ctx.textBaseline = 'middle';
      ctx.textAlign = 'left';
      const midY = top + BAR_H / 2;
      const write = (x, y, nameColor, pctColor) => {
        let at = x;
        if (nm.text) {
          ctx.font = font; ctx.fillStyle = nameColor;
          ctx.fillText(`${nm.text} `, at, y);
          at += ctx.measureText(`${nm.text} `).width;
        }
        ctx.font = bold; ctx.fillStyle = pctColor;
        ctx.fillText(p.pctText, at, y);
      };
      if (nm.kind === 'on') {
        const fill = fillOf(p);
        const onPage = contrast(fill, T.rgb.page) >= contrast(fill, T.rgb.ink);
        const c = onPage ? T.page : T.ink;
        write(s[0] + INSIDE, midY, c, c);
      } else if (nm.kind === 'chip') {
        const cw = nm.w + CHIP_PAD * 2, cx = s[0] + 8;
        ctx.save();
        ctx.globalAlpha = a * 0.92;
        ctx.fillStyle = T.page;
        ctx.beginPath();
        if (typeof ctx.roundRect === 'function') ctx.roundRect(cx, midY - CHIP_H / 2, cw, CHIP_H, CHIP_R);
        else ctx.rect(cx, midY - CHIP_H / 2, cw, CHIP_H);
        ctx.fill();
        ctx.restore();
        write(cx + CHIP_PAD, midY, T.ink, T.ink);
      } else {
        const y = stepY(nm.depth);
        kit.dotted(ctx, nm.cx, bot + POINTER_TOP, nm.cx, y - POINTER_END, { gap: 3.5, width: 1.4, color: T.subtle });
        ctx.textBaseline = 'alphabetic';
        write(nm.x0, y, T.ink, T.muted);
      }
      ctx.restore();
    }

    /* the part you rest on: its span marked over the bar by two ink dots joined by fine dots */
    if (hv !== null && sp[hv]) {
      const [x0, x1] = sp[hv];
      const y = MARK_Y, k = mark.x;
      const cx = (x0 + x1) / 2, h0 = cx + (x0 - cx) * k, h1 = cx + (x1 - cx) * k;
      ctx.save();
      ctx.globalAlpha = kit.clamp(k * 1.4, 0, 1);
      if (h1 - h0 > 6) kit.dotted(ctx, h0, y, h1, y, { gap: 4, width: 1.2, color: T.muted });
      ctx.fillStyle = T.ink;
      ctx.beginPath();
      ctx.moveTo(h0 + 1.6, y); ctx.arc(h0, y, 1.6, 0, TAU);
      if (h1 - h0 > 3.2) { ctx.moveTo(h1 + 1.6, y); ctx.arc(h1, y, 1.6, 0, TAU); }
      ctx.fill();
      ctx.restore();
    }
  }

  /* ---------- the readout ---------- */
  function readout() {
    const node = parts.readout;
    if (!node) return;
    if (!M.parts.length) { kit.setReadout(node, []); return; }
    if (hover === null) {
      const forms = restSentences(M);
      kit.fitReadout(node, forms.length ? forms.map((f) => [sentence(f)]) : [[{ label: kit.columnLabel(M.valueCol || 'value') }]]);
      return;
    }
    const p = M.parts[hover];
    const what = kit.columnLabel(M.valueCol || 'value');
    const v = p.raw === null ? '-' : kit.formatValue(p.raw, M.unit);
    const when = { when: p.label }, pct = { value: p.pctText };
    kit.fitReadout(node, [[when, pct, { label: what, value: v }], [when, pct, { value: v }], [when, pct]]);
  }

  function setHover(i, from) {
    if (i === hover) { hoverFrom = from; return; }
    hover = i; hoverFrom = from;
    if (i !== null) { mark.x = reduced() ? 1 : 0; mark.v = 0; }
    readout();
    loop.wake();
  }

  /* ---------- the loop: runs while a part's mark opens, parts dim, or the bar arrives ---------- */
  function step(dt) {
    clock += dt;
    let moving = false;
    const target = hover !== null ? 1 : 0;
    if (reduced()) { mark.x = 1; mark.v = 0; dim.x = target; dim.v = 0; }
    else {
      kit.springTo(mark, 1, dt, 0.3, 0.1);
      kit.springTo(dim, target, dt, 0.2, 0);
      moving = mark.x !== 1 || dim.x !== target;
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
  function pickAt(px, py) {
    if (!M.parts.length) return null;
    const { sp, names } = place();
    /* under the bar a name you rest on reads its part */
    if (py > bot + POINTER_TOP) {
      for (let i = 0; i < names.length; i++) {
        const nm = names[i];
        if (!nm || nm.kind !== 'below') continue;
        const y = stepY(nm.depth);
        if (py >= y - 13 && py <= y + 5 && px >= nm.x0 - 4 && px <= nm.x1 + 4) return i;
      }
    }
    let best = null, dist = Infinity;
    sp.forEach((s, i) => {
      if (!s) return;
      const d = px < s[0] ? s[0] - px : px > s[1] ? px - s[1] : 0;
      if (d < dist) { dist = d; best = i; }
    });
    return best;
  }
  const pick = (e) => { const r = canvas.getBoundingClientRect(); return pickAt(e.clientX - r.left, e.clientY - r.top); };
  const onMove = (e) => {
    if (!width || !M.parts.length) return;
    if (e.pointerType === 'touch' && !e.buttons) return;
    setHover(pick(e), e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onDown = (e) => {
    if (!width || !M.parts.length) return;
    const i = pick(e);
    if (e.pointerType === 'touch' && hoverFrom === 'touch' && hover === i) { setHover(null, null); return; }
    setHover(i, e.pointerType === 'touch' ? 'touch' : 'pointer');
  };
  const onLeave = () => { if (hoverFrom === 'pointer') setHover(null, null); };
  const onKey = (e) => {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const n = M.parts.length;
    if (!n) return;
    const i = hover;
    let j;
    switch (e.key) {
      case 'ArrowRight': case 'ArrowDown': j = i === null ? 0 : Math.min(n - 1, i + 1); break;
      case 'ArrowLeft': case 'ArrowUp': j = i === null ? n - 1 : Math.max(0, i - 1); break;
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
    layout = null;
    hover = null; hoverFrom = null;
    parts.plot.style.height = `${H()}px`;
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
