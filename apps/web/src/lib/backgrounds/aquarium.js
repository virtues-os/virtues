// @ts-nocheck
// Ported from the ASCII aquarium lab (~/virtues-backgrounds/ascii-aquarium.html,
// outside the repo) with its simulation and drawing unchanged; the lab's controls,
// clock and canvas are replaced by the API at the end. Plain JavaScript drawn on a
// canvas, like the chart marks in components/chat/show/marks. Type checking is off
// because the module is untyped JS, not because of an error.

/* The ASCII Sea picture: a top-down aquarium drawn as characters in a grid. One shark
   patrols and hunts schools of fish that hide among rocks; a manta, a sea turtle and
   moon jellyfish swim with it; seagrass bends away from them and the water carries a
   wake. Everything keeps off the middle of the window, where home's words sit.
   The world steps 60 times a second (`advance`); the caller draws when it likes. */

export function createAquarium() {
const opts = { kind: ['great', 'hammer', 'tiger'][Math.floor(Math.random() * 3)], fish: 1, grid: 'on', wake: 'sea', jelly: 'on', ray: 'on', turtle: 'on' };

// ───────────────────────── math
const TAU = Math.PI * 2;
const clamp = (x, a, b) => (x < a ? a : x > b ? b : x);
const lerp = (a, b, t) => a + (b - a) * t;
const smooth = (a, b, x) => { const t = clamp((x - a) / (b - a), 0, 1); return t * t * (3 - 2 * t); };
const turnTo = (from, to) => ((to - from + Math.PI) % TAU + TAU) % TAU - Math.PI;
const rand = (a, b) => a + Math.random() * (b - a);
function hash(a, b, c) { let h = (Math.imul(a | 0, 0x27d4eb2d) ^ Math.imul(b | 0, 0x165667b1) ^ Math.imul(c | 0, 0x9e3779b1)) | 0; h = Math.imul(h ^ (h >>> 15), 0x85ebca6b); h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35); return ((h ^ (h >>> 16)) >>> 0) / 4294967296; }
function noise(x, y) { const xi = Math.floor(x), yi = Math.floor(y), xf = x - xi, yf = y - yi, u = xf * xf * (3 - 2 * xf), v = yf * yf * (3 - 2 * yf); const a = hash(xi, yi, 3), b = hash(xi + 1, yi, 3), c = hash(xi, yi + 1, 3), d = hash(xi + 1, yi + 1, 3); return a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v; }

// ───────────────────────── the shark's body plans, seen from above; lengths are shares of its length
const PLANS = {
  great: {
    width(s) {
      if (s < .12) return .085 * Math.pow(Math.sin(s / .12 * Math.PI / 2), .9);
      if (s < .3) return .085 + .02 * smooth(.12, .3, s);
      if (s < .85) return .02 + .085 * Math.pow(1 - (s - .3) / .55, 1.2);
      return .02 * (1 - (s - .85) / .15) + .01;
    },
    pec: { root: .16, back: .42, tip: .54, reach: .27 }, pelvic: { root: .58, back: .65, tip: .69, reach: .08 },
    tail: .1, dorsal: [.33, .47], second: [.71, .76], eye: [.09, .13], gills: [.19, .29], tone: [.92, .97, 1.06],
  },
  hammer: {
    width(s) { if (s < .07) return .042; if (s < .3) return .042 + .058 * smooth(.07, .3, s); return PLANS.great.width(s) * .93; },
    head: { span: .18, sweep: .04, depth: .085 },
    pec: { root: .17, back: .4, tip: .5, reach: .22 }, pelvic: { root: .56, back: .63, tip: .67, reach: .075 },
    tail: .12, dorsal: [.28, .44], second: [.7, .74], eye: null, gills: [.16, .26], tone: [.82, .92, 1.15],
  },
  tiger: {
    width(s) {
      if (s < .12) return .1 * Math.pow(Math.sin(s / .12 * Math.PI / 2), .5);
      if (s < .3) return .1 + .015 * smooth(.12, .3, s);
      if (s < .85) return .02 + .095 * Math.pow(1 - (s - .3) / .55, 1.15);
      return .02 * (1 - (s - .85) / .15) + .01;
    },
    pec: { root: .15, back: .41, tip: .52, reach: .25 }, pelvic: { root: .58, back: .65, tip: .69, reach: .085 },
    tail: .095, dorsal: [.33, .46], second: [.71, .75], eye: [.08, .12], gills: [.18, .28], tone: [1.06, .96, .84], bars: true,
  },
};

// Fish kinds: spacing (wide across, tight up and down), speeds, school sizes, how tightly they school.
const FISH = [
  { sx: 12, sy: 6, cruise: 34, max: 60, min: 16, school: [24, 44], align: 1, cohere: 1, mill: 0, jitter: 30, level: 1.4 },
  { sx: 9, sy: 5, cruise: 30, max: 54, min: 14, school: [30, 54], align: 1.1, cohere: 1.2, mill: 18, jitter: 26, level: 1.2 },
  { sx: 18, sy: 9, cruise: 46, max: 80, min: 22, school: [10, 20], align: .9, cohere: .8, mill: 0, jitter: 22, level: 1.6 },
];

// ───────────────────────── the world: one shark, its fish, and its seabed
const NODES = 20;
let W = 0, H = 0, cw = 10, ch = 14, cols = 0, rows = 0, time = 0;
let shark = null, fish = [], reefs = [], grass = [];
let rock = new Uint8Array(0), rockH = new Float32Array(0);

function clearZone() { return { x: W / 2, y: H / 2, rx: W * .3, ry: H * .17 }; }

function seedSeabed() {
  // Rocks: a few clumps toward the edges, off the middle where home's words sit.
  reefs = [];
  const z = clearZone(), m = Math.min(W, H);
  let tries = 0;
  // Each clump is a few boulders of different sizes huddled together.
  const boulders = [];
  while (reefs.length < 4 && tries++ < 200) {
    const x = rand(W * .06, W * .94), y = rand(H * .08, H * .92), r = rand(m * .06, m * .1);
    if (((x - z.x) / (z.rx + r)) ** 2 + ((y - z.y) / (z.ry + r)) ** 2 < 1.2) continue;
    if (reefs.some(o => Math.hypot(o.x - x, o.y - y) < o.r + r + 90)) continue;
    reefs.push({ x, y, r, seed: Math.floor(rand(0, 999)) });
    const n = 2 + Math.floor(rand(0, 4));
    for (let k = 0; k < n; k++) { const a = rand(0, TAU), d = r * rand(0, .7); boulders.push({ x: x + Math.cos(a) * d, y: y + Math.sin(a) * d * .7, r: r * rand(.25, .55), seed: Math.floor(rand(0, 999)) }); }
  }
  rock = new Uint8Array(cols * rows); rockH = new Float32Array(cols * rows);
  for (const f of boulders) {
    const c0 = Math.max(0, Math.floor((f.x - f.r * 1.4) / cw)), c1 = Math.min(cols - 1, Math.floor((f.x + f.r * 1.4) / cw));
    const r0 = Math.max(0, Math.floor((f.y - f.r * 1.4) / ch)), r1 = Math.min(rows - 1, Math.floor((f.y + f.r * 1.4) / ch));
    for (let r = r0; r <= r1; r++) for (let c = c0; c <= c1; c++) {
      const x = (c + .5) * cw, y = (r + .5) * ch, a = Math.atan2(y - f.y, x - f.x), d = Math.hypot(x - f.x, y - f.y) / f.r;
      const edge = .62 + .5 * noise(Math.cos(a) * 1.8 + f.seed, Math.sin(a) * 1.8 + f.seed) + .2 * noise(x * .07 + f.seed, y * .07);
      if (d < edge) { const i = r * cols + c; rock[i] = 1; rockH[i] = Math.max(rockH[i], clamp(1 - d / edge, 0, 1) * (.6 + .4 * noise(x * .08, y * .08 + f.seed))); }
    }
  }
  // Seagrass: tufts around the rocks and a few in the open, lying in the current.
  grass = [];
  for (const f of reefs) for (let k = 0; k < 7; k++) { const a = rand(0, TAU), d = f.r * rand(.9, 1.5); grass.push(tuft(f.x + Math.cos(a) * d, f.y + Math.sin(a) * d)); }
  for (let k = 0; k < 10; k++) { const x = rand(W * .05, W * .95), y = rand(H * .06, H * .94); if (((x - z.x) / z.rx) ** 2 + ((y - z.y) / z.ry) ** 2 > 1.3) grass.push(tuft(x, y)); }
}
function tuft(x, y) { return { x, y, blades: Array.from({ length: 2 + Math.floor(rand(0, 3)) }, () => ({ len: rand(3, 7), off: rand(-.5, .5), phase: rand(0, TAU) })), bend: 0, bendA: 0 }; }

