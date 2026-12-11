/**
 * Draws the Graph view's field on a canvas: every point in 3D, turned by
 * a yaw and a pitch and seen in perspective, moving between the layouts
 * in graph.ts. One requestAnimationFrame loop runs while the page is
 * visible and stops on destroy.
 *
 * Colors come from custom properties on `host` (`--gf-*`, and the theme's
 * `--cat-*` for projects), read with getComputedStyle, since a canvas
 * cannot resolve var(). They are read again every second, so a change of
 * theme or accent reaches the canvas without a reload.
 */
import { LENS_PITCH, type Field } from './graph';

/** The perspective's focal length, in the layout's units. */
const F = 3;
/** How far the field slides left while the card is open, in px. */
const CARD_SHIFT = -110;
const REPLAY_MS = 7000;
const FIRST_MORPH = { delay: 250, dur: 2400 };
const LENS_MORPH_MS = 1900;
const GROW_MORPH_MS = 1400;

interface Colors {
	bg: string;
	bgCenter: string;
	fg: string;
	mut: string;
	acc: string;
	dust: string;
	serif: string;
	sans: string;
	projects: string[];
}

export interface RendererHooks {
	/** The point under the pointer changed, or -1. */
	onHover?: (i: number) => void;
	/** A click that was not a drag, on a point or (-1) on the open field. */
	onClick?: (i: number) => void;
}

export class FieldRenderer {
	private canvas: HTMLCanvasElement;
	private host: HTMLElement;
	private hooks: RendererHooks;
	private field: Field | null = null;
	private cur = new Float32Array(0);
	private P = new Float32Array(0);
	private morph: { from: Float32Array; to: Float32Array; t0: number; dur: number } | null = null;
	private la = [0, 0, 0, 0];
	private lens = 0;
	private iso = -1;
	private sel = -1;
	private near: number[] = [];
	private hover = -1;
	private yaw = 0.6;
	private pitch = 0.2;
	private pitchU = 0;
	private ox = 0;
	/** How far the legend reaches into the field from the left, in CSS pixels. */
	private inset = 0;
	private cardOpen = false;
	private drag: { x: number; y: number; moved: boolean } | null = null;
	private reveal = 1;
	private replaying = false;
	private reduced: boolean;
	private dark = true;
	private colors: Colors | null = null;
	private projectCss: string[] = [];
	private colorsAt = 0;
	private last = 0;
	private raf = 0;
	private dead = false;
	private dirty = true;
	private monthName: (ms: number) => string;
	/** What the point labels are clipped to. */
	labelOf: (i: number) => string = () => '';

	constructor(canvas: HTMLCanvasElement, host: HTMLElement, opts: { reduced: boolean; hooks?: RendererHooks; monthName: (ms: number) => string }) {
		this.canvas = canvas;
		this.host = host;
		this.reduced = opts.reduced;
		this.hooks = opts.hooks ?? {};
		this.monthName = opts.monthName;
		document.addEventListener('visibilitychange', this.wake);
		this.start();
	}

	destroy() {
		this.dead = true;
		cancelAnimationFrame(this.raf);
		this.raf = 0;
		document.removeEventListener('visibilitychange', this.wake);
	}

	private wake = () => {
		if (!document.hidden) this.start();
	};

	private start() {
		if (this.dead || this.raf) return;
		this.last = 0;
		this.raf = requestAnimationFrame(this.tick);
	}

	private tick = (now: number) => {
		this.raf = 0;
		if (this.dead || document.hidden) return;
		try {
			this.frame(now);
		} catch (e) {
			console.error('[InboxGraph] frame failed:', e);
		}
		this.raf = requestAnimationFrame(this.tick);
	};

	// ── what the view tells it ────────────────────────────────────────────

