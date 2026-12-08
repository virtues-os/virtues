import { describe, expect, it } from 'vitest';
import { DOT_PITCH, DOT_TILE, dotMask, dotRadius } from './coverDots';

describe('the cover dots', () => {
	it('is one tile of 256 dots, each inside its own cell', () => {
		const svg = decodeURIComponent(dotMask().slice('url("data:image/svg+xml,'.length, -2));
		expect(svg).toContain(`width="${DOT_TILE}" height="${DOT_TILE}"`);
		const radii = [...svg.matchAll(/ r="([\d.]+)"/g)].map((m) => Number(m[1]));
		expect(radii).toHaveLength(256);
		expect(Math.max(...radii)).toBeLessThan(DOT_PITCH / 2);
	});

	it('varies the dots a little in size', () => {
		const radii = new Set([0, 1, 2, 3, 4, 5, 6, 7].map((x) => dotRadius(x, 3).toFixed(2)));
		expect(radii.size).toBeGreaterThan(3);
	});
});