function seedPet() {
  const m = Math.min(W, H), L = clamp(m * .5, 200, 480);
  const a = rand(0, TAU), orbit = m * .34, x = W / 2 + Math.cos(a) * orbit * (W / m) * .9, y = H / 2 + Math.sin(a) * orbit, heading = a + Math.PI / 2;
  const nodes = new Float32Array(NODES * 2);
  for (let k = 0; k < NODES; k++) { nodes[k * 2] = x - Math.cos(heading) * L * k / (NODES - 1); nodes[k * 2 + 1] = y - Math.sin(heading) * L * k / (NODES - 1); }
  shark = { L, nodes, heading, speed: 30, phase: rand(0, TAU), turn: 0, wander: 0, hunger: .5, orbit, dir: 1, prey: null, retarget: 0, rest: 0 };
}

function seedFish() {
  const total = Math.round(clamp(W * H / 6000, 60, 220) * opts.fish);
  fish = [];
  while (fish.length < total) {
    const kind = FISH[Math.floor(Math.random() * FISH.length)];
    const n = Math.min(Math.round(rand(kind.school[0], kind.school[1])), total - fish.length);
    const home = reefs.length ? reefs[Math.floor(Math.random() * reefs.length)] : { x: W / 2, y: H / 2 };
    const cx = home.x + rand(-80, 80), cy = home.y + rand(-60, 60), head = (Math.random() < .5 ? 0 : Math.PI) + rand(-.5, .5), mill = Math.random() < .5 ? 1 : -1;
    for (let k = 0; k < n; k++) fish.push({ x: cx + rand(-1, 1) * kind.sx * Math.sqrt(n), y: cy + rand(-1, 1) * kind.sy * Math.sqrt(n) * .6, vx: Math.cos(head) * kind.cruise, vy: Math.sin(head) * kind.cruise, kind, alarm: 0, turn: 0, depth: rand(.55, 1), alive: true, back: 0, mill });
  }
}

function current(x, y, t) { return [Math.sin(y * .006 + t * .07) * 8 + 4, Math.cos(x * .005 - t * .05) * 4]; }
function nearestReef(x, y) { let best = null, d = 1e9; for (const f of reefs) { const e = Math.hypot(f.x - x, f.y - y) - f.r; if (e < d) { d = e; best = f; } } return best; }

// ───────────────────────── fish
const SEE = 60;
let buckets = [], bw = 0, bh = 0;
function bucketFish() {
  bw = Math.ceil(W / SEE) + 4; bh = Math.ceil(H / SEE) + 4;
  if (buckets.length !== bw * bh) buckets = Array.from({ length: bw * bh }, () => []); else for (const b of buckets) b.length = 0;
  for (const f of fish) if (f.alive) buckets[clamp(Math.floor(f.y / SEE) + 2, 0, bh - 1) * bw + clamp(Math.floor(f.x / SEE) + 2, 0, bw - 1)].push(f);
}
function stepFish(dt) {
  bucketFish();
  const calm = Math.exp(-dt * .7), pass = Math.min(1, dt * 6), s = shark;
  for (const f of fish) {
    if (!f.alive) { if (time > f.back) { const r = nearestReef(rand(0, W), rand(0, H)); f.alive = true; f.alarm = 0; f.x = r ? r.x + rand(-r.r, r.r) : rand(0, W); f.y = r ? r.y + rand(-r.r, r.r) : rand(0, H); } continue; }
    const k = f.kind, spread = 1 + 1.8 * f.alarm, sp = Math.hypot(f.vx, f.vy) || 1, hx = f.vx / sp, hy = f.vy / sp;
    let ax = 0, ay = 0, sx = 0, sy = 0, avx = 0, avy = 0, cx = 0, cy = 0, n = 0, near = 0;
    const bc = clamp(Math.floor(f.x / SEE) + 2, 0, bw - 1), br = clamp(Math.floor(f.y / SEE) + 2, 0, bh - 1);
    for (let r = Math.max(0, br - 1); r <= Math.min(bh - 1, br + 1); r++) for (let c = Math.max(0, bc - 1); c <= Math.min(bw - 1, bc + 1); c++) for (const o of buckets[r * bw + c]) {
      if (o === f) continue;
      const dx = o.x - f.x, dy = o.y - f.y, d2 = dx * dx + dy * dy;
      if (d2 > SEE * SEE || d2 < 1e-6) continue;
      const d = Math.sqrt(d2);
      if ((dx * hx + dy * hy) / d < -.6) continue; // can't see straight behind
      const qx = dx / (k.sx * spread), qy = dy / (k.sy * spread), q = Math.hypot(qx, qy);
      if (q < 1) { const push = (1 - q) / (q || 1e-3); sx -= qx * push; sy -= qy * push; }
      if (o.kind === k) { avx += o.vx; avy += o.vy; cx += dx; cy += dy; n++; }
      else if (d < 40) { const push = (1 - d / 40) / d * .6; sx -= dx * push; sy -= dy * push; }
      near = Math.max(near, o.alarm);
    }
    ax += sx * 60; ay += sy * 60;
    if (n) {
      ax += (avx / n - f.vx) * 1.8 * k.align + cx / n * .9 * k.cohere * (1 - .8 * f.alarm);
      ay += (avy / n - f.vy) * 1.8 * k.align + cy / n * .9 * k.cohere * (1 - .8 * f.alarm);
      if (k.mill) { const l = Math.hypot(cx, cy) || 1; ax += -cy / l * f.mill * k.mill * (1 - f.alarm); ay += cx / l * f.mill * k.mill * (1 - f.alarm); }
    }
    // The shark: keep clear of its front half and break to your side of its path.
    let fear = 0;
    const R = s.L * .6 + 60;
    let best = 1e9, bx = 0, by = 0;
    for (let j = 0; j <= 12; j += 3) { const nx = s.nodes[j * 2], ny = s.nodes[j * 2 + 1], d2 = (f.x - nx) ** 2 + (f.y - ny) ** 2; if (d2 < best) { best = d2; bx = nx; by = ny; } }
    const d = Math.sqrt(best);
    if (d < R && d > 1e-3) {
      const w = (1 - d / R) ** 2, shx = Math.cos(s.heading), shy = Math.sin(s.heading);
      const side = shx * (f.y - s.nodes[1]) - shy * (f.x - s.nodes[0]) >= 0 ? 1 : -1;
      ax += ((f.x - bx) / d * .7 - shy * side * .9) * 900 * w; ay += ((f.y - by) / d * .7 + shx * side * .9) * 900 * w;
      fear = Math.sqrt(w);
    }
    for (const o of animals) {
      const R = o.kind === 'ray' ? o.S * .4 : o.kind === 'turtle' ? o.L * .8 : o.R * 1.6, dx = f.x - o.x, dy = f.y - o.y, dd = Math.hypot(dx, dy);
      if (dd < R && dd > 1e-3 && !o.eaten) { const w = (1 - dd / R) ** 2 * 500; ax += dx / dd * w; ay += dy / dd * w; }
    }
    let alarm = Math.max(f.alarm * calm, fear);
    if (near * .86 > alarm) alarm += (near * .86 - alarm) * pass;
    f.alarm = alarm;
    // Frightened fish run for the rocks; calm ones stay near them.
    const reef = nearestReef(f.x, f.y);
    if (reef) {
      const dx = reef.x - f.x, dy = reef.y - f.y, dd = Math.hypot(dx, dy) || 1, out = dd - reef.r * .8;
      if (out > 0) { const pull = (.15 + 2.4 * f.alarm) * Math.min(1, out / 120); ax += dx / dd * 60 * pull; ay += dy / dd * 60 * pull; }
    }
    const m = 36;
    if (f.x < m) ax += (m - f.x) * 7; else if (f.x > W - m) ax -= (f.x - (W - m)) * 7;
    if (f.y < m) ay += (m - f.y) * 7; else if (f.y > H - m) ay -= (f.y - (H - m)) * 7;
    const [ux, uy] = current(f.x, f.y, time);
    ax += ux * .5 + (Math.random() - .5) * k.jitter; ay += uy * .5 + (Math.random() - .5) * k.jitter;
    ay -= f.vy * k.level * (1 - .7 * f.alarm);
    const want = k.cruise * (1 + 1.3 * f.alarm);
    ax += (want - sp) * hx * 1.6; ay += (want - sp) * hy * 1.6;
    const before = Math.atan2(f.vy, f.vx);
    f.vx += ax * dt; f.vy += ay * dt;
    const s2 = Math.hypot(f.vx, f.vy), max = k.max * (1 + 1.8 * f.alarm);
    if (s2 > max) { f.vx *= max / s2; f.vy *= max / s2; } else if (s2 < k.min && s2 > 1e-3) { f.vx *= k.min / s2; f.vy *= k.min / s2; }
    f.turn += (turnTo(before, Math.atan2(f.vy, f.vx)) / dt - f.turn) * Math.min(1, dt * 8);
    f.x = clamp(f.x + f.vx * dt, -60, W + 60); f.y = clamp(f.y + f.vy * dt, -60, H + 60);
    // In among the rocks a fish is hidden.
    const ci = cellOf(f.x, f.y); f.hidden = ci >= 0 && rock[ci] === 1;
  }
}