	/**
	 * A new set of points. A point already drawn moves from where it is;
	 * a new one opens out from the middle.
	 */
	setField(f: Field) {
		const old = this.field;
		const oldCur = this.cur;
		const to = f.lay[this.lens];
		const from = new Float32Array(f.n * 3);
		for (let i = 0; i < f.n; i++) {
			const j = old ? old.index.get(f.points[i].key) : undefined;
			for (let c = 0; c < 3; c++) from[i * 3 + c] = j !== undefined ? oldCur[j * 3 + c] : to[i * 3 + c] * 0.02;
		}
		this.field = f;
		this.cur = from;
		this.P = new Float32Array(f.n * 3);
		if (this.sel >= f.n) this.sel = -1;
		this.near = this.near.filter((j) => j < f.n);
		this.hover = -1;
		this.colorsAt = 0;
		if (this.reduced) {
			this.cur = new Float32Array(to);
			this.morph = null;
		} else {
			const first = !old;
			this.morph = { from: new Float32Array(from), to, t0: performance.now() + (first ? FIRST_MORPH.delay : 0), dur: first ? FIRST_MORPH.dur : GROW_MORPH_MS };
		}
		this.dirty = true;
	}

	setLens(l: number) {
		const f = this.field;
		if (l === this.lens) return;
		this.lens = l;
		if (!f) return;
		if (this.reduced) {
			this.cur = new Float32Array(f.lay[l]);
			this.morph = null;
			this.pitch = LENS_PITCH[l];
			this.la = this.la.map((_, i) => (i === l ? 1 : 0));
		} else this.morph = { from: new Float32Array(this.cur), to: f.lay[l], t0: performance.now(), dur: LENS_MORPH_MS };
		this.dirty = true;
	}

	setProjectColors(css: string[]) {
		this.projectCss = css;
		this.colorsAt = 0;
		this.dirty = true;
	}

	setInset(px: number) {
		this.inset = px;
		this.dirty = true;
	}

	setIso(k: number) {
		this.iso = k;
		this.dirty = true;
	}

	setSelection(i: number, near: number[], cardOpen: boolean) {
		this.sel = i;
		this.near = near;
		this.cardOpen = cardOpen;
		this.dirty = true;
	}

	setDark(dark: boolean) {
		this.dark = dark;
		this.colorsAt = 0;
		this.dirty = true;
	}

	setReduced(reduced: boolean) {
		this.reduced = reduced;
		if (reduced && this.morph) {
			this.cur.set(this.morph.to);
			this.morph = null;
		}
		this.dirty = true;
	}

	replay() {
		this.reveal = 0;
		this.replaying = true;
		this.dirty = true;
	}

	// ── the pointer ───────────────────────────────────────────────────────

	pointerDown(x: number, y: number) {
		this.drag = { x, y, moved: false };
	}

	pointerMove(x: number, y: number) {
		const d = this.drag;
		if (d) {
			const dx = x - d.x;
			const dy = y - d.y;
			if (Math.abs(dx) + Math.abs(dy) > 3) d.moved = true;
			if (d.moved) {
				this.yaw += dx * 0.005;
				this.pitchU = Math.max(-0.7, Math.min(0.7, this.pitchU + dy * 0.003));
				d.x = x;
				d.y = y;
				this.dirty = true;
			}
			return;
		}
		const h = this.hit(x, y);
		if (h !== this.hover) {
			this.hover = h;
			this.dirty = true;
			this.hooks.onHover?.(h);
		}
		this.canvas.style.cursor = h >= 0 ? 'pointer' : 'grab';
	}

	pointerUp(x: number, y: number) {
		const d = this.drag;
		this.drag = null;
		if (d && !d.moved) this.hooks.onClick?.(this.hit(x, y));
	}

	pointerLeave() {
		this.drag = null;
		if (this.hover !== -1) {
			this.hover = -1;
			this.dirty = true;
			this.hooks.onHover?.(-1);
		}
	}

	private hit(x: number, y: number): number {
		const f = this.field;
		if (!f) return -1;
		const P = this.P;
		let best = -1;
		let bd = 144;
		for (let i = f.n - 1; i >= 0; i--) {
			const o = i * 3;
			if (!P[o + 2] || (this.iso >= 0 && f.th[i] !== this.iso)) continue;
			const dx = P[o] - x;
			const dy = P[o + 1] - y;
			let q = dx * dx + dy * dy;
			if (i >= f.n0) q *= 0.3;
			if (q < bd) {
				bd = q;
				best = i;
			}
		}
		return best;
	}

	// ── drawing ───────────────────────────────────────────────────────────

