/**
 * Draws the Graph's points with WebGL: one round point per moment, eased to
 * a new place, color and alpha when the layout changes.
 *
 * The camera (zoom and pan) eases too. In 3D the field tips back so height
 * is time, the points turn into matte spheres, and the field turns slowly
 * on its own; dragging turns it, and W, A, S, D, Space and Shift fly
 * through it. Each frame writes the camera to the HTML layer drawn over the
 * points (`--px`, `--py` and `--zm` on the overlay, `--tilt`, `--yaw` and
 * `--wx`, `--wy`, `--wz` on its turning layer), so the labels move with
 * them. The CSS perspective there matches the one in the shader. The
 * keys fly only while the pointer is on the field, so they never take a
 * key from the rest of the page.
 *
 * The loop runs only while something moves, and stops on destroy.
 */
import { FIELD_H, FIELD_W } from './life';

export interface DrawDot {
	x: number;
	y: number;
	/** Height, in 3D: time. */
	z: number;
	/** 0 to 1 each. */
	rgb: [number, number, number];
	alpha: number;
	size: number;
	/** New since you last looked: it twinkles. */
	fresh?: boolean;
}

export interface Camera {
	/** The field's scale on screen, fit times zoom. */
	scale: number;
	panX: number;
	panY: number;
}

type V3 = [number, number, number];

interface Dot {
	from: V3;
	to: V3;
	moved: number;
	lag: number;
	a0: number;
	a1: number;
	faded: number;
	c0: V3;
	c1: V3;
	tinted: number;
	size: number;
	fresh: boolean;
}

/** The CSS perspective on the field, in px, and where it looks from (a share of the height). */
export const PERSPECTIVE = 1500;
export const ORIGIN_Y = 0.4;
/** How far the field tips back in 3D, in degrees. */
const TILT = 56;
const MOVE_MS = 1150;
const FADE_MS = 450;
const TINT_MS = 600;
/** Keys that fly in 3D. */
const FLY = new Set(['KeyW', 'KeyA', 'KeyS', 'KeyD', 'Space', 'ShiftLeft', 'ShiftRight']);

const ease = (x: number) => {
	x = Math.max(0, Math.min(1, x));
	return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
};
const lin = (x: number) => Math.max(0, Math.min(1, x));

const VERT = `
attribute vec3 a_pos; attribute vec4 a_col; attribute float a_s;
uniform vec2 u_view, u_pan; uniform vec3 u_w;
uniform float u_scale, u_dpr, u_t, u_tilt, u_yaw, u_d, u_oy, u_base;
varying vec4 v_col; varying float v_f;
void main() {
	vec3 p = a_pos + u_w - vec3(${FIELD_W / 2}.0, ${FIELD_H / 2}.0, 0.0);
	float cy = cos(u_yaw), sy = sin(u_yaw);
	p = vec3(cy * p.x - sy * p.y, sy * p.x + cy * p.y, p.z);
	float ct = cos(u_tilt), st = sin(u_tilt);
	p = vec3(p.x, ct * p.y - st * p.z, st * p.y + ct * p.z);
	p.xy *= u_scale;
	vec2 L = u_view * 0.5 + u_pan + p.xy;
	vec2 org = vec2(u_view.x * 0.5, u_view.y * u_oy);
	float w = 1.0 - p.z / u_d;
	vec2 s = org + (L - org) / w;
	gl_Position = vec4(s.x / u_view.x * 2.0 - 1.0, 1.0 - s.y / u_view.y * 2.0, 0.0, 1.0);
	// A size of 1.2 or more marks a new point, which twinkles.
	float f = step(1.2, a_s), tw = 0.5 + 0.5 * sin(u_t * 2.4 + a_pos.x * 0.37 + a_pos.y * 0.21);
	gl_PointSize = max(1.0, u_base * a_s * (1.0 + f * 0.35 * tw) * u_scale / w * u_dpr);
	v_col = a_col; v_f = f * tw;
}`;

const FRAG = `
precision mediump float;
varying vec4 v_col; varying float v_f; uniform float u_sphere;
void main() {
	vec2 q = gl_PointCoord * 2.0 - 1.0; float r2 = dot(q, q);
	if (r2 > 1.0) discard;
	// A matte sphere in 3D: lit a little from above and in front.
	vec3 n = vec3(q.x, -q.y, sqrt(1.0 - r2));
	float shade = 0.78 + 0.22 * (n.z * 0.7 + (q.y * -0.5 + 0.5) * 0.3);
	vec3 c = mix(v_col.rgb * mix(1.0, shade, u_sphere), vec3(1.0), v_f * 0.35);
	float a = min(1.0, v_col.a + v_f * 0.3) * (1.0 - smoothstep(0.8, 1.0, r2));
	gl_FragColor = vec4(c * a, a);
}`;

