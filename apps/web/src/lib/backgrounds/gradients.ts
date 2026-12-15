/**
 * The gradients style: soft fields of color that run into each other, under
 * a fine grain. GradientField.svelte draws one in the window and
 * `gradientPreview` draws the same picture as a still for a picker card.
 *
 * A gradient is a ground that changes from top to bottom and a few blurred
 * ellipses of color on it. An ellipse's place and radii are fractions of the
 * picture's width and height, so the picture stretches to any strip or card. Each gradient has its colors for
 * Light and for Dark: mid tones in Light and deep ones in Dark, so the
 * theme's own ink reads over both. They are a picture's colors and follow
 * no theme token.
 */
import type { GradientId, GradientParams } from './resolve';

/** One blurred ellipse: its center and radii as fractions of the width and height, its turn in half circles, then which color and how strong. */
type Shape = readonly [x: number, y: number, rx: number, ry: number, turn: number, color: number, alpha: number];

interface Palette {
	/** The ground at the top and at the bottom. */
	ground: readonly [string, string];
	colors: readonly string[];
}

interface Gradient {
	shapes: readonly Shape[];
	light: Palette;
	dark: Palette;
}

export const GRADIENTS: Record<GradientId, Gradient> = {
	// A clear sky with orange and red burning in from the right.
	ember: {
		shapes: [
			[0.66, 0.45, 0.2, 0.75, 0.12, 0, 1],
			[0.9, 0.7, 0.16, 0.9, -0.1, 1, 1],
			[0.8, 0.0, 0.12, 0.5, 0, 2, 0.8],
			[0.55, 1.05, 0.22, 0.45, 0, 3, 0.9],
			[1.0, 0.2, 0.1, 0.6, 0, 0, 0.8],
			[0.15, 0.3, 0.35, 0.7, 0, 4, 0.6],
		],
		light: { ground: ['#9DCBEA', '#E6D9CB'], colors: ['#EE7B3A', '#C2401D', '#F2A27A', '#F39A45', '#8FC6EE'] },
		dark: { ground: ['#0E1A2A', '#1A1310'], colors: ['#8E4217', '#6E1F0E', '#7A4630', '#8A4A16', '#153A5C'] },
	},
	// Gray-green water falling through indigo into the dark, on a slant.
	tide: {
		shapes: [
			[0.2, 0.15, 0.5, 0.45, 0.1, 0, 0.9],
			[0.5, 0.6, 0.5, 0.4, 0.1, 1, 0.95],
			[0.85, 1.0, 0.5, 0.5, 0.1, 2, 0.95],
			[0.1, 0.95, 0.3, 0.4, 0.1, 3, 0.7],
			[0.95, 0.15, 0.25, 0.5, 0.1, 0, 0.6],
		],
		light: { ground: ['#B9CDD0', '#8FA3C4'], colors: ['#A9C4C6', '#6F7FC0', '#4C4F8C', '#9C8FBF'] },
		dark: { ground: ['#2B4046', '#0B0A14'], colors: ['#4E6F78', '#2E2F74', '#0B0912', '#3B2E5E'] },
	},
	// Peach and rose over warm cream.
	apricot: {
		shapes: [
			[0.2, 0.75, 0.42, 0.68, 0.1, 0, 0.9],
			[0.62, 0.9, 0.42, 0.54, -0.08, 1, 0.9],
			[0.92, 0.45, 0.28, 0.81, 0.08, 2, 0.85],
			[0.42, 0.25, 0.35, 0.47, 0, 3, 0.7],
		],
		light: { ground: ['#F6E7D6', '#F3D2BE'], colors: ['#F4B183', '#EE8F8A', '#F6C36E', '#F9DCC8'] },
		dark: { ground: ['#1C1512', '#24140F'], colors: ['#7A4526', '#6E2F33', '#75561F', '#3A2A22'] },
	},
	// Leaf green and yellow light, with teal in the shade.
	meadow: {
		shapes: [
			[0.15, 0.9, 0.49, 0.61, 0.08, 0, 0.9],
			[0.55, 0.6, 0.31, 0.68, -0.1, 1, 0.85],
			[0.9, 0.85, 0.42, 0.68, 0.1, 2, 0.9],
			[0.75, 0.15, 0.42, 0.41, 0, 3, 0.7],
		],
		light: { ground: ['#DCE9D2', '#C9DDB4'], colors: ['#8FC08A', '#EBDD84', '#5FA9A0', '#CFE8D9'] },
		dark: { ground: ['#101A14', '#0C1712'], colors: ['#2B5A32', '#5E5620', '#1B4F4B', '#1D2E26'] },
	},
	// Lilac and pink with a cool blue edge.
	orchid: {
		shapes: [
			[0.25, 0.6, 0.39, 0.81, 0.12, 0, 0.9],
			[0.6, 0.95, 0.42, 0.54, -0.08, 1, 0.9],
			[0.92, 0.5, 0.31, 0.88, -0.1, 2, 0.9],
			[0.5, 0.15, 0.42, 0.41, 0, 3, 0.7],
		],
		light: { ground: ['#E4DDF3', '#D9CDEE'], colors: ['#B79BE6', '#F0A3C6', '#8FB4EE', '#F1E4F6'] },
		dark: { ground: ['#15121F', '#120E1C'], colors: ['#4A3484', '#73304F', '#25417A', '#2A2238'] },
	},
	// Pale blue and mint, almost white where the light is.
	glacier: {
		shapes: [
			[0.2, 0.85, 0.49, 0.61, -0.08, 0, 0.9],
			[0.6, 0.55, 0.35, 0.68, 0.12, 1, 0.8],
			[0.92, 0.9, 0.39, 0.68, 0.08, 2, 0.9],
			[0.4, 0.2, 0.42, 0.41, 0, 3, 0.8],
		],
		light: { ground: ['#E6F0F4', '#CFE3EE'], colors: ['#8EC3E4', '#A9E0D2', '#6F9FD8', '#F6FAFB'] },
		dark: { ground: ['#0E161C', '#0B1319'], colors: ['#1E4A68', '#1F5A50', '#1B3566', '#22313A'] },
	},
	// Indigo above, magenta through the middle, the last orange low down.
	twilight: {
		shapes: [
			[0.3, 0.2, 0.5, 0.4, -0.05, 0, 0.9],
			[0.55, 0.65, 0.5, 0.25, -0.05, 1, 0.9],
			[0.75, 1.02, 0.45, 0.25, -0.04, 2, 0.95],
			[0.08, 0.9, 0.25, 0.35, 0, 3, 0.8],
		],
		light: { ground: ['#AEB4E6', '#F0C3A8'], colors: ['#8C8FE0', '#E08BB8', '#F6A65E', '#C9A0DC'] },
		dark: { ground: ['#0F1030', '#1C100E'], colors: ['#23246E', '#6C2454', '#8A4416', '#3A2152'] },
	},
	// Sand, ochre and a gray rose.
	sand: {
		shapes: [
			[0.2, 0.9, 0.49, 0.54, 0.06, 0, 0.9],
			[0.6, 0.7, 0.35, 0.68, -0.1, 1, 0.8],
			[0.92, 0.9, 0.35, 0.68, 0.1, 2, 0.85],
			[0.55, 0.15, 0.49, 0.41, 0, 3, 0.7],
		],
		light: { ground: ['#EFE8DC', '#E4D6C0'], colors: ['#D9B77E', '#CFA39A', '#B9A27C', '#F4EEE4'] },
		dark: { ground: ['#181512', '#1A1510'], colors: ['#5E4A22', '#57383A', '#463C28', '#2A2520'] },
	},
};

