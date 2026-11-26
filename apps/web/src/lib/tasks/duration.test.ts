import { describe, expect, it } from 'vitest';
import { durationLabel } from './duration';

describe('durationLabel', () => {
	it('says minutes under an hour, hours on the hour, and both between', () => {
		expect(durationLabel(5)).toBe('5 min');
		expect(durationLabel(45)).toBe('45 min');
		expect(durationLabel(60)).toBe('1 hr');
		expect(durationLabel(90)).toBe('1 hr 30 min');
		expect(durationLabel(240)).toBe('4 hr');
	});
});