// ───────────────────────── the shark
function findPrey(s) {
  const range = s.L * .9 + 160, hx = s.nodes[0], hy = s.nodes[1], fx = Math.cos(s.heading), fy = Math.sin(s.heading);
  let best = null, score = 1e9;
  for (const f of fish) {
    if (!f.alive || f.hidden) continue;
    const dx = f.x - hx, dy = f.y - hy, d = Math.hypot(dx, dy);
    if (d > range || (dx * fx + dy * fy) / (d || 1) < .2) continue;
    const sc = d + (f === s.prey ? -40 : 0);
    if (sc < score) { score = sc; best = f; }
  }
  return best;
}
function stepShark(dt) {
  const s = shark, m = Math.min(W, H), { L, nodes } = s, hx = nodes[0], hy = nodes[1];
  s.hunger = Math.min(1, s.hunger + dt * .03);
  let dx = Math.cos(s.heading), dy = Math.sin(s.heading);
  s.wander = clamp(s.wander + (Math.random() - .5) * dt * 3.2, -1.1, 1.1);
  dx += Math.cos(s.heading + s.wander) * .45; dy += Math.sin(s.heading + s.wander) * .45;
  if (time >= s.retarget) { s.prey = findPrey(s); s.retarget = time + .45; }
  let hunting = false, closing = 0;
  if (s.prey && s.prey.alive && !s.prey.hidden && s.hunger > .3) {
    const tx = s.prey.x + s.prey.vx * .35 - hx, ty = s.prey.y + s.prey.vy * .35 - hy, d = Math.hypot(tx, ty) || 1, w = 1.4 + 2.6 * s.hunger;
    dx += tx / d * w; dy += ty / d * w; hunting = true; closing = clamp(1 - d / (L * .9), 0, 1);
  } else {
    // Patrol a slow loop around the middle, changing direction now and then.
    if (Math.random() < dt * .02) s.dir *= -1;
    const rx = (hx - W / 2) / (W / m), ry = hy - H / 2, r = Math.hypot(rx, ry) || 1;
    const radius = s.orbit * (1 + .2 * Math.sin(time * .05));
    const radial = clamp((radius - r) / radius, -1, 1);
    dx += (-ry / r * s.dir + rx / r * radial * .9) * .55; dy += (rx / r * s.dir + ry / r * radial * .9) * .55;
  }
  // Glide over the rocks rather than through them: lean away from a clump ahead.
  for (const f of reefs) { const ox = hx - f.x, oy = hy - f.y, d = Math.hypot(ox, oy), range = f.r + L * .18; if (d < range && d > 1e-3) { const w = (1 - d / range) * 2.2; dx += ox / d * w; dy += oy / d * w; } }
  const z = clearZone(), ex = (hx - z.x) / z.rx, ey = (hy - z.y) / z.ry, e2 = ex * ex + ey * ey;
  if (e2 < 1) { const e = Math.sqrt(e2) || 1e-3, w = (1 - e) * (hunting ? 1 : 2.5); dx += ex / e * w; dy += ey / e * w; }
  const over = Math.max(-hx, hx - W, -hy, hy - H);
  if (over > -L * .05) { const w = clamp((over + L * .05) / (L * .35), 0, 1) * 3.5, tx = W / 2 - hx, ty = H / 2 - hy, d = Math.hypot(tx, ty) || 1; dx += tx / d * w; dy += ty / d * w; }
  const agility = Math.min(hunting ? 1.7 + closing : .8, s.speed / (L * .22));
  const turned = clamp(turnTo(s.heading, Math.atan2(dy, dx)), -agility * dt, agility * dt);
  s.heading += turned; s.turn += (turned / dt - s.turn) * Math.min(1, dt * 3);
  const cruise = 30 + L * .04;
  s.speed += ((hunting ? cruise * (1.45 + closing * 1.5) : cruise) - s.speed) * Math.min(1, dt * 1.1);
  s.phase += dt * (2 + s.speed / 24);
  nodes[0] += Math.cos(s.heading) * s.speed * dt; nodes[1] += Math.sin(s.heading) * s.speed * dt;
  const seg = L / (NODES - 1);
  let prev = s.heading + Math.PI;
  for (let k = 1; k < NODES; k++) {
    const px = nodes[(k - 1) * 2], py = nodes[(k - 1) * 2 + 1];
    let a = Math.atan2(nodes[k * 2 + 1] - py, nodes[k * 2] - px);
    a = prev + clamp(turnTo(prev, a), -.16, .16);
    nodes[k * 2] = px + Math.cos(a) * seg; nodes[k * 2 + 1] = py + Math.sin(a) * seg; prev = a;
  }
  if (s.hunger > .15) {
    const r = L * .05 + 8;
    for (const f of fish) if (f.alive && !f.hidden && (f.x - nodes[0]) ** 2 + (f.y - nodes[1]) ** 2 < r * r) {
      f.alive = false; f.back = time + rand(4, 9); s.hunger = Math.max(0, s.hunger - .16); stamp(energy, f.x, f.y, 3, .9); stamp(heat, f.x, f.y, 2, 1);
    }
  }
}

// ───────────────────────── the seagrass bends away from the shark and lies in the current
function stepGrass(dt) {
  const s = shark;
  for (const g of grass) {
    let px = 0, py = 0;
    for (let k = 0; k < NODES; k += 3) {
      const dx = g.x - s.nodes[k * 2], dy = g.y - s.nodes[k * 2 + 1], d = Math.hypot(dx, dy), R = s.L * .22 + 40;
      if (d < R && d > 1e-3) { const w = (1 - d / R) * (1 + s.speed / 60); px += dx / d * w; py += dy / d * w; }
    }
    for (const o of animals) {
      if (o.kind === 'jelly') continue;
      const dx = g.x - o.x, dy = g.y - o.y, d = Math.hypot(dx, dy), R = (o.kind === 'ray' ? o.S * .5 : o.L) + 30;
      if (d < R && d > 1e-3) { const w = (1 - d / R) * 1.2; px += dx / d * w; py += dy / d * w; }
    }
    const tx = Math.hypot(px, py);
    const target = Math.min(1.4, tx), ta = tx > 1e-3 ? Math.atan2(py, px) : g.bendA;
    g.bend += (target - g.bend) * Math.min(1, dt * (target > g.bend ? 6 : 1.2));
    g.bendA += turnTo(g.bendA, ta) * Math.min(1, dt * 4);
  }
}


