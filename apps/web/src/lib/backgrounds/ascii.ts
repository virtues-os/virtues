/**
 * Drawing the ASCII style: a scene drawn as characters in a monospace grid,
 * one frame at a moment, so the moving background
 * (components/backgrounds/AsciiField.svelte) and the pickers' thumbnails
 * draw the same thing. Pure: the caller owns the canvas, the clock and the
 * color, and the moon is a function of time alone, so a frame needs no
 * state from the one before. The aquarium is a world that moves on, so it
 * has its own module (aquarium.js) and component (AquariumField.svelte);
 * its thumbnail is here with the others.
 *
 * A scene gives each cell an ink level from 0 to 1, and the level picks a
 * character from a ramp of denser ones. Levels under GROUND stay blank, so
 * only the subject and a little of its water or sky show.
 */
import type { AsciiParams, AsciiScene } from './resolve';
import { createAquarium } from './aquarium.js';

/** A CSS color as [r, g, b], read back through a canvas so any syntax works. */
export function rgbOf(css: string): [number, number, number] {
	const ctx = document.createElement('canvas').getContext('2d');
	if (!ctx) return [0, 0, 0];
	ctx.fillStyle = '#000';
	ctx.fillStyle = css;
	ctx.fillRect(0, 0, 1, 1);
	const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data;
	return [r, g, b];
}

/** Characters from faint to dense. */
const RAMP = ' .:-=+*#%@';
/** Ink below this level draws nothing. */
const GROUND = 0.1;
/** A cell is this many times taller than the font size. */
const LINE = 1.05;

const clamp = (x: number, a = 0, b = 1) => (x < a ? a : x > b ? b : x);
const smooth = (a: number, b: number, x: number) => {
	x = clamp((x - a) / (b - a));
	return x * x * (3 - 2 * x);
};

/** A stable number in [0, 1) for a pair of integers. */
function hash(x: number, y: number): number {
	let h = (Math.imul(x | 0, 374761393) + Math.imul(y | 0, 668265263)) | 0;
	h = Math.imul(h ^ (h >>> 13), 1274126177);
	return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

function noise(x: number, y: number): number {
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

function fbm(x: number, y: number, octaves = 4): number {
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


type Field = (u: number, v: number, t: number, aspect: number) => number;

const FIELDS: Record<Exclude<AsciiScene, 'aquarium'>, Field> = {
	// A cratered moon turning, its lit side moving across it.
	moon(u, v, t, aspect) {
		const x = (u - aspect / 2) / 0.38;
		const y = (v - 0.5) / 0.38;
		const q = x * x + y * y;
		if (q > 1) return hash(Math.floor(u * 140), Math.floor(v * 90)) > 0.994 ? 0.45 : 0;
		const z = Math.sqrt(1 - q);
		const lon = Math.atan2(x, z) + t * 0.06;
		const lat = Math.asin(y);
		const ground = fbm(lon * 2.2 + 9, lat * 2.2, 5);
		const craters = smooth(0.55, 0.62, fbm(lon * 5, lat * 5, 3));
		const a = t * 0.03;
		const lx = Math.cos(a) * 0.8;
		const ly = -0.25;
		const lz = Math.sin(a) * 0.5 + 0.55;
		const lit = (x * lx + y * ly + z * lz) / Math.hypot(lx, ly, lz);
		return clamp(clamp(lit * 1.4 + 0.05) * (0.55 + 0.5 * ground - 0.25 * craters) + 0.04);
	},
};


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
): void {
	ctx.clearRect(0, 0, width, height);
	ctx.font = `${p.cell}px ui-monospace, "SF Mono", SFMono-Regular, Menlo, monospace`;
	ctx.textBaseline = 'top';
	const cw = ctx.measureText('M').width;
	const ch = p.cell * LINE;
	const cols = Math.max(4, Math.floor(width / cw));
	const rows = Math.max(4, Math.floor(height / ch));
	const fieldHeight = rows * ch;
	const aspect = (cols * cw) / fieldHeight;
	const time = t * p.speed;
	// The aquarium draws itself (AquariumField.svelte).
	if (p.scene === 'aquarium') return;
	const field = FIELDS[p.scene];
	const n = RAMP.length - 1;
	const grid: string[][] = [];

	for (let r = 0; r < rows; r++) {
		const row = new Array<string>(cols);
		const v = (r + 0.5) / rows;
		for (let c = 0; c < cols; c++) {
			const b = field(((c + 0.5) * cw) / fieldHeight, v, time, aspect);
			row[c] = b < GROUND ? ' ' : RAMP[Math.max(1, Math.round(clamp((b - GROUND) / (1 - GROUND)) * n))];
		}
		grid.push(row);
	}

	ctx.fillStyle = ink;
	ctx.globalAlpha = opacity;
	const ox = (width - cols * cw) / 2;
	const oy = (height - fieldHeight) / 2;
	for (let r = 0; r < rows; r++) ctx.fillText(grid[r].join(''), ox, oy + r * ch);
	ctx.globalAlpha = 1;
}

/** How strong the characters are in each appearance. */
export function asciiOpacity(dark: boolean): number {
	return dark ? 0.5 : 0.42;
}

/** The moment a still frame shows: the moon half lit. */
export const ASCII_STILL_AT = 8;

const previews = new Map<string, string>();

/**
 * A still of an ASCII picture as a `data:` URL, for a picker card: drawn on
 * the desk color, in the current theme. Cached per picture and theme.
 */
export function asciiPreview(id: string, p: AsciiParams, dark: boolean, width = 320, height = 180): string {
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
	if (p.scene === 'aquarium') {
		// A few seconds into a fresh world, so its animals are under way.
		const world = createAquarium();
		world.resize(width, height, 1, { dark, bg: rgbOf(desk), ink: rgbOf(ink) });
		for (let i = 0; i < 24; i++) world.advance(0.25);
		world.draw(ctx);
		const url = canvas.toDataURL('image/png');
		previews.set(key, url);
		return url;
	}
	// A card is small, so its characters are smaller and darker than the field's to read at all.
	drawAscii(ctx, width, height, { ...p, cell: 6 }, ASCII_STILL_AT / p.speed, ink, Math.min(0.95, asciiOpacity(dark) * 1.8));
	ctx.globalCompositeOperation = 'destination-over';
	ctx.fillStyle = desk;
	ctx.fillRect(0, 0, width, height);
	const url = canvas.toDataURL('image/png');
	previews.set(key, url);
	return url;
}
