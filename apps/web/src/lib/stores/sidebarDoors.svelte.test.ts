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
		// they are skipped, and so are 'search' and 'new-chat', which are
		// not doors either. Inbox and Skills are missing from that
		// save, so each lands after the door before it in the shipped order:
		// Inbox first, since no door comes before it, and Skills after Wiki.
		expect(ids(arrange(['wiki', 'tasks', 'search', 'new-chat', 'pages', 'wiki']))).toEqual(['threads', 'wiki', 'skills']);
	});

	it('is the shipped arrangement when nothing was saved', () => {
		expect(ids(arrange([]))).toEqual(ids([...DOORS]));
	});

	it('shows only the Inbox until the doors are arranged', async () => {
		await sidebarDoors.reset();
		expect(ids(sidebarDoors.visible)).toEqual(['threads']);
		expect(sidebarDoors.customized).toBe(false);
		await sidebarDoors.setHidden('wiki', false);
		expect(ids(sidebarDoors.visible)).toEqual(['threads', 'wiki']);
		expect(sidebarDoors.customized).toBe(true);
	});

	it('moves among the shown doors and leaves a hidden door where it was', async () => {
		await sidebarDoors.reset();
		await sidebarDoors.setHidden('wiki', false);
		await sidebarDoors.setHidden('skills', false);
		await sidebarDoors.setHidden('threads', true);
		// Shown: wiki, skills. Skills to the top.
		await sidebarDoors.move(1, 0);
		expect(ids(sidebarDoors.visible)).toEqual(['skills', 'wiki']);
		expect(ids(sidebarDoors.all)).toEqual(['threads', 'skills', 'wiki']);
		await sidebarDoors.setHidden('threads', false);
		expect(ids(sidebarDoors.visible)).toEqual(['threads', 'skills', 'wiki']);
		expect(saved.at(-1)).toEqual({
			sidebar_doors: { order: ['threads', 'skills', 'wiki'], hidden: [] },
		});
	});
});