const UNIFORMS = ['u_view', 'u_pan', 'u_w', 'u_scale', 'u_dpr', 'u_t', 'u_tilt', 'u_yaw', 'u_d', 'u_oy', 'u_base', 'u_sphere'];

export class LifeRenderer {
	private gl: WebGLRenderingContext | null;
	private u: Record<string, WebGLUniformLocation | null> = {};
	private buf: Float32Array = new Float32Array(0);
	private dots: Dot[] = [];
	private raf = 0;
	private busyUntil = 0;
	private cam: Camera = { scale: 1, panX: 0, panY: 0 };
	private target: Camera = { scale: 1, panX: 0, panY: 0 };
	private snap = false;
	private last = 0;
	private lastKey = '';
	/** Some point twinkles, so the loop keeps drawing. */
	private twinkling = false;

	// 3D
	private is3d = false;
	private tilt = 0;
	/** Extra tilt from dragging up and down, in degrees. */
	private tiltBias = 0;
	private yaw = 0;
	private sphere = 0;
	/** Where flying has taken you, and how fast you are going. */
	private fly: V3 = [0, 0, 0];
	private vel: V3 = [0, 0, 0];
	private keys = new Set<string>();
	/** When you last turned or flew, so the field waits before it turns on its own. */
	private touched = 0;
	private flyHome = false;
	/** The pointer is on the field, so the fly keys are its. */
	private armed = false;
	/** Draw order, back to front, while the points are spheres. */
	private order: number[] = [];

	constructor(
		private canvas: HTMLCanvasElement,
		private overlay: HTMLElement | null,
		private turner: HTMLElement | null,
		private reduced: boolean,
	) {
		this.gl = canvas.getContext('webgl', { alpha: true, premultipliedAlpha: true, antialias: true });
		if (this.gl) this.init(this.gl);
		// Capture runs before the page's own shortcuts, so D flies and doesn't also set a due date.
		window.addEventListener('keydown', this.keyDown, true);
		window.addEventListener('keyup', this.keyUp);
		window.addEventListener('blur', this.blur);
	}

	/** False where WebGL is missing; the view then says so. */
	get ok() {
		return !!this.gl;
	}

