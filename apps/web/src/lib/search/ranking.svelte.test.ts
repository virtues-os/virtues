// An unscoped search lists your records and the wiki's subjects as one list,
// ranked by how well the name matches. The names here are invented.
import { describe, expect, it, vi } from 'vitest';

vi.mock('$lib/sidebar/recents.svelte', async (orig) => ({
	...(await orig<object>()),
	recentRows: () => [
		{ kind: 'page', title: 'Notes on the harbor', url: '/page/pg1', ts: 2, untitled: false },
		{ kind: 'chat', title: 'Harbor trip packing', url: '/chat/c1', ts: 1, untitled: false },
	],
}));
vi.mock('$lib/search/entities.svelte', async (orig) => ({
	...(await orig<object>()),
	matchEntities: () => [
		{ row: { kind: 'org', id: 'o1', name: 'Harbor', url: '/org/o1', refs: 3 }, rank: 3 },
	],
}));

// Frecency by `kind:id`, and past picks as `kind:id` → [typed text, score], set per test.
const scores = vi.hoisted(() => new Map<string, number>());
const picks = vi.hoisted(() => new Map<string, [string, number][]>());
vi.mock('$lib/stores/visits.svelte', async (orig) => {
	const real = await orig<typeof import('$lib/stores/visits.svelte')>();
	const score = (kind: string, id: string) => scores.get(`${kind}:${id}`) ?? 0;
	return {
		...real,
		visits: {
			score,
			scoreOf: (route: string) => {
				const v = real.visitOf(route);
				return v ? score(v.kind, v.id) : 0;
			},
			pickScore: (text: string, kind: string, id: string) =>
				(picks.get(`${kind}:${id}`) ?? []).reduce(
					(sum, [q, score]) => sum + score * real.pickWeight(q, real.pickQuery(text)),
					0,
				),
			refresh: () => Promise.resolve(),
			lastVisit: () => 0,
		},
	};
});

const { searchGroups } = await import('./results');

describe('names across sections', () => {
	it('ranks an exact subject above a looser title', () => {
		const groups = searchGroups({ query: 'harbor', here: null, commands: [], content: [] });
		const named = groups.find((g) => g.rows.some((r) => r.kind === 'entity'))!;
		const order = named.rows.map((r) => (r.kind === 'entity' ? r.entity.url : r.kind === 'record' ? r.record.url : ''));
		// The org and the chat both start with "harbor" (3); on a tie the record
		// you opened comes first. The page only contains it as a word (2).
		expect(order).toEqual(['/chat/c1', '/org/o1', '/page/pg1']);
	});
});

describe('what you open most', () => {
	it('breaks a tie between a record and a subject', () => {
		scores.clear();
		scores.set('org:o1', 300);
		const groups = searchGroups({ query: 'harbor', here: null, commands: [], content: [] });
		const named = groups.find((g) => g.rows.some((r) => r.kind === 'entity'))!;
		const order = named.rows.map((r) => (r.kind === 'entity' ? r.entity.url : r.kind === 'record' ? r.record.url : ''));
		expect(order).toEqual(['/org/o1', '/chat/c1', '/page/pg1']);
		scores.clear();
	});

	it('never lifts a looser match above a better one', () => {
		scores.clear();
		scores.set('page:pg1', 1000);
		const groups = searchGroups({ query: 'harbor', here: null, commands: [], content: [] });
		const named = groups.find((g) => g.rows.some((r) => r.kind === 'entity'))!;
		expect(named.rows.at(-1)).toMatchObject({ kind: 'record', record: { url: '/page/pg1' } });
		scores.clear();
	});

	it('orders commands with equal matches by use', () => {
		scores.clear();
		scores.set('command:new-page', 100);
		const run = () => {};
		const commands = [
			{ id: 'new-chat', label: 'New chat', icon: 'x', run },
			{ id: 'new-page', label: 'New page', icon: 'x', run },
		];
		const groups = searchGroups({ query: 'new', here: null, commands, content: [] });
		const rows = groups.find((g) => g.label === 'Commands')!.rows;
		expect(rows.map((r) => (r.kind === 'command' ? r.command.id : ''))).toEqual(['new-page', 'new-chat']);
		scores.clear();
	});
});

describe('what you chose for these letters', () => {
	const namedOrder = (query: string) => {
		const groups = searchGroups({ query, here: null, commands: [], content: [] });
		const named = groups.find((g) => g.rows.some((r) => r.kind === 'entity'))!;
		return named.rows.map((r) => (r.kind === 'entity' ? r.entity.url : r.kind === 'record' ? r.record.url : ''));
	};

	it('puts the row you chose for the same text first', () => {
		picks.clear();
		picks.set('page:pg1', [['harbor', 100]]);
		expect(namedOrder('harbor')[0]).toBe('/page/pg1');
		picks.clear();
	});

	it('counts a pick made with longer or shorter text', () => {
		picks.clear();
		picks.set('page:pg1', [['harbor n', 100]]);
		expect(namedOrder('Harbor')[0]).toBe('/page/pg1');
		picks.clear();
	});

	it('ignores a pick made for other letters', () => {
		picks.clear();
		scores.clear();
		picks.set('page:pg1', [['notes', 100]]);
		expect(namedOrder('harbor')).toEqual(['/chat/c1', '/org/o1', '/page/pg1']);
		picks.clear();
	});
});
