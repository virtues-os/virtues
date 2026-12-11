/**
 * Live mode's dot cloud, drawn on a canvas. One loose field of dots changes
 * shape with the conversation (the design: "The dot cloud" board of the
 * voice live mode canvas):
 *
 * - listening: the dots swell with your voice, the swell travelling outward
 *   ring by ring, in dusk;
 * - working: the dots gather into a lit vertical line with one ring per real
 *   step of the chat turn, a done step's ring filled, a light running down;
 * - speaking: the dots follow the assistant's voice, ochre warming to rose at
 *   the peak;
 * - ending: the dots fall away and one row is left, one dot per spoken line,
 *   hollow for you and filled for your assistant.
 *
 * The levels are read from a plain object every frame (`voice.svelte.ts`
 * `levels`), never through component state. Colors come from the theme's
 * tokens at run time; the literals here are only fallbacks, since a canvas
 * cannot resolve `var()`.
 */

import type { VoicePhase } from './transport';

export type CloudPhase = 'rest' | 'listening' | 'working' | 'speaking' | 'ending';

export interface CloudInput {
	phase: CloudPhase;
	mic: number;
	out: number;
	/** The steps of the request with your server, in order. */
	steps: { state: 'running' | 'done' | 'failed' }[];
	/** Who said each finished line, for the row the session ends in. */
	spoken: ('you' | 'assistant')[];
	/** Words heard so far in the line you are saying. */
	words: number;
	reduced: boolean;
}

/**
 * How dense a field is: its pitch, jitter and dot sizes. Live mode uses
 * `LIVE`; the small view that follows you to other pages uses `SMALL`, the
 * Lock Screen and Island density, and draws no rings or rows.
 */
export interface Density {
	pitch: number;
	jitter: number;
	rMin: number;
	rMax: number;
	small: boolean;
}

/** The numbers from the design. */
export const LIVE: Density = { pitch: 13, jitter: 5.5, rMin: 1.1, rMax: 2.8, small: false };
export const SMALL: Density = { pitch: 7, jitter: 3, rMin: 0.9, rMax: 1.9, small: true };
export const PITCH = LIVE.pitch;
const DISK = 0.92;
const REST_ALPHA = 0.26;
const ATTACK_MS = 40;
const RELEASE_MS = 180;
const RING_DELAY_MS = 80;
const MOVE_MS = 130; // a time constant: about 520 ms to settle, the design's gather
const STEP_GAP = 36;
const RING_R = 5;
const RING_STROKE = 1.25;
const LIGHT_LEN = 36;
const LIGHT_MS = 1600;
const FALL_MS = 700;
const ROW_SETTLE_MS = 200;
const ROW_MAX = 24;
const WORDS_MAX = 30;

const FALLBACK = {
	foreground: '#f3f4f5',
	dusk: '#8FA8D2',
	ochre: '#E3B877',
	rose: '#D69C8A',
};

/** The cloud's phase for a session's phase. `idle` is the end of a session, so the dots fall. */
export function cloudPhase(phase: VoicePhase | 'idle'): CloudPhase {
	switch (phase) {
		case 'listening':
			return 'listening';
		case 'thinking':
			return 'working';
		case 'speaking':
			return 'speaking';
		case 'connecting':
			return 'rest';
		default:
			return 'ending';
	}
}

export interface Dot {
	hx: number;
	hy: number;
	ring: number;
	x: number;
	y: number;
	r: number;
	a: number;
}

/** A seeded random number source, so a field of one size is always the same field. */
function seeded(seed: number): () => number {
	let s = seed >>> 0;
	return () => {
		s = (s + 0x6d2b79f5) >>> 0;
		let t = s;
		t = Math.imul(t ^ (t >>> 15), t | 1);
		t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
}

/**
 * The dots of a field `size` across: a hex grid at the design's pitch,
 * each dot moved by a gaussian jitter, kept inside a disk 0.92 of the field.
 * About 220 dots at 220 px and 470 at 320 px.
 */
export function makeDots(size: number, density: Density = LIVE): Dot[] {
	const { pitch, jitter, rMin } = density;
	const rand = seeded(Math.round(size));
	const gauss = () => {
		const u = Math.max(rand(), 1e-9);
		return Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * rand());
	};
	const radius = (size / 2) * DISK;
	const rowH = pitch * Math.sin(Math.PI / 3);
	const dots: Dot[] = [];
	for (let row = -Math.ceil(radius / rowH); row <= Math.ceil(radius / rowH); row++) {
		const offset = row % 2 === 0 ? 0 : pitch / 2;
		for (let col = -Math.ceil(radius / pitch) - 1; col <= Math.ceil(radius / pitch) + 1; col++) {
			const hx = col * pitch + offset + gauss() * jitter;
			const hy = row * rowH + gauss() * jitter;
			const d = Math.hypot(hx, hy);
			if (d > radius) continue;
			dots.push({ hx, hy, ring: Math.round(d / pitch), x: hx, y: hy, r: rMin, a: REST_ALPHA });
		}
	}
	return dots;
}