	private init(gl: WebGLRenderingContext) {
		const sh = (type: number, src: string) => {
			const o = gl.createShader(type)!;
			gl.shaderSource(o, src);
			gl.compileShader(o);
			return o;
		};
		const prog = gl.createProgram()!;
		gl.attachShader(prog, sh(gl.VERTEX_SHADER, VERT));
		gl.attachShader(prog, sh(gl.FRAGMENT_SHADER, FRAG));
		gl.linkProgram(prog);
		if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
			console.error('[LifeRenderer] the shaders did not link:', gl.getProgramInfoLog(prog));
			this.gl = null;
			return;
		}
		gl.useProgram(prog);
		gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
		const at = (n: string, size: number, off: number) => {
			const l = gl.getAttribLocation(prog, n);
			gl.enableVertexAttribArray(l);
			gl.vertexAttribPointer(l, size, gl.FLOAT, false, 32, off);
		};
		at('a_pos', 3, 0);
		at('a_col', 4, 12);
		at('a_s', 1, 28);
		for (const n of UNIFORMS) this.u[n] = gl.getUniformLocation(prog, n);
		gl.enable(gl.BLEND);
		gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
	}

	destroy() {
		cancelAnimationFrame(this.raf);
		this.raf = 0;
		window.removeEventListener('keydown', this.keyDown, true);
		window.removeEventListener('keyup', this.keyUp);
		window.removeEventListener('blur', this.blur);
		this.gl?.getExtension('WEBGL_lose_context')?.loseContext();
		this.gl = null;
		this.overlay = null;
		this.turner = null;
	}

	setReduced(reduced: boolean) {
		this.reduced = reduced;
		if (reduced) this.twinkling = false;
	}

	/** The points, one per index. A point whose place, color or alpha changed eases to it. */
	setDots(next: DrawDot[]) {
		const now = performance.now();
		if (this.dots.length !== next.length) {
			// A new set of points blooms in where it is.
			this.dots = next.map((d, k) => ({
				from: [d.x, d.y, d.z],
				to: [d.x, d.y, d.z],
				moved: 0,
				lag: ((k * 37) % 100) * 2.8,
				a0: 0,
				a1: d.alpha,
				faded: now + ((k * 53) % 100) * 6,
				c0: d.rgb,
				c1: d.rgb,
				tinted: 0,
				size: d.size,
				fresh: !!d.fresh,
			}));
		} else {
			next.forEach((d, k) => {
				const o = this.dots[k];
				if (o.to[0] !== d.x || o.to[1] !== d.y || o.to[2] !== d.z) {
					o.from = this.posOf(o, now);
					o.to = [d.x, d.y, d.z];
					o.moved = now + o.lag;
				}
				if (o.a1 !== d.alpha) {
					o.a0 = this.alphaOf(o, now);
					o.a1 = d.alpha;
					o.faded = now;
				}
				if (o.c1[0] !== d.rgb[0] || o.c1[1] !== d.rgb[1] || o.c1[2] !== d.rgb[2]) {
					o.c0 = this.colorOf(o, now);
					o.c1 = d.rgb;
					o.tinted = now;
				}
				o.size = d.size;
				o.fresh = !!d.fresh;
			});
		}
		this.twinkling = !this.reduced && next.some((d) => d.fresh && d.alpha > 0);
		this.wake(MOVE_MS + 400);
	}

	/** Where the camera should go. With `snap` it goes at once, as while you drag. */
	setCamera(cam: Camera, snap = false) {
		this.target = cam;
		this.snap = snap || this.reduced;
		this.wake(600);
	}

	/** Tip the field into 3D, or lay it flat again. Flat, it also turns and flies home. */
	set3d(on: boolean) {
		if (on === this.is3d) return;
		this.is3d = on;
		this.keys.clear();
		if (!on) this.flyHome = true;
		this.wake(1600);
	}

	/** Whether the pointer is on the field. Off it, the fly keys stop and go back to the page. */
	setArmed(on: boolean) {
		this.armed = on;
		if (!on) this.keys.clear();
	}

	/** Turn the field by a drag of dx, dy px. */
	turn(dx: number, dy: number) {
		if (!this.is3d) return;
		this.yaw += dx * 0.35;
		this.tiltBias = Math.max(-30, Math.min(22, this.tiltBias + dy * 0.15));
		this.touched = performance.now();
		this.wake(400);
	}

	/** Back to where 3D starts: no flying, no extra tilt. */
	resetFlight() {
		this.flyHome = true;
		this.tiltBias = 0;
		this.wake(1600);
	}

	/** Draw again, as after a resize. */
	redraw() {
		this.lastKey = '';
		this.wake(50);
	}

	/** The points as they are drawn now, on a canvas of their own, for a picture of the field. */
	snapshot(): HTMLCanvasElement | null {
		const gl = this.gl;
		if (!gl) return null;
		this.draw(gl, performance.now());
		const out = document.createElement('canvas');
		out.width = this.canvas.width;
		out.height = this.canvas.height;
		// Read in the same task as the draw, before the buffer is handed to the screen.
		out.getContext('2d')?.drawImage(this.canvas, 0, 0);
		return out;
	}

	private keyDown = (e: KeyboardEvent) => {
		if (!this.is3d || !this.armed || !FLY.has(e.code) || e.metaKey || e.ctrlKey || e.altKey) return;
		const t = e.target;
		if (t instanceof Element && t.closest('input, textarea, select, [contenteditable="true"], [role="dialog"], [role="menu"]')) return;
		e.preventDefault();
		e.stopPropagation();
		this.keys.add(e.code);
		this.touched = performance.now();
		this.wake(200);
	};
	private keyUp = (e: KeyboardEvent) => {
		this.keys.delete(e.code);
	};
	private blur = () => this.keys.clear();

	private posOf(d: Dot, now: number): V3 {
		const e = this.reduced ? 1 : ease((now - d.moved) / MOVE_MS);
		return [0, 1, 2].map((i) => d.from[i] + (d.to[i] - d.from[i]) * e) as V3;
	}
	private alphaOf(d: Dot, now: number) {
		const e = this.reduced ? 1 : lin((now - d.faded) / FADE_MS);
		return d.a0 + (d.a1 - d.a0) * e;
	}
	private colorOf(d: Dot, now: number): V3 {
		const e = this.reduced ? 1 : lin((now - d.tinted) / TINT_MS);
		return [0, 1, 2].map((i) => d.c0[i] + (d.c1[i] - d.c0[i]) * e) as V3;
	}

	private wake(ms: number) {
		this.busyUntil = Math.max(this.busyUntil, performance.now() + ms);
		if (!this.raf && this.gl) this.raf = requestAnimationFrame(this.frame);
	}

	/** Moves the tilt, the turn and the flight one frame on. True while any of them still moves. */
	private step3d(now: number, dt: number): boolean {
		const k = this.reduced ? 1 : 1 - Math.pow(1 - 0.065, dt);
		const tilt = this.is3d ? TILT + this.tiltBias : 0;
		this.tilt += (tilt - this.tilt) * k;
		this.sphere += ((this.is3d ? 1 : 0) - this.sphere) * (this.reduced ? 1 : 1 - Math.pow(0.92, dt));
		let turning = false;
		if (this.is3d) {
			if (!this.reduced && now - this.touched > 1800) {
				this.yaw += 0.025 * dt;
				turning = true;
			}
		} else {
			this.tiltBias = 0;
			const home = Math.round(this.yaw / 360) * 360;
			this.yaw += (home - this.yaw) * k;
		}
		const w = this.fly;
		const v = this.vel;
		const flying = this.is3d && !this.flyHome;
		if (flying) {
			const sp = 7 / Math.max(0.6, this.cam.scale);
			const ks = this.keys;
			const fx = (ks.has('KeyA') ? 1 : 0) - (ks.has('KeyD') ? 1 : 0);
			const fy = (ks.has('KeyW') ? 1 : 0) - (ks.has('KeyS') ? 1 : 0);
			const fz = (ks.has('ShiftLeft') || ks.has('ShiftRight') ? 1 : 0) - (ks.has('Space') ? 1 : 0);
			const ya = (this.yaw * Math.PI) / 180;
			const tx = (Math.cos(ya) * fx + Math.sin(ya) * fy) * sp;
			const ty = (-Math.sin(ya) * fx + Math.cos(ya) * fy) * sp;
			const kf = 1 - Math.pow(1 - 0.14, dt);
			v[0] += (tx - v[0]) * kf;
			v[1] += (ty - v[1]) * kf;
			v[2] += (fz * sp - v[2]) * kf;
			if (fx || fy || fz) this.touched = now;
			w[0] = Math.max(-900, Math.min(900, w[0] + v[0] * dt));
			w[1] = Math.max(-900, Math.min(900, w[1] + v[1] * dt));
			w[2] = Math.max(-500, Math.min(400, w[2] + v[2] * dt));
		} else {
			v[0] = v[1] = v[2] = 0;
			for (let i = 0; i < 3; i++) w[i] += -w[i] * k;
			if (this.flyHome && Math.abs(w[0]) + Math.abs(w[1]) + Math.abs(w[2]) < 0.5) {
				this.flyHome = false;
				w[0] = w[1] = w[2] = 0;
			}
		}
		const still = Math.abs(this.tilt - tilt) < 0.01 && Math.abs(this.sphere - (this.is3d ? 1 : 0)) < 0.001;
		const flat = this.is3d || Math.abs(this.yaw - Math.round(this.yaw / 360) * 360) < 0.01;
		const moved = Math.abs(v[0]) + Math.abs(v[1]) + Math.abs(v[2]) > 0.01 || Math.abs(w[0]) + Math.abs(w[1]) + Math.abs(w[2]) > (flying ? 1e9 : 0.01);
		return turning || !still || !flat || moved || this.keys.size > 0;
	}

	private frame = (now: number) => {
		this.raf = 0;
		const gl = this.gl;
		if (!gl) return;
		const dt = Math.min(4, (now - (this.last || now - 16.7)) / 16.7);
		this.last = now;
		const k = this.snap ? 1 : 1 - Math.pow(1 - 0.2, dt);
		const c = this.cam;
		const t = this.target;
		c.scale += (t.scale - c.scale) * k;
		c.panX += (t.panX - c.panX) * k;
		c.panY += (t.panY - c.panY) * k;
		const settled = Math.abs(t.scale - c.scale) < 1e-4 && Math.abs(t.panX - c.panX) < 0.05 && Math.abs(t.panY - c.panY) < 0.05;
		if (settled) Object.assign(c, t);
		const going = this.step3d(now, dt);
		const w = this.fly;
		const key = [c.scale, c.panX, c.panY, this.tilt, this.yaw, this.sphere, w[0], w[1], w[2]].map((x) => x.toFixed(3)).join();
		if (key !== this.lastKey) {
			this.overlay?.style.setProperty('--px', c.panX.toFixed(2));
			this.overlay?.style.setProperty('--py', c.panY.toFixed(2));
			this.overlay?.style.setProperty('--zm', c.scale.toFixed(4));
			const r = this.turner?.style;
			r?.setProperty('--tilt', this.tilt.toFixed(3));
			r?.setProperty('--yaw', this.yaw.toFixed(3));
			r?.setProperty('--wx', w[0].toFixed(2));
			r?.setProperty('--wy', w[1].toFixed(2));
			r?.setProperty('--wz', w[2].toFixed(2));
		}
		const moving = this.twinkling || key !== this.lastKey || now < this.busyUntil;
		this.lastKey = key;
		if (moving) this.draw(gl, now);
		if (moving || going || !settled) this.raf = requestAnimationFrame(this.frame);
	};

	private draw(gl: WebGLRenderingContext, now: number) {
		const cv = this.canvas;
		const dpr = Math.min(2, window.devicePixelRatio || 1);
		const W = cv.clientWidth;
		const H = cv.clientHeight;
		if (!W || !H) return;
		if (cv.width !== Math.round(W * dpr) || cv.height !== Math.round(H * dpr)) {
			cv.width = Math.round(W * dpr);
			cv.height = Math.round(H * dpr);
		}
		const n = this.dots.length;
		if (this.buf.length !== n * 8) this.buf = new Float32Array(n * 8);
		const b = this.buf;
		const lift = 1 + 0.7 * this.sphere;
		// Spheres are drawn back to front, so a near one covers a far one. Flat points need no order.
		const order = this.order;
		order.length = n;
		for (let i = 0; i < n; i++) order[i] = i;
		const pos = this.dots.map((d) => this.posOf(d, now));
		if (this.sphere > 0.01) {
			const ya = (this.yaw * Math.PI) / 180;
			const ta = (this.tilt * Math.PI) / 180;
			const sy = Math.sin(ya);
			const cy = Math.cos(ya);
			const st = Math.sin(ta);
			const ct = Math.cos(ta);
			const f = this.fly;
			const depth = pos.map((p) => {
				const x = p[0] + f[0] - FIELD_W / 2;
				const y = p[1] + f[1] - FIELD_H / 2;
				return st * (sy * x + cy * y) + ct * (p[2] + f[2]);
			});
			order.sort((a, b) => depth[a] - depth[b]);
		}
		order.forEach((k, i) => {
			const d = this.dots[k];
			const p = pos[k];
			const col = this.colorOf(d, now);
			// A new point grows in with a small overshoot.
			const bloom = this.reduced ? 1 : lin((now - d.faded) / 900);
			const o = i * 8;
			b[o] = p[0];
			b[o + 1] = p[1];
			b[o + 2] = p[2];
			b[o + 3] = col[0];
			b[o + 4] = col[1];
			b[o + 5] = col[2];
			b[o + 6] = Math.min(1, this.alphaOf(d, now) * lift);
			b[o + 7] = (d.fresh && d.a1 > 0 ? 1.3 : d.size) * (d.a0 === 0 && bloom < 1 ? 1 + 2.70158 * Math.pow(bloom - 1, 3) + 1.70158 * Math.pow(bloom - 1, 2) : 1);
		});
		gl.viewport(0, 0, cv.width, cv.height);
		gl.clearColor(0, 0, 0, 0);
		gl.clear(gl.COLOR_BUFFER_BIT);
		gl.bufferData(gl.ARRAY_BUFFER, b, gl.DYNAMIC_DRAW);
		const u = this.u;
		gl.uniform2f(u.u_view, W, H);
		gl.uniform2f(u.u_pan, this.cam.panX, this.cam.panY);
		gl.uniform3f(u.u_w, this.fly[0], this.fly[1], this.fly[2]);
		gl.uniform1f(u.u_scale, this.cam.scale);
		gl.uniform1f(u.u_dpr, dpr);
		gl.uniform1f(u.u_t, now / 1000);
		gl.uniform1f(u.u_tilt, (this.tilt * Math.PI) / 180);
		gl.uniform1f(u.u_yaw, (this.yaw * Math.PI) / 180);
		gl.uniform1f(u.u_d, PERSPECTIVE);
		gl.uniform1f(u.u_oy, ORIGIN_Y);
		gl.uniform1f(u.u_base, 3 + 4 * this.sphere);
		gl.uniform1f(u.u_sphere, this.sphere);
		gl.drawArrays(gl.POINTS, 0, n);
	}
}

/** A CSS color, `var()` and all, as 0 to 1 RGB, read through an element in the page. */
export function rgbOf(probe: HTMLElement, css: string): V3 {
	probe.style.color = '';
	probe.style.color = css;
	const m = getComputedStyle(probe).color.match(/[\d.]+/g);
	return m && m.length >= 3 ? [+m[0] / 255, +m[1] / 255, +m[2] / 255] : [0.55, 0.55, 0.57];
}