// ───────────────────────── the other animals: jellyfish near the surface, a manta near the floor, a turtle between
let animals = [];
function spawnPoint(margin) {
  const z = clearZone();
  for (let t = 0; t < 60; t++) { const x = rand(margin, W - margin), y = rand(margin, H - margin); if (((x - z.x) / z.rx) ** 2 + ((y - z.y) / z.ry) ** 2 > 1.5) return [x, y]; }
  return [margin, margin];
}
function newJelly() { const m = Math.min(W, H), [x, y] = spawnPoint(60); return { kind: 'jelly', x, y, a: rand(0, TAU), R: clamp(m * rand(.032, .052), 16, 42), phase: rand(0, TAU), v: 6, spin: rand(0, TAU), eaten: false, life: 0, turn: 0 }; }
function newRay() { const m = Math.min(W, H), [x, y] = spawnPoint(120); return { kind: 'ray', x, y, a: rand(0, TAU), S: clamp(m * .4, 180, 420), speed: 28, phase: 0, amp: 1, beat: rand(3, 6), turn: 0, wander: 0, dir: Math.random() < .5 ? 1 : -1 }; }
function newTurtle() { const m = Math.min(W, H), [x, y] = spawnPoint(120); return { kind: 'turtle', x, y, a: rand(0, TAU), L: clamp(m * .23, 110, 220), speed: 20, phase: rand(0, TAU), turn: 0, wander: 0, dir: Math.random() < .5 ? 1 : -1, hunger: .7, prey: null, retarget: 0 }; }
function seedAnimals() {
  animals = [];
  if (opts.ray === 'on') animals.push(newRay());
  if (opts.turtle === 'on') animals.push(newTurtle());
  if (opts.jelly === 'on') for (let k = 0; k < 5; k++) animals.push(newJelly());
}
// Shared steering: keep off the middle where home's words sit, and inside the screen.
function steer(o, dx, dy, dt, agility, pad) {
  // Big bodies keep further off: the zone grows by half the animal's reach.
  const z = clearZone(), ex = (o.x - z.x) / (z.rx + pad * .9), ey = (o.y - z.y) / (z.ry + pad * .6), e2 = ex * ex + ey * ey;
  if (e2 < 1.2) { const e = Math.sqrt(e2) || 1e-3, w = (1.2 - e) * 2.5; dx += ex / e * w; dy += ey / e * w; }
  const over = Math.max(pad - o.x, o.x - (W - pad), pad - o.y, o.y - (H - pad));
  if (over > -pad * .5) { const w = clamp((over + pad * .5) / pad, 0, 1) * 4, tx = W / 2 - o.x, ty = H / 2 - o.y, d = Math.hypot(tx, ty) || 1; dx += tx / d * w; dy += ty / d * w; }
  const turned = clamp(turnTo(o.a, Math.atan2(dy, dx)), -agility * dt, agility * dt);
  o.a += turned; o.turn += (turned / dt - o.turn) * Math.min(1, dt * 3);
}
// A slow loop around the middle, changing direction now and then.
function loopPull(o, radius, dt) {
  const m = Math.min(W, H);
  if (Math.random() < dt * .015) o.dir *= -1;
  const rx = (o.x - W / 2) / (W / m), ry = o.y - H / 2, r = Math.hypot(rx, ry) || 1, radial = clamp((radius - r) / radius, -1, 1);
  return [(-ry / r * o.dir + rx / r * radial * .9) * .5, (rx / r * o.dir + ry / r * radial * .9) * .5];
}
function stepRay(o, dt) {
  const m = Math.min(W, H);
  o.wander = clamp(o.wander + (Math.random() - .5) * dt * 1.4, -.8, .8);
  let dx = Math.cos(o.a) + Math.cos(o.a + o.wander) * .45, dy = Math.sin(o.a) + Math.sin(o.a + o.wander) * .45;
  const [lx, ly] = loopPull(o, m * .4, dt); dx += lx; dy += ly;
  steer(o, dx, dy, dt, .32, o.S * .35);
  // A few slow wingbeats, then a long glide with the wings held out.
  o.beat -= dt; if (o.beat < -rand(5, 9)) o.beat = rand(4, 7);
  const flapping = o.beat > 0;
  o.amp += ((flapping ? 1 : 0) - o.amp) * Math.min(1, dt * .8);
  o.phase += dt * 2 * (.25 + .75 * o.amp);
  o.speed += ((24 + 16 * o.amp) - o.speed) * Math.min(1, dt * .6);
  o.x += Math.cos(o.a) * o.speed * dt; o.y += Math.sin(o.a) * o.speed * dt;
  if (o.amp > .3) for (const side of [-1, 1]) { const tu = -.04 * o.S, tv = side * .48 * o.S; stampAt(energy, o, tu, tv, 1, .04 * o.amp); }
}
function stepTurtle(o, dt) {
  const m = Math.min(W, H);
  o.hunger = Math.min(1, o.hunger + dt * .02);
  o.wander = clamp(o.wander + (Math.random() - .5) * dt * 2, -.9, .9);
  let dx = Math.cos(o.a) + Math.cos(o.a + o.wander) * .5, dy = Math.sin(o.a) + Math.sin(o.a + o.wander) * .5;
  // A hungry turtle goes for the nearest jellyfish it can see.
  if (time >= o.retarget) {
    o.retarget = time + 1; o.prey = null;
    if (o.hunger > .45) { let best = m * .7; for (const j of animals) if (j.kind === 'jelly' && !j.eaten && j.life > 2) { const d = Math.hypot(j.x - o.x, j.y - o.y); if (d < best) { best = d; o.prey = j; } } }
  }
  if (o.prey && !o.prey.eaten) { const tx = o.prey.x - o.x, ty = o.prey.y - o.y, d = Math.hypot(tx, ty) || 1; dx += tx / d * 2.2; dy += ty / d * 2.2; }
  else { const [lx, ly] = loopPull(o, m * .3, dt); dx += lx; dy += ly; }
  steer(o, dx, dy, dt, .55, o.L * .9);
  // Both front flippers row together; each power stroke pushes it on.
  o.phase += dt * 1.5;
  const push = Math.max(0, Math.sin(o.phase));
  o.speed += ((14 + 26 * push * push) - o.speed) * Math.min(1, dt * 2.5);
  o.x += Math.cos(o.a) * o.speed * dt; o.y += Math.sin(o.a) * o.speed * dt;
  const hx = o.x + Math.cos(o.a) * o.L * .62, hy = o.y + Math.sin(o.a) * o.L * .62;
  for (const j of animals) if (j.kind === 'jelly' && !j.eaten && Math.hypot(j.x - hx, j.y - hy) < j.R * .9) { j.eaten = true; j.life = 0; o.hunger = Math.max(0, o.hunger - .5); o.prey = null; }
  if (push > .6) for (const side of [-1, 1]) stampAt(energy, o, .05 * o.L, side * .75 * o.L, 1, .03);
}
function stepJelly(o, dt) {
  o.life += dt;
  if (o.eaten) { if (o.life > 1.2) Object.assign(o, newJelly()); return; }
  // One pulse every few seconds: the bell squeezes, the jelly lurches, then it drifts.
  o.phase += dt * TAU / 2.8;
  const squeeze = Math.pow(Math.max(0, Math.sin(o.phase)), 3);
  o.v += (4 + 20 * squeeze - o.v) * Math.min(1, dt * 2);
  o.a += (noise(o.x * .004, time * .05 + o.spin) - .5) * dt * .8;
  steer(o, Math.cos(o.a), Math.sin(o.a), dt, .25, o.R * 3);
  const [ux, uy] = current(o.x, o.y, time);
  o.x += Math.cos(o.a) * o.v * dt + ux * .7 * dt; o.y += Math.sin(o.a) * o.v * dt + uy * .7 * dt;
  o.spin += dt * .03;
}
function stepAnimals(dt) { for (const o of animals) (o.kind === 'ray' ? stepRay : o.kind === 'turtle' ? stepTurtle : stepJelly)(o, dt); }
function stampAt(field, o, u, v, radius, amount) { const ca = Math.cos(o.a), sa = Math.sin(o.a); stamp(field, o.x + u * ca - v * sa, o.y + u * sa + v * ca, radius, amount); }

// ───────────────────────── wake and flashes
let energy = new Float32Array(0), energyNext = new Float32Array(0), heat = new Float32Array(0);
function cellOf(x, y) { const c = Math.floor(x / cw), r = Math.floor(y / ch); return c < 0 || r < 0 || c >= cols || r >= rows ? -1 : r * cols + c; }
function stamp(field, x, y, radius, amount) {
  const c0 = Math.floor(x / cw), r0 = Math.floor(y / ch);
  for (let r = r0 - radius; r <= r0 + radius; r++) for (let c = c0 - radius; c <= c0 + radius; c++) {
    if (c < 0 || r < 0 || c >= cols || r >= rows) continue;
    const d = Math.hypot(c - c0, (r - r0) * 1.4); if (d > radius + .5) continue;
    const i = r * cols + c; field[i] = Math.min(1.6, field[i] + amount * (1 - d / (radius + 1)));
  }
}
function stirAndSpread(dt) {
  for (const f of fish) if (f.alive) { const i = cellOf(f.x, f.y); if (i >= 0) energy[i] = Math.min(1.6, energy[i] + .012 + f.alarm * .03); }
  const s = shark; for (let k = NODES - 6; k < NODES; k++) { const i = cellOf(s.nodes[k * 2], s.nodes[k * 2 + 1]); if (i >= 0) energy[i] = Math.min(1.6, energy[i] + .05 + s.speed * .0012); }
  const decay = Math.exp(-dt * 1.5);
  for (let r = 0; r < rows; r++) for (let c = 0; c < cols; c++) {
    const i = r * cols + c, e = energy[i];
    energyNext[i] = (e * 4 + (c > 0 ? energy[i - 1] : e) + (c < cols - 1 ? energy[i + 1] : e) + (r > 0 ? energy[i - cols] : e) + (r < rows - 1 ? energy[i + cols] : e)) * .125 * decay;
  }
  [energy, energyNext] = [energyNext, energy];
  const cool = Math.exp(-dt * 2.2); for (let i = 0; i < heat.length; i++) heat[i] *= cool;
}

