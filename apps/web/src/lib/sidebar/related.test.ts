import { describe, expect, it, vi } from 'vitest';

// The stores are runes classes; the set only reads these two fields.
vi.mock('$lib/stores/chatSessions.svelte', () => ({
	chatSessions: { sessions: [{ conversation_id: 'c_filed', project_id: 'p_1' }, { conversation_id: 'c_loose', project_id: null }] },
}));
vi.mock('$lib/stores/project.svelte', () => ({
	projectStore: { getCached: (id: string) => (id === 'p_1' ? { items: [{ url: '/page/p_item' }] } : undefined) },
}));

import { hasRelated, LINKED_MAX, relatedRoutes } from './related';

describe('relatedRoutes', () => {
	it('adds the server’s routes in its order, up to the cap', () => {
		const linked = ['/page/a', '/chat/b', '/page/c', '/chat/d', '/page/e', '/chat/f', '/page/g'];
		expect([...relatedRoutes(null, linked)]).toEqual(linked.slice(0, LINKED_MAX));
	});

	it('does not count a route the project already gives against the cap', () => {
		const linked = ['/chat/c_filed', '/page/a', '/page/p_item', '/page/b', '/page/c', '/page/d', '/page/e', '/page/f'];
		const related = relatedRoutes('p_1', linked);
		expect([...related]).toEqual(['/project/p_1', '/chat/c_filed', '/page/p_item', '/page/a', '/page/b', '/page/c', '/page/d', '/page/e']);
	});

	it('gives the project’s page, its chats and its items', () => {
		expect([...relatedRoutes('p_1')]).toEqual(['/project/p_1', '/chat/c_filed', '/page/p_item']);
	});

	it('is empty with no project and no answer', () => {
		expect(relatedRoutes(null).size).toBe(0);
	});
});

describe('hasRelated', () => {
	it('asks only for an item’s route', () => {
		expect(hasRelated('/chat/c_1')).toBe(true);
		expect(hasRelated('/page/pg_1?view=1')).toBe(true);
		expect(hasRelated('/')).toBe(false);
		expect(hasRelated('/chat')).toBe(false);
		expect(hasRelated('/inbox')).toBe(false);
	});
});
