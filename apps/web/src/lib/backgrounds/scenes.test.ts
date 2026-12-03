import { describe, expect, it } from 'vitest';
import { drawAscii } from './ascii';
import { drawDots } from './dots';
import { SCENES, skylines, type SceneId } from './scenes';

const IDS = Object.keys(SCENES) as SceneId[];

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
	arcs = 0;
	moveTo() {}
	arc() {
		this.arcs++;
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
			for (const scene of IDS) {
				for (const dark of [false, true]) {
					const { ctx, fills } = recorder();
					drawDots(ctx, 660, 240, { scene, gap: 7, speed: 1 }, 20, '#000', 0.6, dark);
					// One fill for the sky and one per layer.
					expect(fills()).toBe(SCENES[scene].layers.length + 1);
				}
			}
		} finally {
			globalThis.Path2D = original;
		}
	});
});
