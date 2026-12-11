/**
 * The scenes the ASCII style draws (lib/backgrounds/ascii.ts), and the
 * noise the drawn styles share. A scene is a landscape that stands along
 * the bottom of the window: layers from far to near, each a skyline
 * `h(u, t)`, and a sky above them. Dots draws its own scenes
 * (lib/backgrounds/dotScenes.ts).
 *
 * Everything is a function of the place and the time alone, so a frame
 * needs nothing from the one before (agents/build/backgrounds.md,
 * "Renderers"). Lengths are in units of the strip's height: `u` runs
 * across from 0 to the strip's aspect, and `hb` is the height above the
 * bottom edge, 0 to 1.
 */

export type SceneId = 'mountains' | 'sea' | 'fields' | 'dunes' | 'city';

/** What a scene puts at a point: how dark, from 0 to 1, and for ASCII the character if the scene names one. */
export interface Shade {
	tone: number;
	ch?: string;
}

/** What a shader knows about its point: the skyline above it, the skyline's slope there, and its cell in the renderer's grid. */
export interface PointInfo {
	h: number;
	slope: number;
	c: number;
	r: number;
}

export interface SceneContext {
	dark: boolean;
	/** The strip's width over its height. */
	aspect: number;
}

export interface Layer {
	/** How dark the layer is at its darkest; far layers are fainter. */
	tone: number;
	/** A level surface, such as water: it has no skyline to outline. */
	flat?: boolean;
	/** Square shoulders, such as buildings. */
	boxy?: boolean;
	snow?: boolean;
	dune?: boolean;
	h(u: number, t: number): number;
	shade?(u: number, hb: number, t: number, s: SceneContext, info: PointInfo): Shade;
}

export interface Scene {
	/** Far to near. */
	layers: Layer[];
	sky(u: number, hb: number, t: number, s: SceneContext): Shade | null;
}

export const clamp = (x: number, a = 0, b = 1) => (x < a ? a : x > b ? b : x);
export const smooth = (a: number, b: number, x: number) => {
	x = clamp((x - a) / (b - a));
	return x * x * (3 - 2 * x);
};
export const fract = (x: number) => x - Math.floor(x);

