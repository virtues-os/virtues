import { describe, expect, it, vi } from 'vitest';

const saved: unknown[] = [];
vi.mock('$lib/api/client', () => ({
	getProfile: vi.fn(async () => ({ sidebar_doors: null })),
	updateProfile: vi.fn(async (p: unknown) => {
		saved.push(p);
		return {};
	}),
}));

const { arrange, DOORS, sidebarDoors } = await import('./sidebarDoors.svelte');

const ids = (doors: { id: string }[]) => doors.map((d) => d.id);

describe('arranging the doors', () => {
	it('keeps the saved order, skips ids this build does not know, and puts a missing door at its shipped place', () => {
		// 'tasks', 'projects' and 'pages' are ids this build does not know, so
		// they are skipped. Search and Inbox are missing from that save, so
		// each lands after the door before it in the shipped order: Search
		// after New, Inbox after Search.
		expect(ids(arrange(['wiki', 'tasks', 'projects', 'new-chat', 'pages', 'wiki']))).toEqual(['wiki', 'new-chat', 'search', 'threads']);
	});

	it('is the shipped arrangement when nothing was saved', () => {
		expect(ids(arrange([]))).toEqual(ids([...DOORS]));
	});

	it('moves among the shown doors and leaves a hidden door where it was', async () => {
		await sidebarDoors.reset();
		await sidebarDoors.setHidden('threads', true);
		// Shown: new-chat, search, wiki. Wiki to the top.
		await sidebarDoors.move(2, 0);
		expect(ids(sidebarDoors.visible)).toEqual(['wiki', 'new-chat', 'search']);
		expect(ids(sidebarDoors.all)).toEqual(['wiki', 'new-chat', 'threads', 'search']);
		await sidebarDoors.setHidden('threads', false);
		expect(ids(sidebarDoors.visible)).toEqual(['wiki', 'new-chat', 'threads', 'search']);
		expect(saved.at(-1)).toEqual({
			sidebar_doors: { order: ['wiki', 'new-chat', 'threads', 'search'], hidden: [] },
		});
	});
});
