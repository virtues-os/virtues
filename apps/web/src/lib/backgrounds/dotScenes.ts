/**
 * The scenes the dots style draws (lib/backgrounds/dots.ts). A scene stands
 * along the bottom of the window: layers from far to near, each a skyline
 * `h(u, t)`, a sky above them, and for some a figure that stands in front
 * of every layer. A scene says how dark each point is, from 0 to 1, and
 * the renderer turns that into the size of a dot.
 *
 * Everything is a function of the place and the time alone, so a frame
 * needs nothing from the one before (agents/build/backgrounds.md,
 * "Renderers"). Lengths are in units of the strip's height: `u` runs
 * across from 0 to the strip's aspect, and `hb` is the height above the
 * bottom edge, 0 to 1.
 *
 * A dot is about 0.015 of the strip's height, so a shape narrower than
 * about 0.06, or a texture that repeats faster than about 0.05, draws as
 * speckle. In Dark the ink is light, so the tone of a lit thing is turned
 * round there (`lit`).
 *
 * ASCII draws its own five scenes (lib/backgrounds/scenes.ts): a character
 * grid is too coarse for these.
 */
import { clamp, crest, fbm, fract, hash, noise, smooth, type SceneContext } from './scenes';

export type DotSceneId = 'ringed' | 'system' | 'spaceship' | 'tree' | 'moonrise' | 'pines' | 'lake' | 'mountains' | 'sea' | 'fields' | 'dunes' | 'city';

/** A dot's place in the renderer's grid. */
export interface Cell {
	c: number;
	r: number;
}

/** What a shader knows about its point: the skyline above it, its slope there and over a wider stretch, and the dot's cell. */
export interface DotInfo extends Cell {
	h: number;
	slope: number;
	/** The slope over a wider stretch, which says which way a whole face looks. */
	broad: number;
	aspect: number;
}

export interface DotLayer {
	/** How dark the layer is at its darkest; far layers are fainter. */
	tone: number;
	/** How far above a nearer layer's skyline this one stays faint, as mist. */
	haze?: number;
	/** A level surface, such as water. */
	flat?: boolean;
	h(u: number, t: number): number;
	shade?(u: number, hb: number, t: number, s: SceneContext, info: DotInfo): number;
}

export interface DotScene {
	/** Far to near. */
	layers: DotLayer[];
	/** How strong the sky's ink is, as a share of the strongest. A scene whose picture is in its sky sets 1. */
	skyInk?: number;
	sky(u: number, hb: number, t: number, s: SceneContext, g: Cell): number;
	/** A figure in front of every layer: its tone at a point, or -1 where it is not. */
	front?(u: number, hb: number, t: number, s: SceneContext): number;
}

/** Noise folded at its middle, which gives creases: ridgelines and gullies. */
function ridged(x: number, y: number, octaves = 3): number {
	let sum = 0, amp = 0.5, f = 1;
	for (let i = 0; i < octaves; i++) { sum += amp * (1 - Math.abs(2 * noise(x * f, y * f) - 1)); f *= 2.1; amp *= 0.5; }
	return sum / (1 - Math.pow(0.5, octaves));
}
/** A range of peaks: each stretch `w` wide holds one peak with its own height and spread. */
function range(u: number, seed: number, w: number, lo: number, hi: number): number {
	const i = Math.floor(u / w);
	let h = 0;
	for (let j = i - 2; j <= i + 2; j++) {
		const c = (j + 0.5 + 0.6 * (hash(j, seed) - 0.5)) * w;
		const peak = lo + (hi - lo) * Math.pow(hash(j, seed + 1), 1.3);
		// Each peak has its own two flanks, so no two are the same shape.
		const d = u - c;
		const half = w * (0.5 + 0.75 * hash(j, seed + (d < 0 ? 2 : 5)));
		const k = 1 - Math.abs(d) / half;
		if (k > 0) h = Math.max(h, peak * Math.pow(k, 0.95 + 0.5 * hash(j, seed + 6)));
	}
	return h + 0.04 * (ridged(u * 4.5, seed, 2) - 0.5);
}
/** A stand of conifers: the height the trees add above the ground at `u`. */
function conifers(u: number, seed: number, w: number, lo: number, hi: number, share: number): number {
	const i = Math.floor(u / w);
	let h = 0;
	for (let j = i - 1; j <= i + 1; j++) {
		if (hash(j, seed + 3) > share) continue;
		const c = (j + 0.5 + 0.7 * (hash(j, seed) - 0.5)) * w;
		const ht = lo + (hi - lo) * hash(j, seed + 1);
		const half = w * (0.3 + 0.22 * hash(j, seed + 2));
		const k = 1 - Math.abs(u - c) / half;
		// Boughs step in toward the tip.
		if (k > 0) h = Math.max(h, ht * (k - 0.07 * fract(k * 5)));
	}
	return h;
}
/** A sun: a full disk, a glow around it, and haze that thickens toward the horizon. */
function sun(u: number, hb: number, cu: number, ch: number, r: number): number {
	const d = Math.hypot(u - cu, hb - ch);
	if (d < r) return 0.5 + 0.16 * (d / r);
	return 0.3 * Math.exp(-(d - r) / (r * 1.5));
}
/** A crescent moon with the rest of its disk faint. */
function moon(u: number, hb: number, cu: number, ch: number, r: number): number {
	const d = Math.hypot(u - cu, hb - ch);
	if (d > r) return 0.12 * Math.exp(-(d - r) / (r * 0.9));
	return Math.hypot(u - cu - r * 0.55, hb - ch - r * 0.18) > r * 0.92 ? 0.85 : 0.1;
}
/** Stars sit on the dot grid, so each is one dot. Each wavers slowly. */
function stars(hb: number, t: number, g: Cell, low: number): number {
	if (hb < low) return 0;
	const k = hash(g.c * 3 + 11, g.r * 5 + 7);
	if (k < 0.972) return 0;
	return (0.14 + 0.5 * hash(g.c + 5, g.r + 9)) * (0.65 + 0.35 * Math.sin(t * 0.7 + k * 500)) * smooth(low, low + 0.15, hb);
}
/** Cloud in long thin bars above `low`. */
function clouds(u: number, hb: number, t: number, low: number): number {
	if (hb < low) return 0;
	const k = smooth(0.52, 0.7, fbm(u * 1.1 - t * 0.006, hb * 7, 4)) * smooth(low, low + 0.14, hb);
	return k * (0.1 + 0.1 * fbm(u * 6, hb * 20, 2));
}
/** Haze that thickens toward the horizon. */
const haze = (hb: number, horizon: number, amount: number) => amount * (1 - smooth(horizon, horizon + 0.42, hb));