/** A stable number in [0, 1) for a pair of integers. */
export function hash(x: number, y: number): number {
	let h = (Math.imul(x | 0, 374761393) + Math.imul(y | 0, 668265263)) | 0;
	h = Math.imul(h ^ (h >>> 13), 1274126177);
	return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

export function noise(x: number, y: number): number {
	const xi = Math.floor(x);
	const yi = Math.floor(y);
	const xf = x - xi;
	const yf = y - yi;
	const u = xf * xf * (3 - 2 * xf);
	const v = yf * yf * (3 - 2 * yf);
	const a = hash(xi, yi);
	const b = hash(xi + 1, yi);
	const c = hash(xi, yi + 1);
	const d = hash(xi + 1, yi + 1);
	return a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v;
}

export function fbm(x: number, y: number, octaves = 4): number {
	let sum = 0;
	let amp = 0.5;
	let f = 1;
	for (let i = 0; i < octaves; i++) {
		sum += amp * noise(x * f, y * f);
		f *= 2.03;
		amp *= 0.5;
	}
	return sum / (1 - Math.pow(0.5, octaves));
}

/** A range of peaks: each stretch `w` wide holds one peak with its own height and spread. */
function range(u: number, seed: number, w: number, lo: number, hi: number): number {
	const i = Math.floor(u / w);
	let h = 0;
	for (let j = i - 2; j <= i + 2; j++) {
		const c = (j + 0.5 + 0.5 * (hash(j, seed) - 0.5)) * w;
		const peak = lo + (hi - lo) * Math.pow(hash(j, seed + 1), 1.4);
		const half = w * (0.55 + 0.5 * hash(j, seed + 2));
		const k = 1 - Math.abs(u - c) / half;
		if (k > 0) h = Math.max(h, peak * Math.pow(k, 1.15));
	}
	return h + 0.025 * (fbm(u * 14, seed, 3) - 0.5);
}

/** A dune's profile across one wavelength: a long rise to the crest, then a short fall. */
export const crest = (s: number) => (s < 0.7 ? Math.pow(Math.sin(((s / 0.7) * Math.PI) / 2), 1.3) : Math.cos((((s - 0.7) / 0.3) * Math.PI) / 2));

/** A sun or a moon: 1 inside the disk, 2 on its rim, 0 outside. */
function disk(u: number, hb: number, cu: number, ch: number, r: number, edge: number): 0 | 1 | 2 {
	const d = Math.hypot(u - cu, hb - ch);
	if (d > r + edge) return 0;
	return Math.abs(d - r) < edge ? 2 : 1;
}

const DISK: Record<1 | 2, Shade> = { 1: { tone: 0.2, ch: ':' }, 2: { tone: 0.55, ch: 'o' } };

/** Stars in the upper sky, in Dark only. Each one's brightness wavers slowly. */
function stars(u: number, hb: number, t: number, s: SceneContext): Shade | null {
	if (!s.dark || hb < 0.45) return null;
	const k = hash(Math.floor(u * 90), Math.floor(hb * 60));
	if (k < 0.982) return null;
	const waver = 0.6 + 0.4 * Math.sin(t * 0.8 + k * 400);
	return { tone: (0.25 + 0.3 * hash(Math.floor(u * 90) + 7, 3)) * waver, ch: k > 0.996 ? '+' : '.' };
}

/** Thin cloud drifting above `low`. */
function clouds(u: number, hb: number, t: number, low: number): Shade | null {
	if (hb < low) return null;
	const k = smooth(0.6, 0.72, fbm(u * 1.4 - t * 0.006, hb * 5.5, 4)) * smooth(low, low + 0.12, hb);
	if (k <= 0.05) return null;
	return { tone: 0.08 + 0.12 * k, ch: k > 0.6 ? ':' : '.' };
}

const HORIZON = 0.42;
/** Where the sea's sun stands, as a share of the strip's width. */
const SEA_SUN = 0.7;

/** The far hills of Fields, without the trees that stand on them. */
const meadow = (u: number) => 0.34 + 0.06 * Math.sin(u * 3.1 + 2.2) + 0.04 * fbm(u * 4, 3, 3);

export const SCENES: Record<SceneId, Scene> = {
	// Two ranges drifting past a low foreground, with snow on the far peaks.
	mountains: {
		layers: [
			{ tone: 0.2, snow: true, h: (u, t) => 0.4 + range(u + t * 0.002, 11, 0.27, 0.16, 0.5) },
			{ tone: 0.48, h: (u, t) => 0.24 + range(u + 0.9 + t * 0.005, 31, 0.21, 0.05, 0.3) },
			{ tone: 0.85, h: (u, t) => 0.06 + 0.26 * smooth(0.25, 0.75, fbm(u * 1.8 + 21 + t * 0.011, 4.1, 4)) },
		],
		sky(u, hb, t, s) {
			if (!s.dark) return clouds(u, hb, t, 0.66);
			const moon = disk(u, hb, s.aspect * 0.78, 0.82, 0.07, 0.012);
			return moon ? DISK[moon] : stars(u, hb, t, s);
		},
	},
	// Open water under a low sun, with a headland at one side. The waves
	// run faster and wider toward the bottom edge, and the sun's light
	// lies in a column on the water.
	sea: {
		layers: [
			{
				tone: 0.38,
				// Hills that fall away to the water, so the coast has slopes to outline.
				h(u) {
					const k = clamp(1 - u / 1.6);
					return k > 0 ? HORIZON + k * range(u, 51, 0.24, 0.08, 0.32) : -1;
				},
			},
			{
				tone: 0.6,
				flat: true,
				h: () => HORIZON,
				shade(u, hb, t, s) {
					const k = (HORIZON - hb) / HORIZON;
					const row = Math.round(hb * 220);
					const phase = u * (12 + 48 * (1 - k)) + 2 * Math.sin(u * 2 + t * 0.12) - t * (0.35 + 0.9 * k) + hash(row, 2) * 6.28;
					const v = Math.pow(0.5 + 0.5 * Math.sin(phase), 3);
					const tone = (0.14 + 0.5 * k) * (0.25 + 0.75 * v);
					const inLight = Math.abs(u - s.aspect * SEA_SUN) < 0.018 + 0.1 * k * (0.6 + 0.4 * hash(row, 4));
					if (inLight && hash(Math.round(u * 90), row + Math.floor(t * 1.5)) > 0.4) return { tone: 0.8, ch: '=' };
					return { tone, ch: tone < 0.08 ? ' ' : tone < 0.16 ? '.' : v > 0.55 ? '~' : '-' };
				},
			},
		],
		sky(u, hb, t, s) {
			const sun = hb > HORIZON ? disk(u, hb, s.aspect * SEA_SUN, 0.5, 0.15, 0.014) : 0;
			if (sun) return DISK[sun];
			return s.dark ? stars(u, hb, t, s) : clouds(u, hb, t, 0.66);
		},
	},
	// Rolling country: far hills, a meadow with trees and crop rows, and
	// grass at the front that leans as the wind crosses it.
	fields: {
		layers: [
			{ tone: 0.2, h: (u) => 0.54 + 0.07 * Math.sin(u * 2.3 + 1) + 0.06 * fbm(u * 3 + 5, 1, 3) },
			{
				tone: 0.55,
				h(u) {
					const ground = meadow(u);
					const w = 0.075;
					const i = Math.floor(u / w);
					if (hash(i, 5) < 0.55) return ground;
					const dx = (u - (i + 0.3 + 0.4 * hash(i, 6)) * w) / 0.024;
					return Math.abs(dx) < 1 ? ground + 0.06 * (0.8 + 0.4 * hash(i, 7)) * Math.sqrt(1 - dx * dx) : ground;
				},
				shade(u, hb, _t, _s, info) {
					if (hb > meadow(u)) return { tone: 0.78 + 0.1 * fbm(u * 30, hb * 30, 2) };
					const row = 0.5 + 0.5 * Math.sin((info.h - hb) * 150);
					return { tone: 0.38 + 0.22 * row, ch: row > 0.5 ? ':' : '.' };
				},
			},
			{
				tone: 0.82,
				h: (u) => 0.13 + 0.05 * Math.sin(u * 2.2 + 0.4) + 0.02 * fbm(u * 6, 2, 3),
				shade(u, hb, t) {
					const wave = Math.sin(u * 7 - t * 0.9 + hb * 5);
					const lean = wave + 0.8 * (fbm(u * 2.5 - t * 0.12, hb * 2, 3) - 0.5);
					const upright = hash(Math.round(u * 300), Math.round(hb * 300)) > 0.4 ? '|' : "'";
					return { tone: 0.5 + 0.38 * (0.5 + 0.5 * wave), ch: lean > 0.45 ? '/' : lean < -0.45 ? '\\' : upright };
				},
			},
		],
		sky: (u, hb, t, s) => (s.dark ? stars(u, hb, t, s) : clouds(u, hb, t, 0.64)),
	},
	// Three lines of dunes creeping downwind, lit on the windward side
	// and dark in the lee.
	dunes: {
		layers: [
			{ tone: 0.16, dune: true, h: (u, t) => 0.5 + (0.08 + 0.12 * fbm(u * 0.7, 1, 2)) * crest(fract(u * 0.7 + 0.2 + t * 0.0015)) },
			{ tone: 0.42, dune: true, h: (u, t) => 0.3 + (0.1 + 0.14 * fbm(u * 0.9, 4, 2)) * crest(fract(u * 1.05 + 0.62 + t * 0.003)) },
			{ tone: 0.85, dune: true, h: (u, t) => 0.06 + (0.12 + 0.16 * fbm(u * 0.8, 7, 2)) * crest(fract(u * 0.75 + 0.08 + t * 0.006)) },
		],
		sky(u, hb, t, s) {
			const sun = disk(u, hb, s.aspect * 0.72, 0.8, 0.085, 0.012);
			if (sun) return DISK[sun];
			return s.dark ? stars(u, hb, t, s) : null;
		},
	},
	// A skyline in two rows. Windows in the near row light and go dark a
	// few at a time, more of them lit in Dark.
	city: {
		layers: [
			{
				tone: 0.3,
				boxy: true,
				h(u) {
					const i = Math.floor(u / 0.045);
					return 0.3 + 0.3 * Math.pow(hash(i, 1), 2) + (hash(i, 2) > 0.93 ? 0.22 : 0);
				},
			},
			{
				tone: 0.78,
				boxy: true,
				h(u) {
					const i = Math.floor(u / 0.07 + 0.37);
					return 0.1 + 0.36 * Math.pow(hash(i, 3), 1.6) + (hash(i, 9) > 0.9 ? 0.16 : 0);
				},
				shade(_u, hb, t, s, info) {
					const pane = info.c % 2 === 1 && info.r % 2 === 0 && info.h - hb > 0.04;
					if (!pane) return { tone: 0.2, ch: ' ' };
					const turn = Math.floor(t / 11 + hash(info.c, info.r) * 9);
					const lit = hash(info.c * 7 + turn, info.r) > (s.dark ? 0.55 : 0.72);
					return lit ? { tone: 0.9, ch: '#' } : { tone: 0.32, ch: '.' };
				},
			},
		],
		sky(u, hb, t, s) {
			if (!s.dark) return clouds(u, hb, t, 0.72);
			const moon = disk(u, hb, s.aspect * 0.2, 0.84, 0.055, 0.012);
			return moon ? DISK[moon] : stars(u, hb, t, s);
		},
	},
};

/** The shade inside a layer that names none: rock or sand, lit from one side and darker away from its skyline. */
export function groundShade(layer: Layer, u: number, hb: number, info: PointInfo): Shade {
	const depth = info.h - hb;
	if (layer.snow && info.h > 0.78 && depth < 0.045 + 0.05 * fbm(u * 9, hb * 9, 2)) return { tone: 0.12, ch: '.' };
	const grain = fbm(u * 7, hb * 7, 3);
	const lit = layer.dune ? (info.slope > 0 ? 0.45 : 1.2) : 1 + 0.22 * clamp(-info.slope, -1, 1);
	let tone = layer.tone * (0.82 + 0.36 * (grain - 0.5)) * lit * (0.8 + 0.2 * clamp(depth / 0.12));
	if (layer.dune) tone *= 0.82 + 0.18 * Math.sin(u * 95 - hb * 45);
	return { tone };
}

/** Every layer's skyline and its slope at each of `us`, sampled once for a frame. */
export function skylines(scene: Scene, us: number[], t: number): { H: number[]; S: number[] }[] {
	const du = us.length > 1 ? us[1] - us[0] : 1;
	return scene.layers.map((layer) => {
		const H = us.map((u) => layer.h(u, t));
		const S = H.map((_, i) => (H[Math.min(H.length - 1, i + 1)] - H[Math.max(0, i - 1)]) / (2 * du));
		return { H, S };
	});
}

/** The moment a still frame shows, for a thumbnail and under Reduce motion. */
export const SCENE_STILL_AT = 20;
