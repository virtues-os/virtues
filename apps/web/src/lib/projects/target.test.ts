import { describe, expect, it } from 'vitest';
import { spanStart, targetChoices, targetLabel } from './target';
import { getLocalDateSlug, parseDateSlug } from '$lib/utils/dateUtils';

const now = new Date(2026, 10, 28);
const start = (day: string, span: Parameters<typeof spanStart>[1]) => getLocalDateSlug(spanStart(parseDateSlug(day), span));

describe('spanStart', () => {
	it('gives the first day of each span, as the server does', () => {
		// 2027-04-18 is a Sunday, so its week began on Monday the 12th.
		expect(start('2027-04-18', 'day')).toBe('2027-04-18');
		expect(start('2027-04-18', 'week')).toBe('2027-04-12');
		expect(start('2027-04-18', 'month')).toBe('2027-04-01');
		expect(start('2027-04-18', 'season')).toBe('2027-03-01');
	});

	it('puts January and February in the season December began', () => {
		expect(start('2027-01-09', 'season')).toBe('2026-12-01');
		expect(start('2027-02-28', 'season')).toBe('2026-12-01');
		expect(start('2027-12-31', 'season')).toBe('2027-12-01');
		expect(start('2027-08-31', 'season')).toBe('2027-06-01');
		expect(start('2027-11-30', 'season')).toBe('2027-09-01');
	});

	it('keeps a Monday as its own week', () => {
		expect(start('2027-03-01', 'week')).toBe('2027-03-01');
	});
});

describe('targetLabel', () => {
	it('names each span', () => {
		expect(targetLabel({ on: '2027-04-18', span: 'day' }, now, 'America/Chicago')).toBe('Apr 18, 2027');
		expect(targetLabel({ on: '2027-04-12', span: 'week' }, now, 'America/Chicago')).toBe('Week of Apr 12, 2027');
		expect(targetLabel({ on: '2027-04-01', span: 'month' }, now, 'America/Chicago')).toBe('April 2027');
		expect(targetLabel({ on: '2027-03-01', span: 'season' }, now, 'America/Chicago')).toBe('Spring 2027');
	});

	it('leaves the year off a day or week in this year', () => {
		expect(targetLabel({ on: '2026-12-15', span: 'day' }, now, 'America/Chicago')).toBe('Dec 15');
		expect(targetLabel({ on: '2026-12-14', span: 'week' }, now, 'America/Chicago')).toBe('Week of Dec 14');
	});

	it('names a season for where you are', () => {
		expect(targetLabel({ on: '2027-03-01', span: 'season' }, now, 'Australia/Sydney')).toBe('Fall 2027');
		expect(targetLabel({ on: '2027-09-01', span: 'season' }, now, 'Australia/Sydney')).toBe('Spring 2027');
		expect(targetLabel({ on: '2027-06-01', span: 'season' }, now, 'Europe/Lisbon')).toBe('Summer 2027');
	});

	it('gives both years to a season that starts in December', () => {
		expect(targetLabel({ on: '2026-12-01', span: 'season' }, now, 'America/Chicago')).toBe('Winter 2026-27');
		expect(targetLabel({ on: '2026-12-01', span: 'season' }, now, 'Pacific/Auckland')).toBe('Summer 2026-27');
	});
});

describe('targetChoices', () => {
	it('offers the four spans a day sits in', () => {
		const got = targetChoices('2027-04-18', now).map((c) => [c.span, c.target.on]);
		expect(got).toEqual([
			['day', '2027-04-18'],
			['week', '2027-04-12'],
			['month', '2027-04-01'],
			['season', '2027-03-01'],
		]);
	});
});
