import { describe, expect, it } from 'vitest';
import { bySite, clockSpan, type BrowsingPage } from './api';

const page = (id: string, at: string, site: string | null): BrowsingPage => ({ id, at, url: null, site, title: id });

describe('bySite', () => {
	it('keeps a site you went back to in one group, sites in the order you first opened them', () => {
		const groups = bySite([
			page('a', '2026-03-03T15:00:00Z', 'example.org'),
			page('b', '2026-03-03T15:05:00Z', 'example.com'),
			page('c', '2026-03-03T15:20:00Z', 'example.org'),
			page('d', '2026-03-03T15:30:00Z', null),
		]);
		expect(groups.map((g) => [g.site, g.pages.map((p) => p.id)])).toEqual([
			['example.org', ['a', 'c']],
			['example.com', ['b']],
			[null, ['d']],
		]);
	});
});

describe('clockSpan', () => {
	it('says the half of the day once when both ends share it', () => {
		expect(clockSpan('2026-03-03T15:10:00Z', '2026-03-03T17:20:00Z', 'America/Chicago')).toBe('9:10 to 11:20 am');
		expect(clockSpan('2026-03-03T15:10:00Z', '2026-03-03T19:20:00Z', 'America/Chicago')).toBe('9:10 am to 1:20 pm');
		expect(clockSpan('2026-03-03T15:10:00Z', '2026-03-03T15:10:30Z', 'America/Chicago')).toBe('9:10 am');
	});
});
