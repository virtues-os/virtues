import { describe, expect, it } from 'vitest';
import { iconForName, poolIcon } from './iconWords';
import { PROJECT_ICON } from '$lib/utils/iconHelpers';

describe('iconForName', () => {
	it('picks the icon of the first word that matches', () => {
		expect(iconForName('Marathon in April')).toBe('mynaui:activity');
		expect(iconForName("Nick's dinner")).toBe('mynaui:bowl');
		expect(iconForName('Moving')).toBe('mynaui:truck');
		expect(iconForName('AI consciousness')).toBe('mynaui:atom');
	});

	it('reads plural and verb endings', () => {
		expect(iconForName('Cooked meals')).toBe('mynaui:bowl');
		expect(iconForName('Hikes this fall')).toBe('mynaui:mountain');
		expect(iconForName('Studies')).toBe('mynaui:graduation-cap');
	});

	it('is null when nothing matches', () => {
		expect(iconForName('Untitled')).toBeNull();
		expect(iconForName('')).toBeNull();
	});
});

describe('poolIcon', () => {
	it('gives one id the same icon every time, never the Projects glyph', () => {
		const first = poolIcon('thr_123');
		expect(poolIcon('thr_123')).toBe(first);
		expect(first).toMatch(/^mynaui:/);
		expect(first).not.toBe(PROJECT_ICON);
	});

	it('spreads ids across the pool', () => {
		const icons = new Set(Array.from({ length: 40 }, (_, i) => poolIcon(`thr_${i}`)));
		expect(icons.size).toBeGreaterThan(10);
	});
});