// ───────────────────────── rasterising the shark
const BODY = 1, EDGE = 2, FIN = 3, RIDGE = 4, EYE = 5, MARK = 6, PALE = 7, SHELL = 8, SCALE = 9, RIM = 10, RING = 11, CANAL = 12;
let flag = new Uint8Array(0), shade = new Float32Array(0), key = new Uint32Array(0), shadow = new Uint8Array(0), tint = new Uint8Array(0);
let jflag = new Uint8Array(0), jshade = new Float32Array(0), jkey = new Uint32Array(0);
const spine = new Float32Array(NODES * 2), arc = new Float32Array(NODES);
let arcLen = 1, plan = PLANS.great, finL = 0, finR = 0, hitFlag = 0, hitShade = 0, hitS = 0, hitV = 0, hitD = 0;

function inTri(px, py, ax, ay, bx, by, cx, cy) {
  const d1 = (px - bx) * (ay - by) - (ax - bx) * (py - by), d2 = (px - cx) * (by - cy) - (bx - cx) * (py - cy), d3 = (px - ax) * (cy - ay) - (cx - ax) * (py - ay);
  return !((d1 < 0 || d2 < 0 || d3 < 0) && (d1 > 0 || d2 > 0 || d3 > 0));
}
function sample(px, py, L) {
  let best = 1e18, bs = 0, side = 1, nx = 0, ny = 0;
  for (let k = 0; k < NODES - 1; k++) {
    const ax = spine[k * 2], ay = spine[k * 2 + 1], sx = spine[k * 2 + 2] - ax, sy = spine[k * 2 + 3] - ay, l2 = sx * sx + sy * sy || 1;
    const u = clamp(((px - ax) * sx + (py - ay) * sy) / l2, 0, 1), qx = ax + sx * u - px, qy = ay + sy * u - py, d2 = qx * qx + qy * qy;
    if (d2 < best) { best = d2; const l = Math.sqrt(l2); bs = (arc[k] + u * l) / arcLen; side = sx * (py - ay) - sy * (px - ax) >= 0 ? 1 : -1; nx = -sy / l * side; ny = sx / l * side; }
  }
  const a = Math.sqrt(best), s = bs, u = s * L, w = plan.width(s) * L;
  hitD = a; hitS = s; hitV = a * side;
  const head = plan.head;
  if (head && u < L * (head.sweep + head.depth)) {
    const r = a / (L * head.span), front = L * head.sweep * r * r, deep = L * head.depth * (1 - .2 * r ** 4);
    if (r <= 1 && u >= front && u <= front + deep) { hitFlag = r > .84 ? EYE : BODY; hitShade = r > .84 ? 0 : .62 - .2 * r + (u < front + L * .012 ? .1 : 0); return true; }
  }
  if (a <= w) {
    const across = a / (w || 1), facing = (nx * -.6 + ny * -.8) * across;
    let sh = .58 - across * across * .42 + facing * .26, f = BODY;
    if (s > plan.dorsal[0] && s < plan.dorsal[1] && across < .3) { f = RIDGE; sh = 1; }
    else if (s > plan.second[0] && s < plan.second[1] && across < .4) sh = Math.max(sh, .82);
    else if (plan.eye && s > plan.eye[0] && s < plan.eye[1] && across > .6) { f = EYE; sh = 0; }
    else if (s > plan.gills[0] && s < plan.gills[1] && across > .58) { if (Math.floor((s - plan.gills[0]) / (plan.gills[1] - plan.gills[0]) * 5) % 2 === 0) sh *= .45; }
    else if (s < .05) sh = Math.max(sh, .7);
    else if (plan.bars && s > .2 && s < .9 && across < .85 && Math.sin(s * TAU * 9 + .35 * Math.sin(hitV / L * 25 + s * 5)) > .65 - .5 * smooth(.2, .42, s)) f = MARK;
    hitFlag = f; hitShade = sh; return true;
  }
  const tip = side > 0 ? finR : finL, p = plan.pec;
  if (inTri(u, a, L * p.root, 0, L * p.back, 0, L * p.tip, tip) && !inTri(u, a, L * p.back, 0, L * (p.back + (p.tip - p.back) * .33), tip * .55, L * p.tip, tip)) { hitFlag = FIN; hitShade = .38 + .22 * (1 - clamp(a / tip, 0, 1)); return true; }
  const v = plan.pelvic;
  if (inTri(u, a, L * v.root, 0, L * v.back, 0, L * v.tip, L * v.reach) || inTri(u, a, L * .86, 0, L * .95, 0, L, L * plan.tail)) { hitFlag = FIN; hitShade = .36; return true; }
  return false;
}
const SUB = [[.25, .3], [.75, .3], [.25, .72], [.75, .72]];
function rasterShark() {
  const s = shark, L = s.L, n = s.nodes, swim = clamp(s.speed / 60, .4, 1.4);
  plan = PLANS[opts.kind];
  for (let k = 0; k < NODES; k++) {
    const t = k / (NODES - 1), a = Math.max(0, k - 1), b = Math.min(NODES - 1, k + 1);
    let tx = n[a * 2] - n[b * 2], ty = n[a * 2 + 1] - n[b * 2 + 1]; const tl = Math.hypot(tx, ty) || 1; tx /= tl; ty /= tl;
    const off = L * .05 * (.1 + .9 * Math.pow(t, 1.8)) * swim * Math.sin(s.phase - t * 5.2);
    spine[k * 2] = n[k * 2] - ty * off; spine[k * 2 + 1] = n[k * 2 + 1] + tx * off;
  }
  arc[0] = 0; for (let k = 1; k < NODES; k++) arc[k] = arc[k - 1] + Math.hypot(spine[k * 2] - spine[k * 2 - 2], spine[k * 2 + 1] - spine[k * 2 - 1]);
  arcLen = arc[NODES - 1] || 1;
  const bank = clamp(s.turn * .45, -.35, .35), flex = 1 + .06 * Math.sin(s.phase * .5);
  finR = L * plan.pec.reach * flex * (1 - bank); finL = L * plan.pec.reach * flex * (1 + bank);
  let x0 = 1e9, y0 = 1e9, x1 = -1e9, y1 = -1e9;
  for (let k = 0; k < NODES; k++) { x0 = Math.min(x0, spine[k * 2]); x1 = Math.max(x1, spine[k * 2]); y0 = Math.min(y0, spine[k * 2 + 1]); y1 = Math.max(y1, spine[k * 2 + 1]); }
  const reach = L * .36, skip = reach + Math.hypot(cw, ch);
  const c0 = Math.max(0, Math.floor((x0 - reach) / cw)), c1 = Math.min(cols - 1, Math.floor((x1 + reach) / cw));
  const r0 = Math.max(0, Math.floor((y0 - reach) / ch)), r1 = Math.min(rows - 1, Math.floor((y1 + reach) / ch));
  // Its shadow falls on the seabed, down and to the right.
  const sdc = Math.round(L * .06 / cw) + 1, sdr = Math.round(L * .045 / ch) + 1;
  for (let r = r0; r <= r1; r++) for (let c = c0; c <= c1; c++) {
    const x = c * cw, y = r * ch, centre = sample(x + cw / 2, y + ch / 2, L);
    if (!centre && hitD > skip) continue;
    const f = hitFlag, sh = hitShade, ss = hitS, vv = hitV;
    let hits = centre ? 1 : 0;
    for (const [fx, fy] of SUB) if (sample(x + fx * cw, y + fy * ch, L)) hits++;
    if (!hits) continue;
    const i = r * cols + c, cover = hits / 5;
    key[i] = (hash(Math.round(ss * 52), Math.round(vv / (cw * .9)), 1) * 4294967295) >>> 0;
    if (centre && cover >= .6) {
      flag[i] = f; shade[i] = clamp(sh + (hash(c, r, Math.floor(time * 6)) - .5) * .06, 0, 1); tint[i] = 0;
      if (c + sdc < cols && r + sdr < rows) shadow[(r + sdr) * cols + c + sdc] = 1;
    } else if (!flag[i] || flag[i] === EDGE) { flag[i] = EDGE; shade[i] = cover; tint[i] = 0; }
  }
}