/** Where each step's ring sits on the line, centered on the field. */
export function stepPositions(count: number): number[] {
	const span = (count - 1) * STEP_GAP;
	return Array.from({ length: count }, (_, i) => -span / 2 + i * STEP_GAP);
}

/** Where the dots gather while working: a vertical line a little longer than the steps. */
export function lineSpan(count: number, size: number): number {
	return Math.min(size * 0.72, Math.max(count - 1, 2) * STEP_GAP + 2 * STEP_GAP);
}

/** The row the session ends in, centered: one x per spoken line. */
export function rowPositions(count: number): number[] {
	const n = Math.min(count, ROW_MAX);
	const span = (n - 1) * PITCH;
	return Array.from({ length: n }, (_, i) => -span / 2 + i * PITCH);
}

function hexToRgb(color: string): [number, number, number] | null {
	const m = /^#([0-9a-f]{6})$/i.exec(color.trim());
	if (!m) return null;
	const n = parseInt(m[1], 16);
	return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function mix(a: string, b: string, t: number): string {
	const ca = hexToRgb(a);
	const cb = hexToRgb(b);
	if (!ca || !cb) return t < 0.5 ? a : b;
	const c = ca.map((v, i) => Math.round(v + (cb[i] - v) * t));
	return `rgb(${c[0]}, ${c[1]}, ${c[2]})`;
}

const easeIn = (t: number) => t * t * t;

/**
 * Draw the cloud on `canvas` until the returned stop is called. `read`
 * gives the current input each frame.
 */
export function runCloud(canvas: HTMLCanvasElement, read: () => CloudInput, density: Density = LIVE): () => void {
	const ctx = canvas.getContext('2d');
	if (!ctx) return () => {};

	let size = 0;
	let dots: Dot[] = [];
	let colors = { ...FALLBACK };
	let colorsAt = 0;
	let frame = 0;
	let last = performance.now();
	let level = 0;
	// Recent levels with their times, so each ring can lag the one inside it.
	const history: { t: number; v: number }[] = [];
	let phaseWas: CloudPhase = 'rest';
	let endingAt = 0;

	function readColors(now: number) {
		if (now - colorsAt < 1000) return;
		colorsAt = now;
		const style = getComputedStyle(canvas);
		const token = (name: string, fallback: string) => style.getPropertyValue(name).trim() || fallback;
		colors = {
			foreground: token('--color-foreground', FALLBACK.foreground),
			dusk: token('--voice-dusk', FALLBACK.dusk),
			ochre: token('--voice-ochre', FALLBACK.ochre),
			rose: token('--voice-rose', FALLBACK.rose),
		};
	}

	function fit() {
		const rect = canvas.getBoundingClientRect();
		const dpr = window.devicePixelRatio || 1;
		const w = Math.max(1, Math.round(rect.width * dpr));
		const h = Math.max(1, Math.round(rect.height * dpr));
		if (canvas.width !== w || canvas.height !== h) {
			canvas.width = w;
			canvas.height = h;
		}
		const next = Math.min(rect.width, rect.height);
		if (Math.abs(next - size) > 1) {
			size = next;
			dots = makeDots(size, density);
		}
		ctx!.setTransform(dpr, 0, 0, dpr, rect.width / 2 * dpr, rect.height / 2 * dpr);
		return rect;
	}

	function levelAt(t: number): number {
		for (let i = history.length - 1; i >= 0; i--) {
			if (history[i].t <= t) return history[i].v;
		}
		return history.length ? history[0].v : 0;
	}

	function draw(now: number) {
		frame = requestAnimationFrame(draw);
		const dt = Math.min(64, now - last);
		last = now;
		readColors(now);
		const rect = fit();
		const input = read();
		const reduced = input.reduced;

		if (input.phase !== phaseWas) {
			if (input.phase === 'ending') endingAt = now;
			phaseWas = input.phase;
		}

		// The level of whoever is talking, with the design's attack and release.
		const target = reduced
			? 0
			: input.phase === 'listening'
				? input.mic
				: input.phase === 'speaking'
					? input.out
					: 0;
		const tau = target > level ? ATTACK_MS : RELEASE_MS;
		level += (target - level) * (1 - Math.exp(-dt / tau));
		history.push({ t: now, v: level });
		while (history.length > 2 && now - history[0].t > 2000) history.shift();

		const k = reduced ? 1 : 1 - Math.exp(-dt / MOVE_MS);
		ctx!.clearRect(-rect.width / 2, -rect.height / 2, rect.width, rect.height);

		const n = dots.length;
		const steps = input.steps;
		const span = lineSpan(steps.length, size);
		const fall = input.phase === 'ending' ? Math.min(1, (now - endingAt) / FALL_MS) : 0;
		const lightY = -span / 2 + (((now % LIGHT_MS) / LIGHT_MS) * (span + LIGHT_LEN)) - LIGHT_LEN / 2;

		for (let i = 0; i < n; i++) {
			const d = dots[i];
			let tx = d.hx;
			let ty = d.hy;
			let tr = density.rMin;
			let ta = REST_ALPHA;
			let color = colors.foreground;

			if (input.phase === 'listening' || input.phase === 'speaking') {
				const l = reduced ? 0.25 : levelAt(now - d.ring * RING_DELAY_MS);
				tr = density.rMin + (density.rMax - density.rMin) * l;
				ta = REST_ALPHA + (0.9 - REST_ALPHA) * Math.min(1, l * 1.4 + 0.2);
				color = input.phase === 'listening' ? colors.dusk : mix(colors.ochre, colors.rose, Math.max(0, l - 0.5) * 2);
			} else if (input.phase === 'working') {
				// Every dot takes a place on the line, in order, with a little spread.
				tx = (d.hx / size) * 3;
				ty = -span / 2 + (i / Math.max(1, n - 1)) * span;
				tr = density.small ? 0.7 : 0.8;
				ta = 0.3;
				if (!reduced && Math.abs(ty - lightY) < LIGHT_LEN / 2) {
					ta = 0.95;
					color = colors.dusk;
				}
			} else if (input.phase === 'ending') {
				tx = d.x;
				ty = d.hy + easeIn(fall) * size * 0.6;
				ta = REST_ALPHA * (1 - fall);
			}

			if (input.phase === 'ending' && !reduced) {
				d.x = tx;
				d.y = ty;
			} else {
				d.x += (tx - d.x) * k;
				d.y += (ty - d.y) * k;
			}
			d.r += (tr - d.r) * (reduced ? 1 : 1 - Math.exp(-dt / ATTACK_MS));
			d.a += (ta - d.a) * k;
			if (d.a < 0.01) continue;
			ctx!.globalAlpha = d.a;
			ctx!.fillStyle = color;
			ctx!.beginPath();
			ctx!.arc(d.x, d.y, d.r, 0, Math.PI * 2);
			ctx!.fill();
		}

		// One ring per step on the line, a done step's ring filled.
		if (input.phase === 'working' && !density.small) {
			const ys = stepPositions(steps.length);
			ctx!.lineWidth = RING_STROKE;
			for (let s = 0; s < steps.length; s++) {
				ctx!.globalAlpha = steps[s].state === 'failed' ? 0.4 : 0.95;
				ctx!.strokeStyle = colors.foreground;
				ctx!.fillStyle = colors.foreground;
				ctx!.beginPath();
				ctx!.arc(0, ys[s], RING_R, 0, Math.PI * 2);
				if (steps[s].state === 'done') ctx!.fill();
				ctx!.stroke();
			}
		}

		// The words you have said in this line settle as a row under the field.
		if (input.phase === 'listening' && input.words > 0 && !density.small) {
			const xs = rowPositions(Math.min(input.words, WORDS_MAX));
			ctx!.globalAlpha = 0.55;
			ctx!.fillStyle = colors.foreground;
			for (const x of xs) {
				ctx!.beginPath();
				ctx!.arc(x, size / 2 + 14, 1.4, 0, Math.PI * 2);
				ctx!.fill();
			}
		}

		// The row the session ends in: hollow is you, filled is your assistant.
		if (input.phase === 'ending' && input.spoken.length > 0 && !density.small) {
			const settle = reduced ? 1 : Math.min(1, Math.max(0, (now - endingAt - (FALL_MS - ROW_SETTLE_MS)) / ROW_SETTLE_MS));
			const xs = rowPositions(input.spoken.length);
			ctx!.globalAlpha = settle * 0.9;
			ctx!.strokeStyle = colors.foreground;
			ctx!.fillStyle = colors.foreground;
			ctx!.lineWidth = 1.2;
			for (let i = 0; i < xs.length; i++) {
				ctx!.beginPath();
				if (input.spoken[i] === 'you') {
					ctx!.arc(xs[i], 0, 2.0, 0, Math.PI * 2);
					ctx!.stroke();
				} else {
					ctx!.arc(xs[i], 0, 2.6, 0, Math.PI * 2);
					ctx!.fill();
				}
			}
		}
		ctx!.globalAlpha = 1;
	}

	frame = requestAnimationFrame(draw);
	return () => cancelAnimationFrame(frame);
}
