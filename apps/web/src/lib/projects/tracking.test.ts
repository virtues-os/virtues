import { describe, expect, it } from 'vitest';
import type { Task } from '$lib/api/client';
import { burnup, weeksDone } from './tracking';

function task(over: Partial<Task>): Task {
	return {
		id: over.id ?? 'task_a',
		title: 'Order more flex track',
		notes: null,
		status: 'open',
		due_on: null,
		planned_at: null,
		project_id: 'nb_trains',
		origin: 'owner',
		source_url: null,
		sort_order: 0,
		closed_at: null,
		created_at: '2027-02-03T09:00:00',
		updated_at: '2027-02-03T09:00:00',
		...over,
	};
}

describe('burnup', () => {
	it('counts open and done tasks, and leaves out the ones put away', () => {
		const open = [task({ id: 'a' }), task({ id: 'b' })];
		const closed = [
			task({ id: 'c', status: 'done', closed_at: '2027-02-10T12:00:00' }),
			task({ id: 'd', status: 'dismissed', closed_at: '2027-02-11T12:00:00' }),
			task({ id: 'e', status: 'done', closed_at: '2027-02-06T12:00:00' }),
		];
		const b = burnup(open, closed, { on: '2027-03-03', span: 'day' }, '2027-02-05T08:00:00');
		expect(b.total).toBe(4);
		expect(b.done).toBe(2);
		expect(b.steps.map((s) => s.done)).toEqual([1, 2]);
		expect(b.steps[0].at.getDate()).toBe(6);
		// The first task is older than the project, so the line starts with it.
		expect(b.start.getDate()).toBe(3);
		expect(b.end.getDate()).toBe(3);
		expect(b.end.getMonth()).toBe(2);
	});

	it('ends a month target on the last day of the month', () => {
		const b = burnup([], [], { on: '2027-02-01', span: 'month' }, '2027-01-10T08:00:00');
		expect([b.end.getMonth(), b.end.getDate()]).toEqual([1, 28]);
	});
});

describe('weeksDone', () => {
	it('puts each finish in its week, Monday first, with this week last', () => {
		// Wednesday, February 17, 2027.
		const now = new Date(2027, 1, 17, 10);
		const closed = [
			task({ id: 'a', status: 'done', closed_at: '2027-02-15T08:00:00' }),
			task({ id: 'b', status: 'done', closed_at: '2027-02-14T20:00:00' }),
			task({ id: 'c', status: 'done', closed_at: '2027-02-09T20:00:00' }),
			task({ id: 'd', status: 'dismissed', closed_at: '2027-02-16T20:00:00' }),
		];
		const weeks = weeksDone(closed, 3, now);
		expect(weeks.map((w) => w.start.getDate())).toEqual([1, 8, 15]);
		expect(weeks.map((w) => w.done)).toEqual([0, 2, 1]);
		expect(weeks.map((w) => w.current)).toEqual([false, false, true]);
	});
});
