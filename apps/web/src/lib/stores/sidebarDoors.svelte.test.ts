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
		// 'projects' is an id no build knows now, so it is skipped. Threads and
		// Storage are missing from that save, so each lands after the door
		// before it in the shipped order: Threads after New chat, Storage after Wiki.
		expect(ids(arrange(['wiki', 'tasks', 'projects', 'new-chat', 'pages', 'wiki']))).toEqual([
			'wiki',
			'storage',
			'tasks',
			'new-chat',
			'threads',
			'pages',
		]);
	});

	it('is the shipped arrangement when nothing was saved', () => {
		expect(ids(arrange([]))).toEqual(ids([...DOORS]));
	});

	it('moves among the shown doors and leaves a hidden door where it was', async () => {
		await sidebarDoors.reset();
		await sidebarDoors.setHidden('threads', true);
		// Shown: new-chat, tasks, pages, wiki, storage. Wiki to the top.
		await sidebarDoors.move(3, 0);
		expect(ids(sidebarDoors.visible)).toEqual(['wiki', 'new-chat', 'tasks', 'pages', 'storage']);
		expect(ids(sidebarDoors.all)).toEqual(['wiki', 'threads', 'new-chat', 'tasks', 'pages', 'storage']);
		await sidebarDoors.setHidden('threads', false);
		expect(ids(sidebarDoors.visible)).toEqual(['wiki', 'threads', 'new-chat', 'tasks', 'pages', 'storage']);
		expect(saved.at(-1)).toEqual({
			sidebar_doors: { order: ['wiki', 'threads', 'new-chat', 'tasks', 'pages', 'storage'], hidden: [] },
		});
	});
});
