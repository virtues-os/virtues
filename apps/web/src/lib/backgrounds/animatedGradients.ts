/**
 * The animated gradients style: broad soft fields of color that run into
 * each other and drift slowly, under a film grain. AnimatedGradientField
 * draws one in the window through DrawnField, and `animatedGradientPreview`
 * draws a still of the same picture for a picker card. The still Gradients
 * style is lib/backgrounds/gradients.ts, whose grain tile this one shares.
 *
 * A gradient is five colors for each theme, a ground and four that fold
 * over it, and where its field lies: the angle its bands run at, how far
 * they are drawn out, and a seed that picks its place in the noise. A
 * fragment shader draws the field small, at most FIELD_MAX pixels wide, and
 * the canvas scales it up. The field has no edges, so nothing is lost, and
 * it costs little at 20 frames a second. The grain goes on at full size
 * after. Dark colors are deep and Light ones mid tones, so the theme's ink
 * reads over both. They are a picture's colors and follow no theme token.
 */
import { grainTile } from './gradients';
import type { AnimatedGradientId, AnimatedGradientParams } from './resolve';

/** The ground, then the four colors that fold over it. */
type Colors = readonly [string, string, string, string, string];

interface Gradient {
	/** The angle the bands run at, in radians. */
	angle: number;
	/** How far the bands are drawn out along that angle: smaller is longer. */
	stretch: number;
	/** Where in the noise the field lies, so no two gradients share a shape. */
	seed: number;
	/** Added to the field before it is colored: a little more of the upper colors. */
	bias: number;
	light: Colors;
	dark: Colors;
}

export const ANIMATED_GRADIENTS: Record<AnimatedGradientId, Gradient> = {
	// Deep blue with red and orange burning through it.
	afterglow: { angle: -0.55, stretch: 0.42, seed: 3.1, bias: 0,
		dark: ['#07080D', '#14204A', '#1E3A94', '#A83226', '#D0603A'],
		light: ['#F1E8E0', '#C3CDEE', '#7F9DEB', '#EC7460', '#F6B08A'] },
	// Teal and green with a violet shade.
	aurora: { angle: 1.2, stretch: 0.36, seed: 11.7, bias: 0,
		dark: ['#04090B', '#0C4A4C', '#1F8A5A', '#3B2A86', '#49B58A'],
		light: ['#EEF4F0', '#BFE6DC', '#86D2B0', '#B5A2EC', '#DDF3C8'] },
	// Indigo and sea blue, lit from below with cyan.
	abyss: { angle: 0.3, stretch: 0.5, seed: 23.4, bias: 0,
		dark: ['#03040C', '#141E6E', '#0E6A8E', '#2C1C78', '#3FA7C8'],
		light: ['#EDF1FB', '#BFCBF6', '#86CCE6', '#A99AEE', '#D5EEF6'] },
	// Indigo into magenta, with the last orange of the day.
	nocturne: { angle: -0.3, stretch: 0.38, seed: 33.2, bias: 0.07,
		dark: ['#08060F', '#20207A', '#8A2468', '#C2561A', '#E08A4A'],
		light: ['#F3ECF2', '#BFC1F2', '#EC93C4', '#F8A966', '#FAD3B0'] },
	// Embers: rust, amber and gold.
	forge: { angle: 0.7, stretch: 0.45, seed: 47.6, bias: 0.02,
		dark: ['#080606', '#3A1A10', '#8A3214', '#C8701C', '#E8B04A'],
		light: ['#F6EFE6', '#F0CFAE', '#EA8A62', '#F3A84E', '#F3DC92'] },
	// Violet and rose with a cold blue.
	nebula: { angle: -0.9, stretch: 0.4, seed: 57.3, bias: 0,
		dark: ['#07050E', '#2E1C6E', '#6A2CA0', '#B03474', '#2C56C0'],
		light: ['#F4EFFA', '#D2C6F2', '#B596EE', '#F29CC4', '#94B6F2'] },
	// Moss, olive and ochre, with teal in the shade.
	lichen: { angle: 0.5, stretch: 0.48, seed: 64.8, bias: 0,
		dark: ['#050805', '#1C3A1A', '#4E6E22', '#9A8A22', '#1C6A5E'],
		light: ['#F2F4E8', '#CFE2B8', '#A2CC88', '#EADC80', '#7CC2B4'] },
	// Ice blue, with a little rose.
	polar: { angle: -0.15, stretch: 0.34, seed: 78.5, bias: 0,
		dark: ['#05070B', '#1A2E48', '#3A6C8E', '#6AA6C0', '#6A3A52'],
		light: ['#F2F6F8', '#C6DCEE', '#98C2E4', '#B4E2EA', '#EEBAC8'] },
};

