import { describe, expect, it } from 'vitest';
import { SNAPPY, SNAPPY_CURVE, springCurve } from './springEasing';

describe('springCurve', () => {
	it('settles when the CSS form does, about 425 ms for the snappy spring', () => {
		expect(SNAPPY_CURVE.duration).toBe(SNAPPY.duration);
		expect(SNAPPY_CURVE.duration).toBeGreaterThan(400);
		expect(SNAPPY_CURVE.duration).toBeLessThan(450);
	});

	it('starts at 0, ends at 1 and passes 1 on the way', () => {
		const { ease } = SNAPPY_CURVE;
		expect(ease(0)).toBe(0);
		expect(ease(1)).toBe(1);
		const peak = Math.max(...Array.from({ length: 101 }, (_, i) => ease(i / 100)));
		expect(peak).toBeGreaterThan(1);
		expect(peak).toBeLessThan(1.05);
	});

	it('moves forward from rest without a jump', () => {
		const { ease } = springCurve(450, 32);
		expect(ease(0.01)).toBeGreaterThan(0);
		expect(ease(0.01)).toBeLessThan(0.05);
		expect(ease(0.5)).toBeGreaterThan(ease(0.25));
	});
});