// ───────────────────────── the other animals' bodies, seen from above. u runs forward along the heading, v across.
let hf = 0, hs = 0;
const frac = (x) => x - Math.floor(x);
function rayBody(o) {
  const S = o.S, amp = o.amp, ph = o.phase, fold = Math.cos(.5 * amp * Math.sin(ph)), tipU = -.04, tipV = .5 * fold;
  return (u, v) => {
    const un = u / S, vn = Math.abs(v) / S;
    if (un > .19 && un < .29 && vn > .045 && vn < .1 - (un - .19) * .3) { hf = FIN; hs = .3; return true; }           // the two horns at the mouth
    if (un < -.28 && un > -.78 && Math.abs(v) < cw * .32) { hf = BODY; hs = .25; return true; }                      // the whip of a tail
    if (un > .22 || un < -.3) return false;
    const hw = un >= tipU ? lerp(tipV, .1, Math.pow((un - tipU) / (.22 - tipU), .8)) : lerp(.07, tipV, Math.pow((un + .3) / (tipU + .3), 1.9));
    if (vn > hw) return false;
    const across = vn / tipV, lift = amp * Math.sin(ph - across * 1.4);
    if (un > .15 && un < .2 && vn > .07 && vn < .1) { hf = EYE; hs = 0; return true; }
    const px = (un - .07) / .07, py = (vn - .12) / .06;                                                              // pale shoulder patches
    if (px * px + py * py < 1) { hf = PALE; hs = .9; return true; }
    hf = BODY; hs = clamp(.5 - .22 * across * across + .3 * lift * across + (vn < .025 && un < .12 ? -.15 : 0), 0, 1); return true;
  };
}
function turtleBody(o) {
  const L = o.L, sweep = -.35 + .65 * Math.sin(o.phase), fx = Math.sin(sweep), fy = Math.cos(sweep);
  return (u, v) => {
    const un = u / L, vn = Math.abs(v) / L;
    // the shell: an oval, a little narrower behind, in plates
    const su = un + .02, hwS = .35 * Math.sqrt(Math.max(0, 1 - (su / (su > 0 ? .5 : .47)) ** 2));
    if (Math.abs(su) < .5 && vn < hwS) {
      const across = vn / (hwS || 1), hw = hwS * L, vp = vn * L, near = (d) => Math.abs(d) < cw * .5;
      const seam = (start, span, n) => near((frac((su - start) / span * n + .5) - .5) * span * L / n);
      // Plates: five down the middle, four down each side, and a ring of small ones at the rim, split by dark seams.
      let line = near(vp - .84 * hw) || near(vp - .36 * hw);
      if (across < .36) line = line || seam(-.44, .88, 5);
      else if (across < .84) line = line || seam(-.4, .8, 4);
      else line = line || seam(-.5, 1, 12);
      hf = line ? MARK : SHELL; hs = line ? .15 : clamp(.62 + .25 * (1 - across) - .2 * Math.max(0, -su), 0, 1); return true;
    }
    const hu = (un - .6) / .13, hv = vn / .1;                                                                        // head
    if (hu * hu + hv * hv < 1) { if (un > .6 && un < .67 && vn > .045 && vn < .08) { hf = EYE; hs = 0; return true; } hf = SCALE; hs = .6 - .2 * hv; return true; }
    if (un > .44 && un < .52 && vn < .075) { hf = SCALE; hs = .45; return true; }                                     // neck
    const qx = un - .26, qy = vn - .25, t = qx * fx + qy * fy, perp = Math.abs(qx * fy - qy * fx);                   // front flippers, rowing together
    if (t > 0 && t < .72 && perp < lerp(.12, .03, t / .72) * (t < .12 ? .8 + t * 1.6 : 1)) { hf = SCALE; hs = .55 - .25 * t; return true; }
    const rx = un + .38, ry = vn - .17, bx = -.6, by = .8, rt = rx * bx + ry * by, rp = Math.abs(rx * by - ry * bx); // rear flippers
    if (rt > 0 && rt < .2 && rp < lerp(.06, .015, rt / .2)) { hf = SCALE; hs = .4; return true; }
    if (un < -.47 && un > -.58 && vn < .025) { hf = SCALE; hs = .35; return true; }                                  // tail
    return false;
  };
}
function jellyBody(o) {
  const R = o.R * (1 - .16 * Math.pow(Math.max(0, Math.sin(o.phase)), 2));
  return (u, v) => {
    const x = u / R, y = v / R, r = Math.hypot(x, y);
    if (r > 1) return false;
    if (r > .82) { hf = RIM; hs = .85; return true; }
    for (let k = 0; k < 4; k++) {                                                                                     // the four rings of a moon jelly
      const a = o.spin + k * Math.PI / 2 + Math.PI / 4, cx = Math.cos(a) * .38, cy = Math.sin(a) * .38, d = Math.hypot(x - cx, y - cy);
      if (d > .1 && d < .21 && (x - cx) * cx + (y - cy) * cy > -.04) { hf = RING; hs = 1; return true; }
    }
    const ang = Math.atan2(y, x) - o.spin;
    if (r > .3 && Math.abs(frac(ang / (Math.PI / 8) + .5) - .5) < .08) { hf = CANAL; hs = .6; return true; }
    hf = BODY; hs = .3 + .25 * r; return true;
  };
}
// Rasterise one body into a layer: the centre and four corners of each cell are tested, like the shark.
function rasterBody(o, reach, fn, t, F, Sh, K, castShadow) {
  const ca = Math.cos(o.a), sa = Math.sin(o.a);
  const c0 = Math.max(0, Math.floor((o.x - reach) / cw)), c1 = Math.min(cols - 1, Math.floor((o.x + reach) / cw));
  const r0 = Math.max(0, Math.floor((o.y - reach) / ch)), r1 = Math.min(rows - 1, Math.floor((o.y + reach) / ch));
  const sdc = castShadow ? Math.round(castShadow / cw) + 1 : 0, sdr = castShadow ? Math.round(castShadow * .75 / ch) + 1 : 0;
  for (let r = r0; r <= r1; r++) for (let c = c0; c <= c1; c++) {
    const x = c * cw, y = r * ch;
    let dx = x + cw / 2 - o.x, dy = y + ch / 2 - o.y, u = dx * ca + dy * sa, v = -dx * sa + dy * ca;
    const centre = fn(u, v), f = hf, sh = hs;
    let hits = centre ? 1 : 0;
    for (const [fx, fy] of SUB) { const ex = x + fx * cw - o.x, ey = y + fy * ch - o.y; if (fn(ex * ca + ey * sa, -ex * sa + ey * ca)) hits++; }
    if (!hits) continue;
    const i = r * cols + c, cover = hits / 5;
    K[i] = (hash(Math.round(u / (cw * .9)), Math.round(v / (cw * .9)), t + 11) * 4294967295) >>> 0;
    if (centre && cover >= .6) {
      F[i] = f; Sh[i] = clamp(sh + (hash(c, r, Math.floor(time * 6)) - .5) * .06, 0, 1); if (F === flag) tint[i] = t;
      if (castShadow && c + sdc < cols && r + sdr < rows) shadow[(r + sdr) * cols + c + sdc] = 1;
    } else if (!F[i] || F[i] === EDGE) { F[i] = EDGE; Sh[i] = cover; if (F === flag) tint[i] = t; }
  }
}
// Tentacles trail behind each jelly and lag as the bell pulses.
function jellyStrands(o) {
  const out = [], back = o.a + Math.PI, squeeze = Math.max(0, Math.sin(o.phase));
  for (let k = 0; k < 9; k++) {
    const side = (k / 8 - .5) * 1.7, start = back + side;
    let x = o.x + Math.cos(start) * o.R * .9, y = o.y + Math.sin(start) * o.R * .9, a = back + side * .35;
    const n = Math.round(o.R / cw * (k % 3 === 1 ? 4.5 : 3) * (1 - .25 * squeeze));
    for (let j = 0; j < n; j++) {
      a = back + side * .3 + Math.sin(time * 1.6 + k * 1.3 + j * .55 - o.phase) * .45;
      x += Math.cos(a) * cw * .85; y += Math.sin(a) * ch * .6;
      out.push([x, y, a, j / n]);
    }
  }
  return out;
}
function rasterAnimals() {
  for (const o of animals) if (o.kind === 'ray') rasterBody(o, o.S * .8, rayBody(o), 1, flag, shade, key, o.S * .05);
}
function rasterAnimalsAbove() {
  for (const o of animals) if (o.kind === 'turtle') rasterBody(o, o.L * 1.05, turtleBody(o), 2, flag, shade, key, o.L * .12);
  for (const o of animals) if (o.kind === 'jelly' && !o.eaten) rasterBody(o, o.R * 1.1, jellyBody(o), 3, jflag, jshade, jkey, 0);
}

