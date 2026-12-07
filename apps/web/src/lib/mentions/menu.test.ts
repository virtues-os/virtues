import { describe, expect, it } from 'vitest';
import type { RefSearchResult } from '$lib/api/client';
import { buildMenu, completionFor, dateRows, matchName, shareRows, webAddress } from './menu';

// Tuesday, December 1, 2026, mid-afternoon.
const NOW = new Date(2026, 11, 1, 15, 0);

const ref = (entity_type: string, id: string, name: string, extra: Partial<RefSearchResult> = {}): RefSearchResult => ({
	id,
	name,
	entity_type,
	icon: 'ri:file-line',
	url: `/${entity_type}/${id}`,
	...extra,
});

const people = [
	ref('person', 'p1', 'David Okafor', { detail: 'Brother-in-law' }),
	ref('person', 'p2', 'Nick', { detail: 'nick@example.com' }),
	ref('person', 'p3', 'Frida Holm'),
	ref('person', 'p4', 'Priya Raman'),
];

describe('the page @ menu', () => {
	it('with nothing typed, shows a resting few per group and hides organizations and files', () => {
		const results = [
			...people,
			ref('page', 'g1', 'Packing list', { detail: 'Trip planning' }),
			ref('page', 'g2', 'Birthday ideas'),
			ref('project', 't1', 'Trip planning'),
			ref('org', 'o1', 'Northwind'),
			ref('file', 'f1', 'notes.txt'),
		];
		const groups = buildMenu(results, '', { now: NOW });
		expect(groups.map((g) => [g.id, g.rows.length])).toEqual([
			['people', 3],
			['work', 2],
			['dates', 2],
		]);
		expect(groups[1].rows[0].detail).toBe('In Trip planning');
		expect(groups[2].rows.map((r) => r.name)).toEqual(['Today', 'Yesterday']);
	});

	it('never offers the page being written', () => {
		const results = [ref('page', 'g1', 'Packing list'), ref('page', 'g2', 'Birthday ideas')];
		const groups = buildMenu(results, '', { now: NOW, self: '/page/g1' });
		expect(groups[0].rows.map((r) => r.name)).toEqual(['Birthday ideas']);
	});

	it('with a query, the groups that match share nine rows', () => {
		expect(shareRows([{ id: 'people', size: 8 }, { id: 'work', size: 1 }, { id: 'dates', size: 2 }], true)).toEqual([5, 1, 2]);
		expect(shareRows([{ id: 'people', size: 8 }, { id: 'work', size: 8 }], true)).toEqual([5, 4]);
		expect(shareRows([{ id: 'people', size: 2 }], true)).toEqual([2]);
	});

	it('puts a name that starts with the query first, then what the page already mentions', () => {
		const results = [ref('person', 'a', 'Anna Nick'), ref('person', 'b', 'Nick'), ref('person', 'c', 'Nicky'), ref('person', 'd', 'Dominick')];
		const groups = buildMenu(results, 'nick', { now: NOW, inPage: new Set(['/person/c']) });
		expect(groups[0].rows.map((r) => r.name)).toEqual(['Nicky', 'Nick', 'Anna Nick', 'Dominick']);
	});

	it('puts the group with the best match first, so Enter takes the strongest', () => {
		const results = [ref('page', 'g1', 'How to pack'), ref('person', 'p1', 'Anna Torres')];
		expect(buildMenu(results, 'to', { now: NOW }).map((g) => g.id)).toEqual(['dates', 'people', 'work']);
		// Equal matches keep the usual order.
		expect(buildMenu([ref('person', 'p3', 'Frida Holm'), ref('project', 't1', 'Friday dinners')], 'fri', { now: NOW }).map((g) => g.id)).toEqual([
			'people',
			'work',
			'dates',
		]);
	});

	it('offers a link for a web address, first and on its own', () => {
		expect(webAddress('example.com')).toBe('https://example.com');
		expect(webAddress('https://example.com/a')).toBe('https://example.com/a');
		expect(webAddress('nick')).toBeNull();
		const groups = buildMenu([], 'example.com', { now: NOW });
		expect(groups[0]).toMatchObject({ id: 'link', rows: [{ kind: 'url', url: 'https://example.com' }] });
	});

	it('marks where the query matched, a word start before the inside of a word', () => {
		expect(matchName('Last Friday', 'fri')).toEqual({
			rank: 1,
			parts: [
				{ text: 'Last ', hit: false },
				{ text: 'Fri', hit: true },
				{ text: 'day', hit: false },
			],
		});
		expect(matchName('Friday', 'fri')?.rank).toBe(0);
		expect(matchName('Okafor', 'kaf')?.rank).toBe(2);
		expect(matchName('Okafor', 'zz')).toBeNull();
	});

	it('completes the highlighted name only when the query is how it starts', () => {
		const [frida] = buildMenu([people[2]], 'fri', { now: NOW })[0].rows;
		expect(completionFor(frida, 'fri')).toBe('da Holm');
		expect(completionFor(frida, 'holm')).toBe('');
		expect(completionFor({ ...frida, kind: 'url' }, 'fri')).toBe('');
	});
});

describe('days in the @ menu', () => {
	it('a weekday offers the coming one and the one before it, each linking to its day page', () => {
		const rows = dateRows('fri', NOW);
		expect(rows.map((r) => [r.name, r.detail, r.url])).toEqual([
			['Friday', 'December 4', '/day/day_2026-12-04'],
			['Last Friday', 'November 27', '/day/day_2026-11-27'],
		]);
		expect(rows[0].label).toBe('Friday, December 4');
	});

	it("today's weekday offers today, next week and last week", () => {
		expect(dateRows('tue', NOW).map((r) => r.name)).toEqual(['Today', 'Next Tuesday', 'Last Tuesday']);
		expect(dateRows('tue', NOW)[0].isToday).toBe(true);
	});

	it('reads today, tomorrow and yesterday from their first letters, and a month with a day', () => {
		expect(dateRows('to', NOW).map((r) => r.name)).toEqual(['Today', 'Tomorrow']);
		expect(dateRows('yes', NOW).map((r) => r.date)).toEqual(['2026-11-30']);
		expect(dateRows('dec24', NOW).map((r) => [r.name, r.date])).toEqual([['December 24', '2026-12-24']]);
		expect(dateRows('feb30', NOW)).toEqual([]);
		expect(dateRows('nick', NOW)).toEqual([]);
	});

	it('for the chat and the pickers: a first group outside the budget, every row, and no days or link when asked', () => {
		const lead = {
			id: 'today',
			label: 'Today',
			rows: [{ key: 'moment:m1', kind: 'moment', name: 'Lunch at the market', label: 'Lunch at the market', url: '/place/l1', icon: 'mynaui:map-pin', detail: '12:00 PM' }],
		};
		const many = Array.from({ length: 8 }, (_, i) => ref('person', `n${i}`, `Nick ${i}`));
		const chat = buildMenu(many, 'nick', { now: NOW, lead, dates: false });
		expect(chat.map((g) => [g.id, g.rows.length])).toEqual([
			['today', 1],
			['people', 5],
		]);
		expect(chat[1].rows[0].result).toBe(many[0]);

		// The search decides what matches; with `link` off a web address adds no row.
		const picker = buildMenu(many, 'example.com', { now: NOW, all: true, link: false, dates: false });
		expect(picker.map((g) => [g.id, g.rows.length])).toEqual([['people', 8]]);
		expect(buildMenu(many, '', { now: NOW, all: true, dates: false }).map((g) => [g.id, g.rows.length])).toEqual([['people', 8]]);
	});
});