/** The field's own clock at time 0, which is also the still the thumbnails and Reduce motion show. */
const CLOCK_AT_START = 30;
/** How fast the field's clock runs against the real one: slow enough that the color seems to drift. */
const PACE = 0.4;
/** The widest the field is drawn before the canvas scales it up, in pixels. */
const FIELD_MAX = 640;

const VERTEX = 'attribute vec2 a; void main() { gl_Position = vec4(a, 0., 1.); }';

// Two noise fields warp a third, so the smears lean and run together. Each
// color shows where the field and one of the warps are high, so a color
// folds over the ones under it rather than sitting in a band. In Dark the
// picture falls off into the ground at the bottom edge, under the composer.
const FRAGMENT = `
precision highp float;
uniform vec2 res;
uniform float t, ang, stretch, seed, dark, bias;
uniform vec3 c0, c1, c2, c3, c4;
float hash(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
float noise(vec2 p) {
	vec2 i = floor(p), f = fract(p);
	f = f * f * f * (f * (f * 6. - 15.) + 10.);
	return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
}
float fbm(vec2 p) {
	float a = .5, s = 0.;
	for (int i = 0; i < 2; i++) { s += a * noise(p); p = p * 1.9 + vec2(17.3, 9.1); a *= .3; }
	return s / .65;
}
vec3 field(vec2 p, float tt) {
	vec2 q = vec2(fbm(p + vec2(0., tt)), fbm(p + vec2(5.2, 1.3) - tt));
	vec2 r = vec2(fbm(p + 1.4 * q + vec2(1.7, 9.2) + tt * .7), fbm(p + 1.4 * q + vec2(8.3, 2.8) - tt * .5));
	return vec3(fbm(p + 1.3 * r), r);
}
void main() {
	vec2 uv = gl_FragCoord.xy / res;
	vec2 p = (uv - .5) * vec2(res.x / res.y, 1.);
	float ca = cos(ang), sa = sin(ang);
	p = mat2(ca, -sa, sa, ca) * p;
	p = p * vec2(mix(stretch, 1., .35), 1.) + seed;
	vec3 v = field(p, t * .02);
	float f = v.x + bias;
	vec3 col = c0;
	col = mix(col, c1, smoothstep(.28, .68, f));
	col = mix(col, c2, smoothstep(.38, .78, v.y) * smoothstep(.2, .6, f));
	col = mix(col, c3, smoothstep(.46, .8, v.z) * smoothstep(.3, .7, f));
	col = mix(col, c4, smoothstep(.56, .88, f) * smoothstep(.42, .75, v.z));
	col = mix(col, c0, dark * smoothstep(.55, 0., uv.y) * .75);
	gl_FragColor = vec4(col, 1.);
}`;

const UNIFORMS = ['res', 't', 'ang', 'stretch', 'seed', 'dark', 'bias', 'c0', 'c1', 'c2', 'c3', 'c4'] as const;

interface Field {
	canvas: HTMLCanvasElement;
	gl: WebGLRenderingContext;
	u: Record<(typeof UNIFORMS)[number], WebGLUniformLocation | null>;
}

/** One WebGL canvas draws every field, the window's and the thumbnails'. */
let shared: Field | null = null;
/** WebGL was asked for and refused: the plain fallback draws from then on. */
let refused = false;

function fieldCanvas(): Field | null {
	if (shared && !shared.gl.isContextLost()) return shared;
	if (refused || typeof document === 'undefined') return null;
	shared = null;
	const canvas = document.createElement('canvas');
	const gl = canvas.getContext('webgl', { alpha: false, antialias: false, depth: false, preserveDrawingBuffer: true });
	if (!gl) {
		refused = true;
		return null;
	}
	const program = gl.createProgram();
	const shaders = ([[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]] as const).map(([type, source]) => {
		const shader = gl.createShader(type);
		if (shader) {
			gl.shaderSource(shader, source);
			gl.compileShader(shader);
		}
		return shader;
	});
	for (const shader of shaders) if (program && shader) gl.attachShader(program, shader);
	if (program) {
		gl.bindAttribLocation(program, 0, 'a');
		gl.linkProgram(program);
	}
	// A shader that does not compile fails the link too.
	if (!program || !gl.getProgramParameter(program, gl.LINK_STATUS)) {
		refused = true;
		return null;
	}
	gl.useProgram(program);
	// One triangle that covers the whole canvas.
	gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
	gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
	gl.enableVertexAttribArray(0);
	gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
	const u = Object.fromEntries(UNIFORMS.map((name) => [name, gl.getUniformLocation(program, name)])) as Field['u'];
	shared = { canvas, gl, u };
	return shared;
}