// ───────────────────────── drawing
const RAYSKIN = '.:;=+*#%', SHELLS = '=+*%', SCALES = 'o:;.', SKIN = ':;t%SX8#@', FINS = '%;tS:', RIDGES = '@8%', EDGE_HEAVY = ':;', EDGE_LIGHT = ".',`", MARKS = '#%@', ROCK = '.:;oO0@';
let ctx = null, pal = null, dpr = 1, gridLayer = null, colors = { dark: false, bg: [244, 244, 244], ink: [26, 32, 48] };
function hexRgb(h) { h = h.trim().replace('#', ''); if (h.length === 3) h = h.split('').map(x => x + x).join(''); const n = parseInt(h, 16); return [n >> 16 & 255, n >> 8 & 255, n & 255]; }
function palette() {
  const dark = colors.dark, bg = colors.bg, ink = colors.ink;
  const lo = dark ? [10, 11, 14] : ink, hi = dark ? [236, 240, 248] : bg;
  return {
    dark, bg: `rgb(${bg})`, bgRgb: bg, ink,
    tone(level, t = [1, 1, 1]) { const k = clamp(level / 255, 0, 1); const c = (j) => Math.round(clamp(lerp(lo[j], hi[j], k) * (1 + (t[j] - 1) * (dark ? 1 : .5)), 0, 255)); return `rgb(${c(0)},${c(1)},${c(2)})`; },
    glyphLit: dark ? 'rgb(14,15,19)' : `rgb(${ink})`, glyphShade: dark ? 'rgb(27,29,36)' : 'rgb(22,22,22)',
    grid: dark ? 'rgba(255,255,255,0.05)' : 'rgba(35,35,35,0.07)',
    wake: opts.wake === 'sea' ? (dark ? [110, 230, 255] : [40, 120, 150]) : ink, wakeAlpha: dark ? 1 : .5,
    eye: dark ? '#9aa0ad' : `rgb(${bg})`, fleck: dark ? '#fff' : `rgb(${bg})`,
  };
}
function layout(width, height, ratio) {
  dpr = ratio;
  W = width; H = height;
  cw = clamp(Math.round(W / 124), 8, 13); ch = Math.round(cw * 1.45);
  cols = Math.ceil(W / cw); rows = Math.ceil(H / ch);
  const n = cols * rows;
  energy = new Float32Array(n); energyNext = new Float32Array(n); heat = new Float32Array(n);
  flag = new Uint8Array(n); shade = new Float32Array(n); key = new Uint32Array(n); shadow = new Uint8Array(n); tint = new Uint8Array(n);
  jflag = new Uint8Array(n); jshade = new Float32Array(n); jkey = new Uint32Array(n);
  pal = palette();
}
function paintGrid() {
  gridLayer = document.createElement('canvas'); gridLayer.width = Math.round(W * dpr); gridLayer.height = Math.round(H * dpr);
  const g = gridLayer.getContext('2d'); g.fillStyle = pal.bg; g.fillRect(0, 0, gridLayer.width, gridLayer.height);
  if (opts.grid === 'on') {
    g.strokeStyle = pal.grid; g.lineWidth = 1; g.beginPath();
    for (let c = 0; c <= cols; c++) { const x = Math.round(c * cw * dpr) + .5; g.moveTo(x, 0); g.lineTo(x, gridLayer.height); }
    for (let r = 0; r <= rows; r++) { const y = Math.round(r * ch * dpr) + .5; g.moveTo(0, y); g.lineTo(gridLayer.width, y); }
    g.stroke();
  }
  // The rocks are part of the ground: drawn once, into the same layer.
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.font = `600 ${Math.round(ch * .74)}px ui-monospace, "SF Mono", SFMono-Regular, Menlo, monospace`; g.textAlign = 'center'; g.textBaseline = 'middle';
  for (let i = 0; i < rock.length; i++) {
    if (!rock[i]) continue;
    const c = i % cols, r = (i / cols) | 0, h = rockH[i];
    // Lit from the top left: a cell whose neighbour up-left is lower catches the light.
    const up = r > 0 && c > 0 ? rockH[i - cols - 1] : 0, lit = clamp(.5 + (h - up) * 2.2, 0, 1);
    g.fillStyle = pal.tone(pal.dark ? 12 + h * 22 + lit * 14 : 205 + (1 - h) * 25 + lit * 15);
    g.fillRect(c * cw + 1, r * ch + 1, cw - 1, ch - 1);
    g.fillStyle = pal.dark ? pal.tone(34 + h * 30) : pal.tone(120 + (1 - h) * 50);
    g.fillText(ROCK[Math.floor(hash(c, r, 9) * 3 + h * 4) % ROCK.length], c * cw + cw / 2, r * ch + ch / 2 + 1);
  }
}