/** The rock or sand of a layer that names no shade of its own. */
function ground(tone: number, u: number, hb: number, info: DotInfo): number {
	const depth = info.h - hb;
	const lit = 1 + 0.3 * clamp(-info.broad * 0.9, -1, 1);
	const streak = fbm(u * 7 + info.h * 4, hb * 3, 2);
	return tone * lit * (0.86 + 0.28 * (streak - 0.5)) * (0.84 + 0.16 * clamp(depth / 0.12));
}
/** Rock with snow above `line`: bright on the side that faces the light, in shadow on the other. */
function alpine(tone: number, u: number, hb: number, info: DotInfo, line: number): number {
	const depth = info.h - hb;
	const cap = info.h - line;
	const facing = info.broad > 0;
	if (cap > 0 && depth < cap * (0.5 + 0.45 * fbm(u * 6, hb * 6, 2))) return facing ? 0.03 : 0.5 * tone;
	// Each face is one plane: pale where it looks at the light and dark where it looks away.
	const gully = ridged(u * 7, hb * 2, 2);
	return tone * (facing ? 0.5 : 1.15) * (0.86 + 0.26 * (gully - 0.5));
}

/** A point turned by `a` radians about the origin. */
function turn(dx: number, dy: number, a: number): { x: number; y: number } {
	const c = Math.cos(a), k = Math.sin(a);
	return { x: dx * c + dy * k, y: -dx * k + dy * c };
}
/** How brightly a ball is lit at a point on it, 0 to 1, or -1 off the ball. The light comes from (lx, ly, lz). */
function ball(dx: number, dy: number, r: number, lx: number, ly: number, lz: number): number {
	const d2 = (dx * dx + dy * dy) / (r * r);
	if (d2 > 1) return -1;
	const nz = Math.sqrt(1 - d2);
	return Math.max(0, (dx / r) * lx + (dy / r) * ly + nz * lz);
}
/** A lit thing as dots: in Dark the lit side is the large dots, in Light the shaded side is. */
function lit(b: number, s: SceneContext): number { return s.dark ? 0.05 + 0.95 * b : 0.14 + 0.8 * (1 - b); }
/** Ink that is solid in Light and a quiet gray in Dark, for a shape seen against the light. */
function solid(s: SceneContext): number { return s.dark ? 0.3 : 0.92; }
/** Stars over the whole sky, a little smaller on paper. */
function starfield(hb: number, t: number, g: Cell, s: SceneContext): number { return stars(hb, t, g, -1) * (s.dark ? 1 : 0.7); }

const SHORE = 0.46;
const HORIZON = 0.42;

function lakeFar(u: number): number { return SHORE + 0.05 + range(u + 0.4, 71, 0.34, 0.12, 0.42); }
function lakeNear(u: number): number {
	const base = SHORE + 0.02 + 0.07 * smooth(0.3, 0.75, fbm(u * 1.3 + 9, 2, 3));
	return base + conifers(u, 23, 0.045, 0.035, 0.08, 0.9);
}