function rgb(hex: string): [number, number, number] {
	const n = parseInt(hex.slice(1), 16);
	return [(n >> 16) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
}

/** The field for a picture `width` by `height`, drawn small, or null without WebGL. */
function renderField(g: Gradient, dark: boolean, clock: number, width: number, height: number): HTMLCanvasElement | null {
	const field = fieldCanvas();
	if (!field) return null;
	const { canvas, gl, u } = field;
	const w = Math.max(1, Math.min(FIELD_MAX, Math.round(width)));
	const h = Math.max(1, Math.round((w * height) / width));
	if (canvas.width !== w || canvas.height !== h) {
		canvas.width = w;
		canvas.height = h;
	}
	gl.viewport(0, 0, w, h);
	gl.uniform2f(u.res, w, h);
	gl.uniform1f(u.t, clock);
	gl.uniform1f(u.ang, g.angle);
	gl.uniform1f(u.stretch, g.stretch);
	gl.uniform1f(u.seed, g.seed);
	gl.uniform1f(u.bias, g.bias);
	gl.uniform1f(u.dark, dark ? 1 : 0);
	const colors = dark ? g.dark : g.light;
	(['c0', 'c1', 'c2', 'c3', 'c4'] as const).forEach((name, i) => gl.uniform3fv(u[name], rgb(colors[i])));
	gl.drawArrays(gl.TRIANGLES, 0, 3);
	return canvas;
}

/** The second layer of grain sits this far from the first, in pixels, so the tile's repeat does not show. */
const GRAIN_SHIFT = [37, 19] as const;

/**
 * Film grain, one cell to a canvas pixel, in two layers: one over the whole
 * picture, and one that shows most in the dark parts in Dark (screen) and
 * in the color in Light (multiply), as grain does on film.
 */
function drawGrain(ctx: CanvasRenderingContext2D, dark: boolean): void {
	const tile = grainTile();
	const pattern = tile && ctx.createPattern(tile, 'repeat');
	if (!pattern) return;
	const { width, height } = ctx.canvas;
	ctx.save();
	ctx.setTransform(1, 0, 0, 1, 0, 0);
	ctx.imageSmoothingEnabled = false;
	ctx.fillStyle = pattern;
	ctx.globalCompositeOperation = 'overlay';
	ctx.globalAlpha = 0.14;
	ctx.fillRect(0, 0, width, height);
	ctx.translate(GRAIN_SHIFT[0], GRAIN_SHIFT[1]);
	ctx.globalCompositeOperation = dark ? 'screen' : 'multiply';
	ctx.globalAlpha = dark ? 0.09 : 0.12;
	ctx.fillRect(-GRAIN_SHIFT[0], -GRAIN_SHIFT[1], width, height);
	ctx.restore();
}

/**
 * Draw a gradient over the whole canvas, `width` by `height` in the
 * context's own units, as it is `t` seconds after it started moving.
 */
export function drawAnimatedGradient(ctx: CanvasRenderingContext2D, width: number, height: number, p: AnimatedGradientParams, dark: boolean, t: number): void {
	const gradient = ANIMATED_GRADIENTS[p.gradient];
	if (!gradient) return;
	const field = renderField(gradient, dark, CLOCK_AT_START + t * PACE, width, height);
	if (field) {
		ctx.drawImage(field, 0, 0, width, height);
	} else {
		// A web view without WebGL gets the colors as a still wash.
		const [c0, c1, c2] = dark ? gradient.dark : gradient.light;
		const wash = ctx.createLinearGradient(0, 0, width * 0.3, height);
		wash.addColorStop(0, c1);
		wash.addColorStop(0.55, c2);
		wash.addColorStop(1, c0);
		ctx.fillStyle = wash;
		ctx.fillRect(0, 0, width, height);
	}
	drawGrain(ctx, dark);
}

const previews = new Map<string, string>();

/** A still of a gradient as a `data:` URL, for a picker card, in Light or Dark as asked. Cached per picture and theme. */
export function animatedGradientPreview(id: string, p: AnimatedGradientParams, dark: boolean, width = 320, height = 160): string {
	const key = `${id}:${dark ? 'dark' : 'light'}`;
	const cached = previews.get(key);
	if (cached) return cached;
	if (typeof document === 'undefined') return '';
	const canvas = document.createElement('canvas');
	canvas.width = width;
	canvas.height = height;
	const ctx = canvas.getContext('2d');
	if (!ctx) return '';
	drawAnimatedGradient(ctx, width, height, p, dark, 0);
	const url = canvas.toDataURL('image/png');
	previews.set(key, url);
	return url;
}