function rgb(hex: string): string {
	const n = parseInt(hex.slice(1), 16);
	return `${n >> 16},${(n >> 8) & 255},${n & 255}`;
}

/** How many steps an ellipse takes from its full color to nothing. */
const FALLOFF_STEPS = 8;

/** The grain's tile, in grain cells a side, and how strongly it lies on the color. */
const GRAIN_TILE = 128;
const GRAIN_ALPHA = 0.17;

let grain: HTMLCanvasElement | null = null;

/** A tile of gray noise, the same on every call so a still never changes. */
export function grainTile(): HTMLCanvasElement | null {
	if (grain) return grain;
	const tile = document.createElement('canvas');
	tile.width = tile.height = GRAIN_TILE;
	const ctx = tile.getContext('2d');
	if (!ctx) return null;
	const image = ctx.createImageData(GRAIN_TILE, GRAIN_TILE);
	let seed = 0x9e3779b9;
	for (let i = 0; i < image.data.length; i += 4) {
		seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
		const v = seed >>> 24;
		image.data[i] = image.data[i + 1] = image.data[i + 2] = v;
		image.data[i + 3] = 255;
	}
	ctx.putImageData(image, 0, 0);
	grain = tile;
	return tile;
}

/**
 * Draw a gradient over the whole canvas, `width` by `height` in the
 * context's own units. `pixel` is how many canvas pixels one of those units
 * is, so a grain cell is one CSS pixel on any display.
 */
