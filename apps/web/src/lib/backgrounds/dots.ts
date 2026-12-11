/**
 * Drawing the dots style: a scene from lib/backgrounds/dotScenes.ts as
 * halftone, one frame at a moment, so the moving background
 * (components/backgrounds/DotsField.svelte) and the pickers' thumbnails
 * draw the same thing. Pure: the caller owns the canvas, the clock and the
 * color.
 *
 * Dots sit on a staggered grid and never move. A dot's size is how dark
 * the scene is at its place, so the picture is carried by size alone, and
 * what moves is the scene under the grid. Far layers are drawn fainter
 * than near ones.
 */
import type { DotsParams } from './resolve';
import { DOT_SCENES, layerTone, type DotScene } from './dotScenes';
import { SCENE_STILL_AT, clamp, smooth } from './scenes';
import { stillColors } from './tokens';

/** Rows are this share of the gap apart, which packs the dots as a honeycomb. */
const ROW = 0.866;
/** A dot smaller than this, in CSS pixels, is left out. */
const SMALLEST = 0.35;

/**
 * Draw one frame into a `width` × `height` area (CSS pixels; the caller has
 * scaled the context for the device). `t` is in seconds, `ink` a CSS color,
 * and `opacity` the darkest a dot gets.
 */
export function drawDots(
	ctx: CanvasRenderingContext2D,
	width: number,
	height: number,
	p: DotsParams,
	t: number,
	ink: string,
	opacity: number,
	dark: boolean,
): void {
	const scene = DOT_SCENES[p.scene];
	ctx.clearRect(0, 0, width, height);
	const rowHeight = p.gap * ROW;
	const rows = Math.ceil(height / rowHeight) + 1;
	// Columns at half the gap, so odd rows can sit between even ones.
	const half = p.gap / 2;
	const count = Math.ceil(width / half) + 3;
	const time = t * p.speed;
	const s = { dark, aspect: width / height };
	const us = Array.from({ length: count }, (_, i) => (i * half - p.gap) / height);
	const lines = skylines(scene, us, time);
	const n = scene.layers.length;
	const paths = scene.layers.map(() => new Path2D());
	const skyPath = new Path2D();
	const frontPath = new Path2D();
	const largest = p.gap * 0.5;
	// A row's height as a share of the strip's.
	const cell = rowHeight / height;

	for (let r = 0; r < rows; r++) {
		const y = height - r * rowHeight - rowHeight * 0.3;
		const hb = (height - y) / height;
		for (let i = r % 2; i < count; i += 2) {
			const u = us[i];
			const x = i * half - p.gap;
			const g = { c: i >> 1, r };
			let tone = 0;
			let path = skyPath;
			let found = false;
			const figure = scene.front ? scene.front(u, hb, time, s) : -1;
			if (figure >= 0) {
				tone = figure;
				path = frontPath;
				found = true;
			}
			for (let k = n - 1; k >= 0 && !found; k--) {
				const top = lines[k].H[i];
				// How much of the dot's cell the layer covers, so a skyline has no stair steps.
				const cover = (top - hb) / cell + 0.5;
				if (cover <= 0) continue;
				found = true;
				const layer = scene.layers[k];
				tone = layerTone(layer, u, hb, time, s, { h: top, slope: lines[k].S[i], broad: lines[k].B[i], aspect: s.aspect, ...g });
				// Mist lies where a nearer layer rises in front of this one.
				if (layer.haze && k < n - 1) {
					let front = -1;
					for (let m = k + 1; m < n; m++) if (!scene.layers[m].flat || m === k + 1) front = Math.max(front, lines[m].H[i]);
					tone *= 0.38 + 0.62 * smooth(0, layer.haze, hb - front);
				}
				if (cover < 1) tone *= cover;
				path = paths[k];
			}
			if (!found) tone = scene.sky(u, hb, time, s, g);
			const radius = largest * Math.sqrt(clamp(tone));
			if (radius < SMALLEST) continue;
			path.moveTo(x + radius, y);
			path.arc(x, y, radius, 0, 2 * Math.PI);
		}
	}

	ctx.fillStyle = ink;
	ctx.globalAlpha = opacity * (scene.skyInk ?? 0.6);
	ctx.fill(skyPath);
	scene.layers.forEach((layer, k) => {
		ctx.globalAlpha = opacity * (0.45 + 0.55 * layer.tone);
		ctx.fill(paths[k]);
	});
	if (scene.front) {
		ctx.globalAlpha = opacity;
		ctx.fill(frontPath);
	}
	ctx.globalAlpha = 1;
}

/** How far to each side a face's slope is measured, in columns. */
const BROAD = 7;

/** Every layer's skyline at each of `us`, with its slope there (`S`) and over a wider stretch (`B`), sampled once for a frame. */
export function skylines(scene: DotScene, us: number[], t: number): { H: number[]; S: number[]; B: number[] }[] {
	const du = us.length > 1 ? us[1] - us[0] : 1;
	const last = us.length - 1;
	return scene.layers.map((layer) => {
		const H = us.map((u) => layer.h(u, t));
		const S = H.map((_, i) => (H[Math.min(last, i + 1)] - H[Math.max(0, i - 1)]) / (2 * du));
		const B = H.map((_, i) => {
			const a = Math.max(0, i - BROAD);
			const b = Math.min(last, i + BROAD);
			return b > a ? (H[b] - H[a]) / ((b - a) * du) : 0;
		});
		return { H, S, B };
	});
}

/** How dark the darkest dot gets in each appearance. */
export function dotsOpacity(dark: boolean): number {
	return dark ? 0.75 : 0.62;
}

/** The moment a still frame shows. */
export const DOTS_STILL_AT = SCENE_STILL_AT;

const previews = new Map<string, string>();

/**
 * A still of a dots picture as a `data:` URL, for a picker card: drawn on
 * the desk color, in Light or Dark as asked. Cached per picture and theme.
 */
export function dotsPreview(id: string, p: DotsParams, dark: boolean, width = 320, height = 160): string {
	const key = `${id}:${dark ? 'dark' : 'light'}`;
	const cached = previews.get(key);
	if (cached) return cached;
	if (typeof document === 'undefined') return '';
	const canvas = document.createElement('canvas');
	canvas.width = width;
	canvas.height = height;
	const ctx = canvas.getContext('2d');
	if (!ctx) return '';
	const { desk, ink } = stillColors(dark);
	// A card is small, so its grid is finer and darker than the field's to read at all.
	drawDots(ctx, width, height, { ...p, gap: 5 }, DOTS_STILL_AT / p.speed, ink, Math.min(0.95, dotsOpacity(dark) * 1.4), dark);
	ctx.globalCompositeOperation = 'destination-over';
	ctx.fillStyle = desk;
	ctx.fillRect(0, 0, width, height);
	const url = canvas.toDataURL('image/png');
	previews.set(key, url);
	return url;
}