	private readColors(): Colors {
		const cs = getComputedStyle(this.host);
		const v = (name: string, fallback: string) => cs.getPropertyValue(name).trim() || fallback;
		const resolve = (css: string) => {
			const m = css.match(/^var\((--[\w-]+)\)$/);
			return m ? v(m[1], 'gray') : css;
		};
		const fg = v('--gf-fg', 'white');
		return {
			bg: v('--gf-bg', 'black'),
			bgCenter: v('--gf-bg-center', 'black'),
			fg,
			mut: v('--gf-mut', 'gray'),
			acc: v('--gf-acc', 'royalblue'),
			dust: v('--gf-dust', fg),
			serif: v('--font-serif', 'Georgia, serif'),
			sans: v('--font-sans', 'sans-serif'),
			projects: this.projectCss.map(resolve),
		};
	}

	private frame(now: number) {
		const cv = this.canvas;
		const w = cv.clientWidth;
		const h = cv.clientHeight;
		if (!w || !h) return;
		const dpr = Math.min(2, window.devicePixelRatio || 1);
		const W = Math.round(w * dpr);
		const H = Math.round(h * dpr);
		if (cv.width !== W || cv.height !== H) {
			cv.width = W;
			cv.height = H;
			this.dirty = true;
		}
		const dt = this.last ? Math.min(50, now - this.last) : 16;
		this.last = now;
		if (!this.colors || now - this.colorsAt > 1000) {
			this.colors = this.readColors();
			this.colorsAt = now;
			this.dirty = true;
		}
		// Under reduced motion nothing moves on its own, so a frame is drawn only when something changed.
		const still = this.reduced && !this.morph && !this.replaying;
		if (still && !this.dirty) return;
		this.dirty = false;

		const ctx = cv.getContext('2d');
		if (!ctx) return;
		ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
		const C = this.colors;
		const f = this.field;
		const dark = this.dark;

		// Ease toward the lens, the card and the slow turn.
		const ease = (ms: number) => (this.reduced ? 1 : Math.min(1, dt / ms));
		if (f && this.morph) {
			const m = this.morph;
			const k = (now - m.t0) / m.dur;
			if (k >= 1) {
				this.cur.set(m.to);
				this.morph = null;
			} else if (k > 0) {
				for (let i = 0; i < f.n; i++) {
					let e = (k - f.dl[i] * 0.4) / 0.6;
					e = e < 0 ? 0 : e > 1 ? 1 : e;
					e = e < 0.5 ? 4 * e * e * e : 1 - Math.pow(-2 * e + 2, 3) / 2;
					const o = i * 3;
					for (let c = 0; c < 3; c++) this.cur[o + c] = m.from[o + c] + (m.to[o + c] - m.from[o + c]) * e;
				}
			}
		}
		for (let l = 0; l < 4; l++) this.la[l] += ((this.lens === l && !this.morph ? 1 : 0) - this.la[l]) * ease(260);
		this.pitch += (LENS_PITCH[this.lens] - this.pitch) * ease(500);
		// On a field too narrow to clear the legend, the points move right into the free space, as far as the right edge allows.
		const r0 = Math.min(w, h) * 0.5;
		const clear = Math.min(Math.max(0, this.inset + 0.8 * r0 - w / 2), Math.max(0, w / 2 - 0.6 * r0));
		this.ox += ((this.cardOpen ? CARD_SHIFT : clear) - this.ox) * ease(300);
		if (!this.drag && !this.reduced) this.yaw += dt * (this.cardOpen ? 0.00005 : 0.00015);
		if (this.replaying) {
			this.reveal += dt / REPLAY_MS;
			if (this.reveal >= 1) {
				this.reveal = 1;
				this.replaying = false;
			}
		}

		const cx = w / 2 + this.ox;
		const cy = h / 2 - 8;
		const R = r0;
		const pt = this.pitch + this.pitchU;
		const cY = Math.cos(this.yaw);
		const sY = Math.sin(this.yaw);
		const cP = Math.cos(pt);
		const sP = Math.sin(pt);
		const proj = (x: number, y: number, z: number): [number, number, number] => {
			const x1 = x * cY + z * sY;
			const z1 = -x * sY + z * cY;
			const y1 = y * cP - z1 * sP;
			const z2 = y * sP + z1 * cP;
			const s = F / (F + z2);
			return [cx + x1 * s * R, cy + y1 * s * R, s];
		};

		ctx.globalCompositeOperation = 'source-over';
		ctx.globalAlpha = 1;
		if (dark) {
			const g = ctx.createRadialGradient(cx, cy, 0, cx, cy, Math.max(w, h) * 0.7);
			g.addColorStop(0, C.bgCenter);
			g.addColorStop(1, C.bg);
			ctx.fillStyle = g;
		} else ctx.fillStyle = C.bg;
		ctx.fillRect(0, 0, w, h);
		if (!f) return;

		const P = this.P;
		const cur = this.cur;
		for (let i = 0; i < f.n; i++) {
			const o = i * 3;
			if (f.tt[i] > this.reveal) {
				P[o + 2] = 0;
				continue;
			}
			const q = proj(cur[o], cur[o + 1], cur[o + 2]);
			P[o] = q[0];
			P[o + 1] = q[1];
			P[o + 2] = q[2];
		}

		// The floor under the places.
		if (this.la[3] > 0.02) {
			ctx.strokeStyle = C.fg;
			ctx.globalAlpha = 0.07 * this.la[3];
			ctx.lineWidth = 0.6;
			ctx.beginPath();
			for (let g = -0.8; g <= 0.801; g += 0.2) {
				let a = proj(g, 0.57, -0.8);
				let b = proj(g, 0.57, 0.8);
				ctx.moveTo(a[0], a[1]);
				ctx.lineTo(b[0], b[1]);
				a = proj(-0.8, 0.57, g);
				b = proj(0.8, 0.57, g);
				ctx.moveTo(a[0], a[1]);
				ctx.lineTo(b[0], b[1]);
			}
			ctx.stroke();
		}

		// Fine lines between neighbors in one project.
		ctx.globalAlpha = dark ? 0.11 : 0.08;
		ctx.strokeStyle = C.fg;
		ctx.lineWidth = 0.6;
		ctx.beginPath();
		for (let q = 0; q < f.pairs.length; q += 2) {
			const a = f.pairs[q] * 3;
			const b = f.pairs[q + 1] * 3;
			if (!P[a + 2] || !P[b + 2] || (this.iso >= 0 && f.th[f.pairs[q]] !== this.iso)) continue;
			ctx.moveTo(P[a], P[a + 1]);
			ctx.lineTo(P[b], P[b + 1]);
		}
		ctx.stroke();

		// The moments. In the dark they add up like light.
		const twinkle = !this.reduced;
		ctx.globalCompositeOperation = dark ? 'lighter' : 'source-over';
		let last = -9;
		for (let i = 0; i < f.n0; i++) {
			const o = i * 3;
			const s = P[o + 2];
			if (!s) continue;
			const k = f.th[i];
			if (k !== last) {
				ctx.fillStyle = k < 0 ? C.dust : (C.projects[k] ?? C.mut);
				last = k;
			}
			let a = (s - 0.72) * 2.2;
			a = a < 0.2 ? 0.2 : a > 1 ? 1 : a;
			a *= k < 0 ? (dark ? 0.34 : 0.2) : dark ? 0.9 : 0.8;
			if (this.iso >= 0 && k !== this.iso) a *= 0.12;
			if (twinkle) a *= 0.82 + 0.18 * Math.sin(now * 0.0016 + f.ph[i]);
			const r = f.sz[i] * s;
			ctx.globalAlpha = a;
			if (r < 1.3) ctx.fillRect(P[o] - r, P[o + 1] - r, r * 2, r * 2);
			else {
				ctx.beginPath();
				ctx.arc(P[o], P[o + 1], r, 0, Math.PI * 2);
				ctx.fill();
			}
		}

		// The Inbox on top: a ring, or the accent with a ripple when it is ready for you.
		ctx.globalCompositeOperation = 'source-over';
		for (let i = f.n0; i < f.n; i++) {
			const o = i * 3;
			const s = P[o + 2];
			if (!s) continue;
			const k = f.th[i];
			const fade = this.iso >= 0 && k !== this.iso ? 0.15 : 1;
			if (f.ready[i]) {
				if (!this.reduced) {
					const p = (now * 0.0006 + f.ph[i]) % 1;
					ctx.globalAlpha = (1 - p) * 0.6 * fade;
					ctx.strokeStyle = C.acc;
					ctx.lineWidth = 1.2;
					ctx.beginPath();
					ctx.arc(P[o], P[o + 1], 5 + p * 15, 0, Math.PI * 2);
					ctx.stroke();
				}
				ctx.globalAlpha = fade;
				ctx.fillStyle = C.acc;
				ctx.beginPath();
				ctx.arc(P[o], P[o + 1], 4.2 * s, 0, Math.PI * 2);
				ctx.fill();
			} else {
				ctx.globalAlpha = fade;
				ctx.fillStyle = C.bg;
				ctx.beginPath();
				ctx.arc(P[o], P[o + 1], 4.8 * s, 0, Math.PI * 2);
				ctx.fill();
				ctx.strokeStyle = C.fg;
				ctx.lineWidth = 1.3;
				ctx.stroke();
				ctx.fillStyle = k < 0 ? C.mut : (C.projects[k] ?? C.mut);
				ctx.beginPath();
				ctx.arc(P[o], P[o + 1], 1.9 * s, 0, Math.PI * 2);
				ctx.fill();
			}
		}

		// Names for whatever the points gather around.
		ctx.textAlign = 'center';
		ctx.textBaseline = 'middle';
		ctx.shadowColor = C.bg;
		for (let l = 0; l < 4; l++) {
			if (this.la[l] < 0.02) continue;
			f.labels[l].forEach((L) => {
				const q = proj(L.p[0], L.p[1], L.p[2]);
				let a = (q[2] - 0.7) * 2.4;
				a = (a < 0.35 ? 0.35 : a > 1 ? 1 : a) * this.la[l];
				if (L.project !== undefined && this.iso >= 0 && L.project !== this.iso) a *= 0.25;
				ctx.font = L.serif ? `16px ${C.serif}` : `12px ${C.sans}`;
				ctx.globalAlpha = a;
				ctx.fillStyle = L.serif ? C.fg : C.mut;
				ctx.shadowBlur = 8;
				ctx.fillText(L.text, q[0], q[1]);
				ctx.shadowBlur = 0;
				if (L.project !== undefined) {
					const tw = ctx.measureText(L.text).width;
					ctx.fillStyle = C.projects[L.project] ?? C.mut;
					ctx.fillRect(q[0] - tw / 2 - 13, q[1] - 4, 7, 7);
				}
			});
		}

		const tag = (i: number, strong: boolean) => {
			const o = i * 3;
			if (!P[o + 2]) return;
			ctx.globalAlpha = 1;
			ctx.strokeStyle = C.fg;
			ctx.lineWidth = strong ? 1.6 : 1.1;
			ctx.beginPath();
			ctx.arc(P[o], P[o + 1], strong ? 9 : 7, 0, Math.PI * 2);
			ctx.stroke();
			ctx.font = `13px ${C.sans}`;
			ctx.textAlign = 'left';
			ctx.fillStyle = C.fg;
			ctx.shadowBlur = 10;
			const text = this.labelOf(i);
			// Drawn twice, so the halo is dense enough to read over a bright cloud.
			ctx.fillText(text, P[o] + 15, P[o + 1] - 1);
			ctx.fillText(text, P[o] + 15, P[o + 1] - 1);
			ctx.shadowBlur = 0;
		};
		if (this.sel >= 0 && this.sel < f.n && P[this.sel * 3 + 2]) {
			const o = this.sel * 3;
			ctx.strokeStyle = C.fg;
			ctx.lineWidth = 0.9;
			for (const j of this.near) {
				const b = j * 3;
				if (!P[b + 2]) continue;
				ctx.globalAlpha = 0.55;
				ctx.beginPath();
				ctx.moveTo(P[o], P[o + 1]);
				ctx.lineTo(P[b], P[b + 1]);
				ctx.stroke();
				ctx.globalAlpha = 0.9;
				ctx.beginPath();
				ctx.arc(P[b], P[b + 1], 4.5, 0, Math.PI * 2);
				ctx.stroke();
			}
			tag(this.sel, true);
		}
		if (this.hover >= 0 && this.hover !== this.sel && this.hover < f.n) tag(this.hover, false);

		if (this.replaying) {
			ctx.globalAlpha = 0.9;
			ctx.textAlign = 'left';
			ctx.fillStyle = C.fg;
			ctx.font = `36px ${C.serif}`;
			ctx.fillText(this.monthName(f.start + this.reveal * (f.end - f.start)), 24, h - 92);
		}
		ctx.globalAlpha = 1;
	}
}
