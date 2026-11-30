import { describe, expect, it } from 'vitest';
import type { BrowsingPage } from './api';
import { bySite, clockSpan, withoutRepeats } from './browsing';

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

describe('withoutRepeats', () => {
	it('lists a page opened again right after itself once, and keeps a later return to it', () => {
		const at = (id: string, url: string): BrowsingPage => ({ id, at: '2026-03-03T15:00:00Z', url, site: 'example.org', title: url });
		const pages = [at('a', '/one'), at('b', '/one'), at('c', '/two'), at('d', '/one')];
		expect(withoutRepeats(pages).map((p) => p.id)).toEqual(['a', 'c', 'd']);
	});

	it('treats one title on one site as the same page, whatever the address', () => {
		const map = (id: string, url: string): BrowsingPage => ({ id, at: '2026-03-03T15:00:00Z', url, site: 'example.org', title: 'A map' });
		const untitled = (id: string, url: string): BrowsingPage => ({ id, at: '2026-03-03T15:00:00Z', url, site: 'example.org', title: null });
		expect(withoutRepeats([map('a', '/@1'), map('b', '/@2'), untitled('c', '/x'), untitled('d', '/y')]).map((p) => p.id)).toEqual(['a', 'c', 'd']);
	});

	it('collapses a repeat that another site sat between, inside that site\'s group', () => {
		const groups = bySite([
			{ id: 'a', at: '2026-03-03T15:00:00Z', url: '/one', site: 'example.org', title: 'One' },
			{ id: 'b', at: '2026-03-03T15:01:00Z', url: '/x', site: 'example.com', title: 'X' },
			{ id: 'c', at: '2026-03-03T15:02:00Z', url: '/one', site: 'example.org', title: 'One' },
		]);
		expect(groups[0].pages.map((p) => p.id)).toEqual(['a']);
	});
});

describe('clockSpan', () => {
	it('says the half of the day once when both ends share it', () => {
		expect(clockSpan('2026-03-03T15:10:00Z', '2026-03-03T17:20:00Z', 'America/Chicago')).toBe('9:10 to 11:20 am');
		expect(clockSpan('2026-03-03T15:10:00Z', '2026-03-03T19:20:00Z', 'America/Chicago')).toBe('9:10 am to 1:20 pm');
		expect(clockSpan('2026-03-03T15:10:00Z', '2026-03-03T15:10:30Z', 'America/Chicago')).toBe('9:10 am');
	});
});
