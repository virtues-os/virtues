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