function draw() {
  flag.fill(0); shadow.fill(0); jflag.fill(0);
  rasterAnimals(); rasterShark(); rasterAnimalsAbove();
  ctx.setTransform(1, 0, 0, 1, 0, 0); ctx.drawImage(gridLayer, 0, 0); ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.font = `600 ${Math.round(ch * .74)}px ui-monospace, "SF Mono", SFMono-Regular, Menlo, monospace`; ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
  // The shark's shadow on the seabed.
  ctx.fillStyle = pal.dark ? 'rgba(0,0,0,.55)' : 'rgba(35,35,35,.08)';
  for (let i = 0; i < shadow.length; i++) if (shadow[i] && !flag[i]) ctx.fillRect((i % cols) * cw + 1, ((i / cols) | 0) * ch + 1, cw - 1, ch - 1);
  // Seagrass: blades lying in the current, swaying, pushed aside where the shark passes.
  const [cr, cg, cb] = pal.ink;
  for (const g of grass) {
    const [ux, uy] = current(g.x, g.y, time), base = Math.atan2(uy, ux);
    for (const b of g.blades) {
      const sway = Math.sin(time * 1.3 + b.phase) * .35;
      let a = base + b.off + sway, x = g.x, y = g.y;
      for (let k = 0; k < b.len; k++) {
        const t = (k + 1) / b.len;
        a += turnTo(a, g.bendA) * g.bend * .35 * t;
        x += Math.cos(a) * cw * .9; y += Math.sin(a) * ch * .55;
        const i = cellOf(x, y); if (i < 0 || flag[i]) continue;
        ctx.fillStyle = `rgba(${cr},${cg},${cb},${(.42 - .22 * t).toFixed(2)})`;
        ctx.fillText(strokeFor(a), (i % cols) * cw + cw / 2, ((i / cols) | 0) * ch + ch / 2 + 1);
      }
    }
  }
  // The wake: small lit squares where the water is stirred.
  if (opts.wake !== 'off') {
    const sz = Math.max(2, Math.round(cw * .19)) + 1, [wr, wg, wb] = pal.wake;
    for (let i = 0; i < energy.length; i++) {
      const e = energy[i]; if (e < .45 || flag[i]) continue;
      const a = Math.min(1, (Math.floor((e - .45) * 5) + 1) / 6) * pal.wakeAlpha * (shadow[i] ? .3 : 1);
      ctx.fillStyle = `rgba(${wr},${wg},${wb},${a.toFixed(2)})`;
      ctx.fillRect(Math.round((i % cols) * cw + cw * .66 - sz / 2), Math.round(((i / cols) | 0) * ch + ch * .64 - sz / 2), sz, sz);
    }
  }
  for (let i = 0; i < heat.length; i++) { const h = heat[i]; if (h < .08) continue; ctx.fillStyle = pal.dark ? `rgba(255,${h > .5 ? 120 : 40},${h > .5 ? 60 : 40},${(h > .5 ? h : h * 1.6).toFixed(2)})` : `rgba(35,35,35,${(h * .8).toFixed(2)})`; ctx.fillText(h > .6 ? '*' : '·', (i % cols) * cw + cw / 2, ((i / cols) | 0) * ch + ch / 2 + 1); }
  // Fish: one dash a cell, nearer ones brighter, glinting when they turn or panic; dim when hidden among rocks.
  const taken = new Uint8Array(cols * rows);
  for (let pass = 0; pass < 2; pass++) for (const f of fish) {
    if (!f.alive || (f.depth > .78 ? 0 : 1) !== pass) continue;
    const i = cellOf(f.x, f.y); if (i < 0 || taken[i] || flag[i] || jflag[i]) continue; taken[i] = 1;
    const glint = clamp(Math.abs(f.turn) / 3.5, 0, 1), v = .3 + .4 * (f.depth - .55) / .45 + .3 * Math.max(glint, f.alarm);
    const a = [.28, .42, .58, .74, .9][clamp(Math.floor(v * 5), 0, 4)] * (f.hidden ? .45 : 1);
    ctx.fillStyle = `rgba(${cr},${cg},${cb},${a})`;
    ctx.fillText('-', (i % cols) * cw + cw / 2, ((i / cols) | 0) * ch + ch / 2 + 1);
  }
  // The shark: a block of skin tone per cell with a dark glyph on it; soft glyphs alone at the edges.
  for (let i = 0; i < flag.length; i++) {
    const f = flag[i]; if (!f || jflag[i]) continue;
    const x = (i % cols) * cw, y = ((i / cols) | 0) * ch, k = key[i], sh = shade[i];
    if (tint[i]) { drawAnimalCell(f, x, y, k, sh, tint[i]); continue; }
    const tone = plan.tone;
    const roll = hash(k, Math.floor(time * 2.4 + (k % 997) / 97), 7);
    if (f === EDGE) { const set = sh >= .5 ? EDGE_HEAVY : EDGE_LIGHT; ctx.fillStyle = pal.tone(70 + sh * 80, tone); ctx.fillText(set[(k >>> 8) % set.length], x + cw / 2, y + ch / 2 + 1); continue; }
    let level, glyph;
    if (f === RIDGE) { level = 226; glyph = RIDGES[(k >>> 8) % RIDGES.length]; }
    else if (f === EYE) { level = 12; glyph = 'o'; }
    else if (f === MARK) { level = 24 + sh * 22; glyph = MARKS[(k >>> 8) % MARKS.length]; }
    else if (f === FIN) { level = 40 + sh * 120; glyph = FINS[(k >>> 8) % FINS.length]; }
    else { level = 46 + sh * 160; glyph = SKIN[clamp(Math.floor((1 - sh) * 8.99) + ((k >>> 4) % 3) - 1, 0, SKIN.length - 1)]; }
    ctx.fillStyle = pal.tone(level, tone); ctx.fillRect(x + 1, y + 1, cw - 1, ch - 1);
    ctx.fillStyle = f === EYE ? pal.eye : f === MARK ? pal.tone(70, tone) : roll < .05 ? pal.fleck : sh > .55 ? pal.glyphLit : pal.glyphShade;
    ctx.fillText(glyph, x + cw / 2, y + ch / 2 + 1);
  }
  drawJellies();
}
// The manta (tint 1) is dark slate with pale shoulders; the turtle (tint 2) has a brown plated shell and green-grey skin.
const TONES = [null, [.84, .94, 1.14], [1.08, 1.0, .78], [.92, .9, 1.25]];
function drawAnimalCell(f, x, y, k, sh, t) {
  const tone = t === 2 && f !== SHELL && f !== MARK ? [.94, 1.04, .9] : TONES[t];
  if (f === EDGE) { const set = sh >= .5 ? EDGE_HEAVY : EDGE_LIGHT; ctx.fillStyle = pal.tone(60 + sh * 70, tone); ctx.fillText(set[(k >>> 8) % set.length], x + cw / 2, y + ch / 2 + 1); return; }
  let level, glyph;
  if (f === EYE) { level = 10; glyph = 'o'; }
  else if (t === 1) {
    if (f === PALE) { level = pal.dark ? 200 : 240; glyph = '~'; } else if (f === FIN) { level = pal.dark ? 30 + sh * 60 : 110; glyph = ';'; }
    else { level = pal.dark ? 26 + sh * 120 : 110 + sh * 100; glyph = RAYSKIN[clamp(Math.floor((1 - sh) * 7.99) + ((k >>> 4) % 3) - 1, 0, RAYSKIN.length - 1)]; }
  } else {
    if (f === MARK) { level = pal.dark ? 22 : 80; glyph = (k >>> 8) % 2 ? ':' : '.'; }
    else if (f === SHELL) { level = pal.dark ? 60 + sh * 130 : 140 + sh * 90; glyph = SHELLS[clamp(Math.floor((1 - sh) * 3.99), 0, 3)]; }
    else { level = pal.dark ? 50 + sh * 130 : 130 + sh * 100; glyph = SCALES[(k >>> 6) % SCALES.length]; }
  }
  ctx.fillStyle = pal.tone(level, tone); ctx.fillRect(x + 1, y + 1, cw - 1, ch - 1);
  ctx.fillStyle = f === EYE ? pal.eye : sh > .55 || level > 120 ? pal.glyphLit : pal.glyphShade;
  ctx.fillText(glyph, x + cw / 2, y + ch / 2 + 1);
}
// Jellies sit near the surface, over everything: a see-through bell, its rings, and trailing strands.
function drawJellies() {
  const tone = TONES[3];
  for (const o of animals) {
    if (o.kind !== 'jelly' || o.eaten) continue;
    const fade = clamp(o.life / 2, 0, 1);
    for (const [x, y, a, t] of jellyStrands(o)) {
      const i = cellOf(x, y); if (i < 0 || jflag[i] || flag[i]) continue;
      ctx.fillStyle = pal.tone(pal.dark ? 190 - t * 90 : 120 + t * 80, tone).replace('rgb', 'rgba').replace(')', `,${((.7 - .5 * t) * fade).toFixed(2)})`);
      ctx.fillText(strokeFor(a), (i % cols) * cw + cw / 2, ((i / cols) | 0) * ch + ch / 2 + 1);
    }
  }
  for (let i = 0; i < jflag.length; i++) {
    const f = jflag[i]; if (!f) continue;
    const x = (i % cols) * cw, y = ((i / cols) | 0) * ch, k = jkey[i], sh = jshade[i];
    if (f === EDGE) { ctx.fillStyle = pal.tone(pal.dark ? 120 + sh * 60 : 150, tone); ctx.fillText(sh >= .5 ? ':' : '.', x + cw / 2, y + ch / 2 + 1); continue; }
    const level = f === RING ? 230 : f === RIM ? 175 : f === CANAL ? 120 : 70 + sh * 60;
    ctx.globalAlpha = f === BODY || f === CANAL ? .55 : .85;
    ctx.fillStyle = pal.tone(pal.dark ? level : 255 - (255 - level) * .55, tone); ctx.fillRect(x + 1, y + 1, cw - 1, ch - 1);
    ctx.globalAlpha = 1;
    ctx.fillStyle = pal.dark ? 'rgba(20,18,40,.8)' : 'rgba(40,36,70,.65)';
    ctx.fillText(f === RING ? 'o' : f === RIM ? ((k >>> 8) % 2 ? "'" : '`') : f === CANAL ? '.' : ' ', x + cw / 2, y + ch / 2 + 1);
  }
}
function strokeFor(angle) { let a = ((angle % Math.PI) + Math.PI) % Math.PI; if (a < Math.PI / 8 || a > 7 * Math.PI / 8) return '-'; if (a < 3 * Math.PI / 8) return '\\'; if (a < 5 * Math.PI / 8) return '|'; return '/'; }

const STEP = 1 / 60;
let acc = 0;
function step() { stepShark(STEP); stepAnimals(STEP); stepFish(STEP); stepGrass(STEP); stirAndSpread(STEP); time += STEP; }

return {
  /** Size the world to a `width` x `height` area (CSS pixels) at `ratio` device pixels each, and seed it afresh. */
  resize(width, height, ratio, theme) {
    if (theme) colors = theme;
    layout(width, height, ratio);
    seedSeabed(); seedPet(); seedAnimals(); seedFish(); paintGrid();
  },
  /** New colors: `{ dark, bg: [r, g, b], ink: [r, g, b] }`. Repaints the ground. */
  setColors(theme) { colors = theme; if (W) { pal = palette(); paintGrid(); } },
  /** Run the world forward `seconds`, in fixed steps, at most a quarter second at a time. */
  advance(seconds) {
    acc += Math.min(.25, Math.max(0, seconds));
    while (acc >= STEP) { step(); acc -= STEP; }
  },
  /** Draw the world into `context`, whose transform is set to CSS pixels. */
  draw(context) { if (!W) return; ctx = context; draw(); },
};
}
