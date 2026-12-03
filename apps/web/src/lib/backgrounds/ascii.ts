/**
 * Drawing the ASCII style: a scene from lib/backgrounds/scenes.ts drawn as
 * characters in a monospace grid, one frame at a moment, so the moving
 * background (components/backgrounds/AsciiField.svelte) and the pickers'
 * thumbnails draw the same thing. Pure: the caller owns the canvas, the
 * clock and the color.
 *
 * A scene is drawn the way a landscape is typed by hand. Each layer's
 * skyline is an outline of `/`, `\`, `_` and `^`, and the ground under it
 * stays mostly open, with a light stipple that is thicker on the side
 * facing away from the light and on nearer layers. Far layers are fainter
 * than near ones.
 */
import type { AsciiParams } from './resolve';
import { SCENES, SCENE_STILL_AT, clamp, groundShade, hash, skylines, type Shade } from './scenes';

/** A cell is this many times taller than the font size. */
const LINE = 1.2;
/** How many strengths of ink a frame is drawn in: one pass of text per strength. */
const LEVELS = 4;
/** The strongest a mark gets, as a multiple of the opacity asked for. */
const PEAK = 1.2;
/** A skyline counts as covering a cell once it stands this far into it, as a share of the cell. */
const COVER = 0.25;
/** A skyline steeper than this many cells a column is drawn as a slope. */
const STEEP = 0.2;

/**
 * Draw one frame into a `width` × `height` area (CSS pixels; the caller has
 * scaled the context for the device). `t` is in seconds, `ink` a CSS color,
 * and `opacity` how strong the characters are.
 */
export function drawAscii(
	ctx: CanvasRenderingContext2D,
	width: number,
	height: number,
	p: AsciiParams,
	t: number,
	ink: string,
	opacity: number,
	dark: boolean,
): void {
	const scene = SCENES[p.scene];
	ctx.clearRect(0, 0, width, height);
	ctx.font = `${p.cell}px ui-monospace, "SF Mono", SFMono-Regular, Menlo, monospace`;
	ctx.textBaseline = 'top';
	const cw = ctx.measureText('M').width;
	const ch = p.cell * LINE;
	const cols = Math.max(4, Math.floor(width / cw));
	const rows = Math.max(2, Math.floor(height / ch));
	const dh = ch / height;
	const du = cw / height;
	const time = t * p.speed;
	const s = { dark, aspect: width / height };
	const us = Array.from({ length: cols }, (_, c) => (c + 0.5) * du);
	const lines = skylines(scene, us, time);
	// One grid of characters per strength, so a frame is a few passes of
	// whole rows and not a call per character.
	const grids = Array.from({ length: LEVELS }, () => Array.from({ length: rows }, () => new Array<string>(cols).fill(' ')));
	const used = Array.from({ length: LEVELS }, () => new Array<boolean>(rows).fill(false));
	const put = (r: number, c: number, mark: string, strength: number) => {
		const level = Math.min(LEVELS - 1, Math.floor((clamp(strength, 0, PEAK) / PEAK) * LEVELS));
		grids[level][r][c] = mark;
		used[level][r] = true;
	};

	for (let r = 0; r < rows; r++) {
		const hb = (rows - 1 - r) * dh;
		for (let c = 0; c < cols; c++) {
			const u = us[c];
			let found = false;
			for (let k = scene.layers.length - 1; k >= 0 && !found; k--) {
				const layer = scene.layers[k];
				const H = lines[k].H;
				const top = H[c];
				if (top <= hb + COVER * dh) continue;
				found = true;
				const far = 0.38 + 0.62 * layer.tone;
				const open = (i: number) => i >= 0 && i < cols && H[i] <= hb + COVER * dh;
				if (!layer.flat && top < hb + (1 + COVER) * dh) {
					// The cell the skyline passes through.
					const slope = (lines[k].S[c] * du) / dh;
					const peak = top > (H[c - 1] ?? 0) + 0.2 * dh && top > (H[c + 1] ?? 0) + 0.2 * dh;
					put(r, c, layer.boxy ? '_' : peak ? '^' : slope > STEEP ? '/' : slope < -STEEP ? '\\' : '_', far * PEAK);
				} else if (!layer.flat && (open(c - 1) || open(c + 1))) {
					// A cell on the layer's side, under a steep skyline.
					put(r, c, layer.boxy ? '|' : open(c - 1) ? '/' : '\\', far * PEAK);
				} else {
					const info = { h: top, slope: lines[k].S[c], c, r: rows - 1 - r };
					let shade: Shade;
					if (layer.shade) shade = layer.shade(u, hb, time, s, info);
					else {
						shade = groundShade(layer, u, hb, info);
						if (shade.ch === undefined) {
							// Open ground: a stipple, thicker on nearer layers and on the side away from the light.
							let chance = (layer.tone - 0.42) * 0.55 * (0.6 + 0.8 * shade.tone);
							if (!layer.dune && info.slope < -0.25) chance += 0.22;
							if (layer.dune && info.slope <= 0) chance += 0.18;
							if (chance <= 0 || hash(c * 3 + 1, r * 5 + 2) > chance) continue;
							shade = { tone: shade.tone, ch: shade.tone > 0.75 ? ':' : '.' };
						}
					}
					if (shade.ch && shade.ch !== ' ') put(r, c, shade.ch, far * (0.5 + 0.6 * clamp(shade.tone)));
				}
			}
			if (found) continue;
			const sky = scene.sky(u, hb + dh / 2, time, s);
			if (sky?.ch && sky.ch !== ' ') put(r, c, sky.ch, 0.56 * (0.5 + 0.6 * clamp(sky.tone)));
		}
	}

	ctx.fillStyle = ink;
	const ox = (width - cols * cw) / 2;
	const oy = height - rows * ch;
	for (let level = 0; level < LEVELS; level++) {
		ctx.globalAlpha = Math.min(1, (opacity * PEAK * (level + 0.6)) / LEVELS);
		for (let r = 0; r < rows; r++) if (used[level][r]) ctx.fillText(grids[level][r].join(''), ox, oy + r * ch);
	}
	ctx.globalAlpha = 1;
}

