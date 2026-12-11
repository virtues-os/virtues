import { describe, expect, it } from 'vitest';
import type { Task } from '$lib/api/client';
import type { InboxItem } from './items';
import { DEFAULT_SORT, DONE_SORT, pressSort, tableRows } from './table';

const row = (id: string, over: Partial<Task>, project: string | null = null): InboxItem =>
	({ key: `task:${id}`, kind: 'task', ring: 3, title: over.title ?? id, meta: '', projectId: project, task: { id, title: id, due_on: null, planned_at: null, ...over } as Task }) as InboxItem;

const NAMES: Record<string, string> = { t_bike: 'Fix the bike', t_garden: 'Plan the garden' };
const keys = (rows: InboxItem[]) => rows.map((r) => r.key);
const name = (it: InboxItem) => (it.projectId ? NAMES[it.projectId] : null);

describe('the Inbox table', () => {
	const items: InboxItem[] = [
		row('wheel', { title: 'True the front wheel', due_on: '2026-03-20', duration_minutes: 60 }, 't_bike'),
		row('knives', { title: 'Sharpen the kitchen knives' }),
		row('trays', { title: 'Buy seed trays', due_on: '2026-03-12', duration_minutes: 15 }, 't_garden'),
		{ key: 'note:n', kind: 'insight', ring: 2, title: 'Two things overlap', meta: '', projectId: null },
	];

	it('lists every row, by day with the soonest first, and the ones with no day last', () => {
		expect(keys(tableRows(items, DEFAULT_SORT, name))).toEqual(['task:trays', 'task:wheel', 'task:knives', 'note:n']);
	});

	it('keeps a row with no value last when the order is turned around', () => {
		expect(keys(tableRows(items, { by: 'due', down: true }, name))).toEqual(['task:wheel', 'task:trays', 'task:knives', 'note:n']);
		expect(keys(tableRows(items, { by: 'duration', down: false }, name))).toEqual(['task:trays', 'task:wheel', 'task:knives', 'note:n']);
	});

	it('sorts by title and by project name', () => {
		expect(keys(tableRows(items, { by: 'task', down: false }, name))).toEqual(['task:trays', 'task:knives', 'task:wheel', 'note:n']);
		expect(keys(tableRows(items, { by: 'project', down: false }, name))).toEqual(['task:wheel', 'task:trays', 'task:knives', 'note:n']);
	});

	it('opens Done with the newest finished first', () => {
		const done = [row('old', { closed_at: '2026-03-02T10:00:00Z' }), row('new', { closed_at: '2026-03-09T10:00:00Z' })];
		expect(keys(tableRows(done, DONE_SORT, name))).toEqual(['task:new', 'task:old']);
	});

	it('turns the order around on a second press, and starts a new column upward', () => {
		expect(pressSort({ by: 'due', down: false }, 'due')).toEqual({ by: 'due', down: true });
		expect(pressSort({ by: 'due', down: true }, 'project')).toEqual({ by: 'project', down: false });
	});
});
