import { describe, expect, it } from 'vitest';
import { dayLabel } from './dayLabel';

describe('dayLabel', () => {
	const now = new Date(2026, 2, 12, 15, 0); // a Thursday afternoon, local time

	it('says Today and Yesterday', () => {
		expect(dayLabel(new Date(2026, 2, 12, 8, 0).toISOString(), now)).toBe('Today');
		expect(dayLabel(new Date(2026, 2, 11, 23, 0).toISOString(), now)).toBe('Yesterday');
	});

	it('names the weekday within the week, then the date', () => {
		const monday = new Date(2026, 2, 9, 10, 0);
		expect(dayLabel(monday.toISOString(), now)).toBe(monday.toLocaleDateString(undefined, { weekday: 'long' }));
		const earlier = new Date(2026, 1, 20, 10, 0);
		expect(dayLabel(earlier.toISOString(), now)).toBe(earlier.toLocaleDateString(undefined, { month: 'long', day: 'numeric' }));
	});

	it('adds the year for an earlier year', () => {
		const lastYear = new Date(2025, 11, 30, 10, 0);
		expect(dayLabel(lastYear.toISOString(), now)).toContain('2025');
	});
});