/** How strong the characters are in each appearance. */
export function asciiOpacity(dark: boolean): number {
	return dark ? 0.85 : 0.78;
}

/** The moment a still frame shows. */
export const ASCII_STILL_AT = SCENE_STILL_AT;

const previews = new Map<string, string>();

/**
 * A still of an ASCII picture as a `data:` URL, for a picker card: drawn on
 * the desk color, in the current theme. Cached per picture and theme.
 */
export function asciiPreview(id: string, p: AsciiParams, dark: boolean, width = 320, height = 160): string {
	const key = `${id}:${dark ? 'dark' : 'light'}`;
	const cached = previews.get(key);
	if (cached) return cached;
	if (typeof document === 'undefined') return '';
	const canvas = document.createElement('canvas');
	canvas.width = width;
	canvas.height = height;
	const ctx = canvas.getContext('2d');
	if (!ctx) return '';
	const styles = getComputedStyle(document.documentElement);
	const desk = styles.getPropertyValue('--desk').trim() || (dark ? '#141416' : '#f4f4f4');
	const ink = styles.getPropertyValue('--color-foreground').trim() || (dark ? '#ededef' : '#1a2030');
	// A card is small, so its characters are smaller and stronger than the field's to read at all.
	drawAscii(ctx, width, height, { ...p, cell: 7 }, ASCII_STILL_AT / p.speed, ink, 1, dark);
	ctx.globalCompositeOperation = 'destination-over';
	ctx.fillStyle = desk;
	ctx.fillRect(0, 0, width, height);
	const url = canvas.toDataURL('image/png');
	previews.set(key, url);
	return url;
}
