import { describe, expect, it } from 'vitest';
import { resampler } from './pcm';

describe('resampler', () => {
	it('halves 48 kHz to 24 kHz by averaging each pair', () => {
		const resample = resampler(48_000, 24_000);
		const out = resample(new Float32Array([0.5, 0.5, -0.25, -0.25, 1, 0]));
		expect([...out]).toEqual([Math.round(0.5 * 0x7fff), Math.round(-0.25 * 0x8000), Math.round(0.5 * 0x7fff)]);
	});

	it('makes the same number of samples however the input is cut into blocks', () => {
		const second = new Float32Array(44_100).map((_, i) => Math.sin(i / 20));
		const whole = resampler(44_100, 24_000)(second);
		const inBlocks = resampler(44_100, 24_000);
		let total = 0;
		for (let i = 0; i < second.length; i += 2048) total += inBlocks(second.subarray(i, i + 2048)).length;
		expect(total).toBe(whole.length);
		expect(Math.abs(whole.length - 24_000)).toBeLessThanOrEqual(1);
	});

	it('clamps a sample louder than full scale', () => {
		const out = resampler(24_000, 24_000)(new Float32Array([2, -2]));
		expect([...out]).toEqual([0x7fff, -0x8000]);
	});
});
