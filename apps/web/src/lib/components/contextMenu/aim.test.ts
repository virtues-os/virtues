import { describe, expect, it } from 'vitest';
import { aimingAt } from './aim';

// A submenu to the right of the row that opened it.
const submenu = { left: 200, right: 380, top: 100, bottom: 260 };

describe('aimingAt', () => {
	it('is true on a diagonal toward the submenu across the rows below', () => {
		expect(aimingAt({ x: 120, y: 115 }, { x: 140, y: 135 }, submenu)).toBe(true);
	});

	it('is false when the pointer goes straight down the menu', () => {
		expect(aimingAt({ x: 120, y: 115 }, { x: 121, y: 160 }, submenu)).toBe(false);
	});

	it('is false when the pointer moves away from the submenu', () => {
		expect(aimingAt({ x: 120, y: 115 }, { x: 100, y: 125 }, submenu)).toBe(false);
	});

	it('works for a submenu that opened to the left', () => {
		const left = { left: 0, right: 100, top: 100, bottom: 260 };
		expect(aimingAt({ x: 160, y: 115 }, { x: 140, y: 140 }, left)).toBe(true);
		expect(aimingAt({ x: 160, y: 115 }, { x: 180, y: 140 }, left)).toBe(false);
	});
});