export function drawGradient(ctx: CanvasRenderingContext2D, width: number, height: number, p: GradientParams, dark: boolean, pixel = 1): void {
	const gradient = GRADIENTS[p.gradient];
	if (!gradient) return;
	const palette = dark ? gradient.dark : gradient.light;

	const ground = ctx.createLinearGradient(0, 0, 0, height);
	ground.addColorStop(0, palette.ground[0]);
	ground.addColorStop(1, palette.ground[1]);
	ctx.fillStyle = ground;
	ctx.fillRect(0, 0, width, height);

	for (const [x, y, rx, ry, turn, color, alpha] of gradient.shapes) {
		const c = rgb(palette.colors[color]);
		const fall = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
		for (let i = 0; i <= FALLOFF_STEPS; i++) {
			const t = i / FALLOFF_STEPS;
			// Level at the center and at the rim, so no edge and no point shows.
			fall.addColorStop(t, `rgba(${c},${alpha * (1 - t * t) ** 2})`);
		}
		ctx.save();
		ctx.translate(x * width, y * height);
		ctx.rotate(turn * Math.PI);
		ctx.scale(rx * width, ry * height);
		ctx.fillStyle = fall;
		ctx.fillRect(-1, -1, 2, 2);
		ctx.restore();
	}

	const tile = grainTile();
	const pattern = tile && ctx.createPattern(tile, 'repeat');
	if (!pattern) return;
	ctx.save();
	ctx.setTransform(Math.max(1, Math.round(pixel)), 0, 0, Math.max(1, Math.round(pixel)), 0, 0);
	ctx.imageSmoothingEnabled = false;
	ctx.globalCompositeOperation = 'overlay';
	ctx.globalAlpha = GRAIN_ALPHA;
	ctx.fillStyle = pattern;
	ctx.fillRect(0, 0, ctx.canvas.width, ctx.canvas.height);
	ctx.restore();
}

const previews = new Map<string, string>();

/** A still of a gradient as a `data:` URL, for a picker card, in Light or Dark as asked. Cached per picture and theme. */
export function gradientPreview(id: string, p: GradientParams, dark: boolean, width = 320, height = 160): string {
	const key = `${id}:${dark ? 'dark' : 'light'}`;
	const cached = previews.get(key);
	if (cached) return cached;
	if (typeof document === 'undefined') return '';
	const canvas = document.createElement('canvas');
	canvas.width = width;
	canvas.height = height;
	const ctx = canvas.getContext('2d');
	if (!ctx) return '';
	drawGradient(ctx, width, height, p, dark);
	const url = canvas.toDataURL('image/png');
	previews.set(key, url);
	return url;
}