export const DOT_SCENES: Record<DotSceneId, DotScene> = {
	// Three ranges with snow on the far one, haze in the valleys between
	// them, and a stand of pines on the near slope.
	mountains: {
		layers: [
			{ tone: 0.4, haze: 0.2, h(u, t) { return 0.42 + range(u + t * 0.002, 11, 0.3, 0.16, 0.5); }, shade(u, hb, t, s, info) { return alpine(0.4, u, hb, info, 0.7); } },
			{ tone: 0.52, haze: 0.16, h(u, t) { return 0.26 + range(u + 0.9 + t * 0.004, 31, 0.24, 0.06, 0.3); }, shade(u, hb, t, s, info) { return alpine(0.52, u, hb, info, 2); } },
			{
				tone: 0.9,
				h(u, t) {
					const x = u + t * 0.009;
					return 0.05 + 0.2 * smooth(0.25, 0.75, fbm(x * 1.6 + 21, 4.1, 4)) + conifers(x, 5, 0.06, 0.07, 0.15, 0.8);
				},
				shade(u, hb, t, s, info) { return 0.8 + 0.16 * Math.sin((info.h - hb) * 90); },
			},
		],
		sky(u, hb, t, s, g) {
			if (s.dark) return Math.max(moon(u, hb, s.aspect * 0.78, 0.84, 0.06), stars(hb, t, g, 0.4));
			return Math.max(haze(hb, 0.45, 0.07), clouds(u, hb, t, 0.6));
		},
	},
	// Open water under a low sun. The swell runs faster and wider toward
	// the bottom edge, the sun's light lies in a column on the water, and a
	// lighthouse stands on the headland.
	sea: {
		layers: [
			{
				tone: 0.62,
				haze: 0,
				h(u) {
					const k = clamp(1 - u / 1.5);
					if (k <= 0) return -1;
					const land = HORIZON + k * range(u, 51, 0.24, 0.07, 0.3);
					const d = Math.abs(u - 1.02);
					return d < 0.011 ? land + 0.1 : d < 0.024 ? land + 0.02 : land;
				},
				shade(u, hb, t, s, info) {
					// The lamp turns: lit one moment in four.
					if (Math.abs(u - 1.02) < 0.011 && info.h - hb < 0.03) return fract(t / 6) < 0.3 || !s.dark ? 1 : 0.25;
					return ground(0.62, u, hb, info);
				},
			},
			{
				tone: 0.5,
				flat: true,
				h(u, t) {
					// Two sails on the horizon, crossing slowly.
					const x = fract((u - t * 0.003) / 1.9) * 1.9;
					const a = Math.abs(x - 0.55), b = Math.abs(x - 1.32);
					const sail = Math.max(a < 0.03 ? 0.1 * (1 - a / 0.03) : 0, b < 0.02 ? 0.06 * (1 - b / 0.02) : 0);
					return HORIZON + sail;
				},
				shade(u, hb, t, s, info) {
					if (hb > HORIZON) return 0.85;
					const k = (HORIZON - hb) / HORIZON;
					// Swell in long lines, each row a little out of step with the one above.
					const swell = 0.5 + 0.5 * Math.sin(u * (5 + 16 * (1 - k)) - t * (0.3 + 0.8 * k) + info.r * 2.4 + 1.5 * Math.sin(u * 1.3 + info.r * 0.7));
					const tone = (0.1 + 0.42 * k) * (0.3 + 0.7 * swell * swell);
					// The sun's light lies in a column that widens toward you and breaks on the swell.
					const off = Math.abs(u - s.aspect * 0.7);
					const glint = clamp(1 - off / (0.035 + 0.17 * k));
					const broken = 0.5 + 0.5 * Math.sin(u * 34 * (1 - 0.5 * k) + info.r * 1.9 - t * 1.2);
					return Math.max(tone, 0.95 * glint * (0.35 + 0.65 * broken));
				},
			},
		],
		sky(u, hb, t, s, g) {
			const disk = sun(u, hb, s.aspect * 0.7, HORIZON + 0.05, 0.13);
			if (s.dark) return Math.max(disk, stars(hb, t, g, 0.55));
			return Math.max(disk, haze(hb, HORIZON, 0.08), clouds(u, hb, t, 0.68));
		},
	},
	// Rolling country: far hills with a line of poplars, a meadow with
	// trees, a barn and crop rows, and grass at the front that leans as the
	// wind crosses it.
	fields: {
		layers: [
			{
				tone: 0.24,
				haze: 0.14,
				h(u) {
					const base = 0.54 + 0.07 * Math.sin(u * 2.3 + 1) + 0.06 * fbm(u * 3 + 5, 1, 3);
					const k = fract(u / 0.04);
					const poplar = u > 0.9 && u < 1.7 && Math.abs(k - 0.5) < 0.3 ? (0.05 + 0.03 * hash(Math.floor(u / 0.04), 8)) * Math.pow(1 - Math.abs(k - 0.5) / 0.3, 0.5) : 0;
					return base + poplar;
				},
			},
			{
				tone: 0.56,
				haze: 0.1,
				h(u) {
					const g = meadow(u);
					const w = 0.14, i = Math.floor(u / w);
					// A barn with a pitched roof.
					const b = (u - 1.95) / 0.07;
					if (Math.abs(b) < 1) return g + 0.05 + 0.04 * (1 - Math.abs(b));
					if (hash(i, 5) < 0.5) return g;
					const dx = (u - (i + 0.3 + 0.4 * hash(i, 6)) * w) / 0.045;
					return Math.abs(dx) < 1 ? g + 0.1 * (0.8 + 0.4 * hash(i, 7)) * Math.sqrt(1 - dx * dx) : g;
				},
				shade(u, hb, t, s, info) {
					const g = meadow(u);
					if (hb > g) return 0.8;
					// Crop rows fan out from a point above the hill, in fields that differ.
					const field = Math.floor((u + 0.4 * hb) / 0.42);
					const dir = (hash(field, 12) - 0.5) * 1.6;
					const row = 0.5 + 0.5 * Math.sin((u + dir * (g - hb)) * (70 + 50 * hash(field, 13)));
										return (0.22 + 0.2 * hash(field, 14)) * (0.55 + 0.75 * row);
				},
			},
			{
				tone: 0.86,
				h(u, t) { return 0.12 + 0.05 * Math.sin(u * 2.2 + 0.4) + 0.02 * fbm(u * 6, 2, 3) ; },
				shade(u, hb, t) {
					const wave = Math.sin(u * 7 - t * 0.9 + hb * 5);
					const gust = fbm(u * 2.5 - t * 0.12, hb * 2, 3);
					return 0.3 + 0.62 * (0.5 + 0.5 * wave) * (0.5 + gust);
				},
			},
		],
		sky(u, hb, t, s, g) {
			if (s.dark) return Math.max(moon(u, hb, s.aspect * 0.24, 0.86, 0.05), stars(hb, t, g, 0.5));
			return Math.max(sun(u, hb, s.aspect * 0.8, 0.84, 0.06) * 0.8, haze(hb, 0.55, 0.06), clouds(u, hb, t, 0.62));
		},
	},
	// Three lines of dunes creeping downwind: lit on the windward side,
	// dark in the lee, with ripples that follow the sand.
	dunes: {
		layers: [
			duneLine(0.2, 0.5, 0.08, 0.12, 0.7, 0.2, 0.0015, 1),
			duneLine(0.46, 0.3, 0.1, 0.14, 1.05, 0.62, 0.003, 4),
			duneLine(0.9, 0.05, 0.12, 0.17, 0.75, 0.08, 0.006, 7),
		],
		sky(u, hb, t, s, g) {
			if (s.dark) return Math.max(moon(u, hb, s.aspect * 0.7, 0.82, 0.07), stars(hb, t, g, 0.45));
			return Math.max(sun(u, hb, s.aspect * 0.7, 0.8, 0.085), haze(hb, 0.5, 0.05));
		},
	},
	// A skyline in three rows. Towers step back toward their tops and
	// carry masts, and windows in the near row light and go dark a few at
	// a time, more of them lit in Dark.
	city: {
		layers: [
			{ tone: 0.18, haze: 0.14, h(u) { return tower(u, 0.07, 0, 1, 0.42, 0.24, 0.93, 0.16); } },
			{ tone: 0.4, haze: 0.12, h(u) { return tower(u, 0.1, 0.2, 21, 0.24, 0.3, 0.9, 0.18); } },
			{
				tone: 0.9,
				h(u) { return tower(u, 0.15, 0.37, 41, 0.14, 0.4, 0.86, 0.14); },
				shade(u, hb, t, s, info) {
					const b = Math.floor(u / 0.15 + 0.37);
					const kind = hash(b, 50);
					// Some towers have bands of glass and some have separate windows.
					const pane = kind > 0.6 ? info.r % 3 !== 0 : info.c % 2 === 1 && info.r % 2 === 0;
					if (!pane || info.h - hb < 0.03) return 0.42;
					const turn = Math.floor(t / 11 + hash(info.c, info.r) * 9);
					const lit = hash(info.c * 7 + turn, info.r) > (s.dark ? 0.5 : 0.86);
					return lit ? 1 : 0.42;
				},
			},
		],
		sky(u, hb, t, s, g) {
			if (s.dark) return Math.max(moon(u, hb, s.aspect * 0.2, 0.86, 0.05), stars(hb, t, g, 0.6), haze(hb, 0.3, 0.1));
			return Math.max(haze(hb, 0.4, 0.08), clouds(u, hb, t, 0.68));
		},
	},
	// Four ranks of conifers with mist between them.
	pines: {
		layers: [
			{ tone: 0.16, haze: 0.2, h(u, t) { const x = u + t * 0.001; return 0.6 + 0.09 * fbm(x * 1.4, 3, 3) + conifers(x, 61, 0.035, 0.03, 0.07, 0.95); } },
			{ tone: 0.32, haze: 0.2, h(u, t) { const x = u + t * 0.002; return 0.42 + 0.1 * fbm(x * 1.1 + 4, 5, 3) + conifers(x, 62, 0.06, 0.07, 0.15, 0.9); } },
			{ tone: 0.56, haze: 0.2, h(u, t) { const x = u + t * 0.004; return 0.24 + 0.08 * fbm(x * 0.9 + 8, 7, 3) + conifers(x, 63, 0.1, 0.12, 0.26, 0.85); } },
			{
				tone: 0.94,
				h(u, t) { const x = u + t * 0.008; return 0.03 + 0.05 * fbm(x * 0.8 + 2, 9, 2) + conifers(x, 64, 0.17, 0.26, 0.6, 0.62); },
				shade(u, hb, t, s, info) { return 0.84 + 0.16 * Math.sin((info.h - hb) * 80); },
			},
		],
		sky(u, hb, t, s, g) {
			if (s.dark) return Math.max(moon(u, hb, s.aspect * 0.66, 0.86, 0.055), stars(hb, t, g, 0.6));
			return Math.max(sun(u, hb, s.aspect * 0.66, 0.8, 0.06) * 0.7, haze(hb, 0.55, 0.1));
		},
	},
	// Mountains and a wooded shore standing over still water. The water
	// holds their reflection, broken by lines of ripple, and reeds stand at
	// the near bank.
	lake: {
		layers: [
			{ tone: 0.42, haze: 0.18, h: lakeFar, shade(u, hb, t, s, info) { return alpine(0.42, u, hb, info, 0.76); } },
			{ tone: 0.6, haze: 0.05, h: lakeNear },
			{
				tone: 0.5,
				flat: true,
				h() { return SHORE; },
				shade(u, hb, t, s, info) {
					const k = (SHORE - hb) / SHORE;
					// The far bank is seen along the water, so its reflection is stretched.
					const up = SHORE + (SHORE - hb) * 1.25;
					const um = u + 0.012 * Math.sin(hb * 90 + t * 0.7) * (0.3 + k);
					const tone = up < lakeNear(um) ? 0.55 : up < lakeFar(um) ? 0.3 : 0.04 + lakeSky(um, up, t, s);
					// Ripple lines lift the reflection off the water where they pass.
					const ripple = Math.sin(hb * (80 + 60 * (1 - k)) + 5 * fbm(u * 2.2 - t * 0.03, hb * 12, 2));
					if (ripple > 0.9 - 0.25 * k) return tone * 0.2 + 0.03;
					return tone * (0.86 - 0.3 * k) + 0.14 * k * fbm(u * 5 + t * 0.05, hb * 60, 2);
				},
			},
			{
				tone: 0.92,
				h(u, t) {
					const bank = 0.09 * smooth(0.95, 0.1, u) + 0.03 * smooth(2.0, 2.9, u);
					const i = Math.floor(u / 0.016);
					const reed = bank > 0.012 && hash(i, 31) > 0.45 ? (0.04 + 0.09 * hash(i, 32)) * (0.85 + 0.15 * Math.sin(t * 0.8 + i)) : 0;
					return bank > 0.004 ? bank + reed : -1;
				},
			},
		],
		sky(u, hb, t, s, g) {
			const disk = lakeSky(u, hb, t, s);
			if (s.dark) return Math.max(disk, stars(hb, t, g, 0.55));
			return Math.max(disk, haze(hb, SHORE, 0.07), clouds(u, hb, t, 0.7));
		},
	},

	// A ringed planet, tilted, with two moons. The ring passes in front of
	// the planet below its middle and behind it above.
	ringed: {
		skyInk: 1,
		layers: [],
		sky(u, hb, t, s, g) {
			const cx = s.aspect * 0.58, cy = 0.44, r = 0.25;
			const dx = u - cx, dy = hb - cy;
			const p = turn(dx, dy, 0.3);
			const q = Math.hypot(p.x / 0.64, p.y / 0.15);
			const ring = q > 0.54 && q < 1 && !(q > 0.775 && q < 0.82) ? 0.4 + 0.3 * Math.sin(q * 44) + 0.2 * smooth(0.82, 1, q) : 0;
			const b = ball(dx, dy, r, -0.58, 0.46, 0.67);
			if (b >= 0 && !(ring && p.y < 0)) {
				// Bands of cloud along the planet's turning.
				const band = 0.84 + 0.16 * Math.sin((p.y / r) * 8 + 1.4 * fbm(p.x * 5 + t * 0.02, p.y * 12, 2));
				return lit(b * band, s);
			}
			// The planet's shadow lies across the far side of the ring.
			if (ring) return ring * (p.y > 0 && p.x > 0.05 && p.x < 0.36 && Math.abs(p.y - p.x * 0.2) < 0.2 ? 0.3 : 1);
			const a = 1 + t * 0.03;
			const m1 = ball(u - (cx + 0.86 * Math.cos(a)), hb - (cy + 0.12 + 0.2 * Math.sin(a)), 0.034, -0.58, 0.46, 0.67);
			if (m1 >= 0) return lit(m1, s);
			const m2 = ball(u - s.aspect * 0.16, hb - 0.66, 0.06, -0.58, 0.46, 0.67);
			if (m2 >= 0) return lit(m2 * (0.8 + 0.3 * fbm(u * 30, hb * 30, 2)), s);
			return starfield(hb, t, g, s);
		},
	},
	// A sun with six planets going round it, each on its own drawn orbit
	// and each lit on the side that faces the sun.
	system: {
		skyInk: 1,
		layers: [],
		sky(u, hb, t, s, g) {
			const cx = s.aspect * 0.5, cy = 0.42;
			const dx = u - cx, dy = hb - cy;
			let tone = sun(u, hb, cx, cy, 0.06);
			if (Math.hypot(dx, dy) < 0.06) return s.dark ? 1 : 0.9;
			for (let i = 0; i < ORBITS.length; i++) {
				const o = ORBITS[i], rx = o[0], ry = o[0] * 0.3;
				const a = o[3] + t * o[1] * 0.05;
				const px = cx + rx * Math.cos(a), py = cy + ry * Math.sin(a);
				// The light comes from the sun, so the far planets show a full face and the near ones a thin edge.
				const away = Math.hypot(cx - px, (cy - py) / 0.3) || 1;
				const b = ball(u - px, hb - py, o[2], ((cx - px) / away) * 0.8, 0.25, 0.55 + 0.3 * Math.sin(a));
				if (b >= 0) return lit(b, s);
				if (o[4]) {
					const k = turn(u - px, hb - py, 0.35);
					const qq = Math.hypot(k.x / (o[2] * 1.9), k.y / (o[2] * 0.45));
					if (qq > 0.68 && qq < 1) return 0.6;
				}
				const q = Math.hypot(dx / rx, dy / ry);
				const gx = dx / (rx * rx * q), gy = dy / (ry * ry * q);
				const dist = Math.abs(q - 1) / Math.hypot(gx, gy);
				tone = Math.max(tone, 0.2 * smooth(0.012, 0.003, dist));
			}
			return Math.max(tone, starfield(hb, t, g, s) * 0.8);
		},
	},
	// A rocket crossing above the edge of a banded planet, with its flame behind it.
	spaceship: {
		skyInk: 1,
		layers: [],
		sky(u, hb, t, s, g) {
			const cx = s.aspect * 0.26, cy = -1.02, r = 1.34;
			const dx = u - cx, dy = hb - cy;
			const b = ball(dx, dy, r, 0.5, 0.58, 0.64);
			if (b >= 0) {
				const p = turn(dx, dy, -0.25);
				const band = 0.8 + 0.2 * Math.sin(p.y * 26 + 2 * fbm(p.x * 2.5 + t * 0.01, p.y * 9, 2));
				return lit(b * band, s);
			}
			// Air along the planet's edge.
			const air = 0.3 * Math.exp(-(Math.hypot(dx, dy) - r) / 0.035);
			const moonlet = ball(u - s.aspect * 0.86, hb - 0.74, 0.05, 0.5, 0.58, 0.64);
			if (moonlet >= 0) return lit(moonlet, s);
			return Math.max(air, starfield(hb, t, g, s));
		},
		front(u, hb, t, s) {
			const p = turn(u - (s.aspect * 0.62 + 0.06 * Math.sin(t * 0.07)), hb - (0.58 + 0.012 * Math.sin(t * 0.5)), 0.4);
			const x = p.x / 1.6, y = p.y / 1.6, ay = Math.abs(y);
			if (x > 0.2 || x < -0.48 || ay > 0.1) return -1;
			const R = x > 0.09 ? 0.04 * (1 - Math.pow((x - 0.09) / 0.11, 1.7)) : x >= -0.13 ? 0.04 : -1;
			if (R > 0 && ay < R) {
				if (Math.hypot(x - 0.04, y) < 0.016) return s.dark ? 0.12 : 0.98;
				if (x > -0.045 && x < -0.025) return solid(s);
				return lit(0.5 + 0.5 * (y / R), s);
			}
			// Two swept fins and the nozzle between them.
			if (x >= -0.16 && x <= -0.05 && ay < 0.04 + 0.06 * ((-0.05 - x) / 0.11)) return solid(s);
			if (x >= -0.155 && x < -0.13 && ay < 0.028) return solid(s);
			if (x < -0.155) {
				const k = (-0.155 - x) / 0.3;
				if (k < 1 && ay < 0.03 * (1 - k) * (0.75 + 0.25 * Math.sin(x * 70 + t * 9))) return 0.12 + 0.85 * (1 - k) * (0.55 + 0.45 * Math.sin(x * 48 + t * 11));
			}
			return -1;
		},
	},
	// One tree on a rise in a meadow, its crown lit from the side the sun
	// is on, with its shadow on the grass and far hills behind.
	tree: {
		layers: [
			{ tone: 0.36, haze: 0.05, h(u) { return 0.36 + 0.07 * Math.sin(u * 1.9 + 0.6) + 0.05 * fbm(u * 2.2 + 4, 2, 3); } },
			{
				tone: 0.72,
				h(u, t) { return treeGround(u); },
				shade(u, hb, t, s, info) {
					const cx = info.aspect * 0.42;
					// The tree's shadow, on the side away from the sun.
					const sx = (u - (cx - 0.16)) / 0.36, sy = (hb - (treeGround(cx) - 0.035)) / 0.03;
					if (sx * sx + sy * sy < 1) return s.dark ? 0.16 : 0.96;
					const wave = Math.sin(u * 7 - t * 0.9 + hb * 5);
					const gust = fbm(u * 2.5 - t * 0.12, hb * 2, 3);
					return (0.34 + 0.4 * (0.5 + 0.5 * wave) * (0.5 + gust)) * (0.75 + 0.25 * clamp((info.h - hb) / 0.08)) * (s.dark ? 0.42 : 1);
				},
			},
		],
		front(u, hb, t, s) {
			const cx = s.aspect * 0.42;
			const x = u - cx, y = hb - treeGround(cx);
			if (Math.abs(x) > 0.42 || y < -0.02 || y > 0.72) return -1;
			let best = -1, bx = 0, by = 0, br = 1;
			for (let i = 0; i < CROWN.length; i++) {
				const c = CROWN[i];
				const ddx = x - c[0] - 0.006 * Math.sin(t * 0.6 + i * 1.7), ddy = y - c[1];
				// The edge of each clump is uneven, as leaves are.
				const r = c[2] * (1 + 0.07 * Math.sin(Math.atan2(ddy, ddx) * 7 + i * 2.1));
				const d2 = (ddx * ddx + ddy * ddy) / (r * r);
				if (d2 >= 1) continue;
				const front = Math.sqrt(1 - d2) * r + c[1] * 0.05;
				if (front > best) { best = front; bx = ddx; by = ddy; br = r; }
			}
			if (best >= 0) {
				const b = ball(bx, by, br, 0.56, 0.5, 0.66);
				return lit(clamp(b * (0.82 + 0.4 * (fbm(u * 13, hb * 13, 2) - 0.5))), s) * (s.dark ? 0.85 : 1) + (s.dark ? 0.1 : 0.12);
			}
			// The trunk flares at the root and forks under the crown.
			if (y < 0.32 && Math.abs(x - 0.012 * Math.sin(y * 9)) < 0.02 + 0.035 * Math.exp(-Math.max(y, 0) * 16)) return solid(s);
			if (y > 0.18 && y < 0.36 && (Math.abs(x - (y - 0.18) * 0.75) < 0.012 || Math.abs(x + (y - 0.18) * 0.6) < 0.012)) return solid(s);
			return -1;
		},
		sky(u, hb, t, s, g) {
			if (s.dark) return Math.max(moon(u, hb, s.aspect * 0.78, 0.78, 0.06), stars(hb, t, g, 0.4));
			return Math.max(sun(u, hb, s.aspect * 0.78, 0.62, 0.09), haze(hb, 0.4, 0.07), clouds(u, hb, t, 0.66));
		},
	},
	// A full moon, very large, rising behind two ranks of pines.
	moonrise: {
		skyInk: 1,
		layers: [
			{ tone: 0.5, haze: 0.16, shade(u, hb, t, s) { return s.dark ? 0.2 : 0.5; }, h(u, t) { const x = u + t * 0.003; return 0.16 + 0.07 * fbm(x * 0.9 + 8, 7, 3) + conifers(x, 63, 0.09, 0.08, 0.2, 0.85); } },
			{ tone: 0.94, shade(u, hb, t, s) { return s.dark ? 0.07 : 0.94; }, h(u, t) { const x = u + t * 0.007; return 0.03 + 0.04 * fbm(x * 0.8 + 2, 9, 2) + conifers(x, 64, 0.15, 0.14, 0.34, 0.6); } },
		],
		sky(u, hb, t, s, g) {
			const cx = s.aspect * 0.5, cy = 0.46, r = 0.36;
			const dx = u - cx, dy = hb - cy, d = Math.hypot(dx, dy) / r;
			if (d < 1) {
				// Seas, a few craters with bright rims, and a face that darkens toward its edge.
				const sea = smooth(0.46, 0.62, fbm(dx * 3.2 + 5, dy * 3.2 + 2, 3));
				let pit = 0;
				for (let i = 0; i < CRATERS.length; i++) {
					const c = CRATERS[i], k = Math.hypot(dx - c[0] * r, dy - c[1] * r) / (c[2] * r);
					if (k < 1) pit = 1;
				}
				const face = 0.62 + 0.38 * Math.sqrt(1 - d * d);
				if (s.dark) return clamp(face * (1 - 0.5 * sea) * (pit ? 0.62 : 1));
				return d > 0.95 ? 0.55 : 0.08 + 0.34 * sea + (pit ? 0.26 : 0);
			}
			const glow = (s.dark ? 0.3 : 0.12) * Math.exp(-((d - 1) * r) / 0.09);
			return Math.max(glow, s.dark ? stars(hb, t, g, 0.3) : clouds(u, hb, t, 0.7));
		},
	},
};

