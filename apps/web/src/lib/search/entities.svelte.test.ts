// Search finds every kind of wiki subject by name: people, places,
// organizations and objects. The names here are invented.
import { beforeAll, describe, expect, it, vi } from 'vitest';

const things = vi.fn();
vi.mock('$lib/wiki/api', () => ({
	listPeople: async () => [{ id: 'p1', name: 'David Okafor', ref_count: 4 }],
	listPlaces: async () => [{ id: 'pl1', name: 'Harbor Library', ref_count: 2 }],
	listOrganizations: async () => [{ id: 'o1', name: 'Harbor Rowing Club', ref_count: 9 }],
	listThings: () => things(),
}));

const { entities, matchEntities, ENTITY_NOUN } = await import('./entities.svelte');

describe('subjects in search', () => {
	beforeAll(async () => {
		things.mockResolvedValue([{ id: 't1', title: 'Harbor kayak', summary: null }]);
		await entities.load();
	});

	it('finds organizations and objects as well as people and places', () => {
		const kinds = matchEntities('harbor', 5).map((x) => x.row.kind);
		expect(kinds).toEqual(expect.arrayContaining(['place', 'org', 'object']));
	});

	it('links each kind to its own page', () => {
		const urls = Object.fromEntries(matchEntities('harbor', 5).map((x) => [x.row.kind, x.row.url]));
		expect(urls.org).toBe('/org/o1');
		expect(urls.object).toBe('/object/t1');
	});

	it('breaks a tie between equal matches by mentions', () => {
		expect(matchEntities('harbor', 5)[0].row.kind).toBe('org');
	});

	it('names every kind', () => {
		expect(ENTITY_NOUN.org).toBe('Organization');
		expect(ENTITY_NOUN.object).toBe('Object');
	});
});

describe('a server without objects', () => {
	it('still loads the other subjects', async () => {
		vi.resetModules();
		const { ApiError } = await import('$lib/api/client');
		things.mockRejectedValue(new ApiError(404, 'not found'));
		const fresh = await import('./entities.svelte');
		await fresh.entities.load();
		expect(fresh.matchEntities('harbor', 5).map((x) => x.row.kind)).toEqual(['org', 'place']);
	});

	it('does not hide other failures', async () => {
		vi.resetModules();
		const { ApiError } = await import('$lib/api/client');
		things.mockRejectedValue(new ApiError(500, 'broken'));
		const fresh = await import('./entities.svelte');
		await expect(fresh.entities.load()).rejects.toThrow();
	});
});
