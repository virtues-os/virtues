import { describe, expect, it } from 'vitest';
import { drawAscii } from './ascii';
import { DOT_SCENES, type DotSceneId } from './dotScenes';
import { drawDots, skylines as dotSkylines } from './dots';
import { SCENES, skylines, type SceneId } from './scenes';

const IDS = Object.keys(SCENES) as SceneId[];
const DOT_IDS = Object.keys(DOT_SCENES) as DotSceneId[];

/** A canvas context that records what is drawn and paints nothing. */
function recorder() {
	const text: string[] = [];
	let fills = 0;
	const ctx = {
		font: '',
		textBaseline: '',
		fillStyle: '',
		globalAlpha: 1,
		clearRect() {},
		measureText: () => ({ width: 6.6 }),
		fillText: (line: string) => void text.push(line),
		fill: () => void fills++,
	} as unknown as CanvasRenderingContext2D;
	return { ctx, text, fills: () => fills };
}

class FakePath {
	/** The radius of every dot drawn since this was last emptied. */
	static sizes: number[] = [];
	moveTo() {}
	arc(_x: number, _y: number, radius: number) {
		FakePath.sizes.push(radius);
	}
}

describe('the scenes', () => {
	it('gives every layer a finite skyline at every moment', () => {
		const us = Array.from({ length: 80 }, (_, i) => i * 0.05);
		for (const id of IDS) {
			for (const t of [0, 20, 3600]) {
				for (const line of skylines(SCENES[id], us, t)) {
					expect(line.H.every(Number.isFinite)).toBe(true);
					expect(line.S.every(Number.isFinite)).toBe(true);
				}
			}
		}
	});

	it('gives every layer of a dots scene a finite skyline at every moment', () => {
		const us = Array.from({ length: 80 }, (_, i) => i * 0.05);
		for (const id of DOT_IDS) {
			for (const t of [0, 20, 3600]) {
				for (const line of dotSkylines(DOT_SCENES[id], us, t)) {
					expect([...line.H, ...line.S, ...line.B].every(Number.isFinite)).toBe(true);
				}
			}
		}
	});

	it('draws each scene as characters, the same for the same moment', () => {
		for (const scene of IDS) {
			const first = recorder();
			const again = recorder();
			drawAscii(first.ctx, 660, 240, { scene, cell: 11, speed: 1 }, 20, '#000', 0.8, false);
			drawAscii(again.ctx, 660, 240, { scene, cell: 11, speed: 1 }, 20, '#000', 0.8, false);
			expect(first.text.join('').trim().length).toBeGreaterThan(40);
			expect(again.text).toEqual(first.text);
		}
	});

	it('outlines a skyline with slopes', () => {
		const { ctx, text } = recorder();
		drawAscii(ctx, 660, 240, { scene: 'mountains', cell: 11, speed: 1 }, 20, '#000', 0.8, false);
		const all = text.join('');
		expect(all).toContain('/');
		expect(all).toContain('\\');
	});

	it('draws each scene as dots in both appearances', () => {
		const original = globalThis.Path2D;
		globalThis.Path2D = FakePath as unknown as typeof Path2D;
		try {
			for (const scene of DOT_IDS) {
				for (const dark of [false, true]) {
					const { ctx, fills } = recorder();
					drawDots(ctx, 660, 240, { scene, gap: 6, speed: 1 }, 20, '#000', 0.6, dark);
					// One fill for the sky, one per layer, and one for a figure in front.
					expect(fills()).toBe(DOT_SCENES[scene].layers.length + (DOT_SCENES[scene].front ? 2 : 1));
					expect(FakePath.sizes.every((size) => Number.isFinite(size) && size >= 0)).toBe(true);
					expect(FakePath.sizes.length).toBeGreaterThan(40);
					FakePath.sizes = [];
				}
			}
		} finally {
			globalThis.Path2D = original;
		}
	});
});