/** Orbits of the planetary system: half-width, speed, the planet's size, where it starts, and whether it has a ring. */
const ORBITS: readonly (readonly number[])[] = [[0.2, 0.9, 0.02, 0.9], [0.34, 0.6, 0.028, 2.4], [0.54, 0.42, 0.034, 4.1], [0.8, 0.28, 0.06, 5.6, 1], [1.08, 0.2, 0.046, 3.3], [1.4, 0.14, 0.034, 1.2]];
/** The clumps of the tree's crown: across, up, size. */
const CROWN = [[0, 0.42, 0.2], [-0.17, 0.36, 0.14], [0.18, 0.37, 0.15], [-0.07, 0.54, 0.13], [0.1, 0.53, 0.125], [-0.27, 0.3, 0.09], [0.28, 0.31, 0.09]];
/** Craters on the moon, in shares of its radius. */
const CRATERS = [[-0.35, 0.3, 0.13], [0.3, -0.25, 0.1], [0.1, 0.5, 0.08], [-0.15, -0.45, 0.16], [0.52, 0.2, 0.07]];
function treeGround(u: number): number { return 0.15 + 0.03 * Math.sin(u * 1.3 + 1) + 0.02 * fbm(u * 2, 3, 2); }
function meadow(u: number): number { return 0.34 + 0.06 * Math.sin(u * 3.1 + 2.2) + 0.04 * fbm(u * 4, 3, 3); }
function lakeSky(u: number, hb: number, t: number, s: SceneContext): number {
	return s.dark ? moon(u, hb, s.aspect * 0.3, 0.88, 0.055) : sun(u, hb, s.aspect * 0.3, 0.88, 0.06);
}
function duneLine(tone: number, base: number, lo: number, hi: number, freq: number, phase: number, speed: number, seed: number): DotLayer {
	const height = (u: number) => lo + hi * fbm(u * freq, seed, 2);
	return {
		tone: tone,
		haze: 0.08,
		h(u, t) { return base + height(u) * crest(fract(u * freq + phase + t * speed)); },
		shade(u, hb, t, s, info) {
			const depth = info.h - hb;
			const lee = info.slope < 0;
			// A bright line just under the crest on the windward side, and the deepest shadow just past it.
			if (depth < 0.02) return tone * (lee ? 1.25 : 0.2);
			const ripple = 0.84 + 0.16 * Math.sin(depth * 100 + u * 30 + 4 * fbm(u * 3, seed, 2));
			const deep = smooth(0.02, 0.11, depth);
			return tone * (lee ? 1.18 - 0.5 * deep : 0.38 + 0.3 * deep) * ripple;
		},
	};
}
/** A row of towers. Some step back toward the top and some carry a mast. */
function tower(u: number, w: number, shift: number, seed: number, base: number, rise: number, tall: number, extra: number): number {
	const x = u / w + shift;
	const i = Math.floor(x), f = x - i;
	let h = base + rise * Math.pow(hash(i, seed), 1.7) + (hash(i, seed + 1) > tall ? extra : 0);
	const kind = hash(i, seed + 2);
	// A narrow gap between neighbors, a crown set back from the walls, and a mast one dot wide.
	if (f < 0.07) return Math.min(h, base + 0.02);
	if (kind > 0.5 && Math.abs(f - 0.53) < 0.3) h += 0.04;
	if (kind > 0.72 && Math.abs(f - 0.53) < 0.16) h += 0.035;
	if (kind > 0.8 && Math.abs(f - 0.53) < 0.008 / w) h += 0.09;
	if (kind < 0.14 && f > 0.6 && f < 0.85) h += 0.03;
	return h;
}

/** The tone of a layer at a point: its own shade, or rock. */
export function layerTone(layer: DotLayer, u: number, hb: number, t: number, s: SceneContext, info: DotInfo): number {
	return layer.shade ? layer.shade(u, hb, t, s, info) : ground(layer.tone, u, hb, info);
}
