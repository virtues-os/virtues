import { describe, expect, it } from 'vitest';
import type { Task } from '$lib/api/client';
import { periodsDone, taskEvents, toward } from './tracking';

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

describe('taskEvents', () => {
	it('counts open and done tasks, and leaves out the ones put away', () => {
		const open = [task({ id: 'a' }), task({ id: 'b' })];
		const closed = [
			task({ id: 'c', status: 'done', closed_at: '2027-02-10T12:00:00' }),
			task({ id: 'd', status: 'dismissed', closed_at: '2027-02-11T12:00:00' }),
			task({ id: 'e', status: 'done', closed_at: '2027-02-06T12:00:00' }),
		];
		const t = taskEvents(open, closed, '2027-02-05T08:00:00');
		expect(t.total).toBe(4);
		expect(t.events.map((e) => e.getDate())).toEqual([6, 10]);
		// The first task is older than the project, so the line starts with it.
		expect(t.start.getDate()).toBe(3);
	});
});

describe('toward', () => {
	it('steps up once for each thing done, in order of time', () => {
		const t = toward([new Date(2027, 1, 10), new Date(2027, 1, 6)], new Date(2027, 1, 3), new Date(2027, 2, 3), 4);
		expect(t.done).toBe(2);
		expect(t.steps.map((s) => [s.at.getDate(), s.done])).toEqual([
			[6, 1],
			[10, 2],
		]);
	});
});

describe('periodsDone', () => {
	// Wednesday, February 17, 2027.
	const now = new Date(2027, 1, 17, 10);

	it('puts each thing done in its week, Monday first, with this week last', () => {
		const events = [new Date(2027, 1, 15, 8), new Date(2027, 1, 14, 20), new Date(2027, 1, 9, 20)];
		const weeks = periodsDone(events, 'week', 3, now);
		expect(weeks.map((w) => w.start.getDate())).toEqual([1, 8, 15]);
		expect(weeks.map((w) => w.done)).toEqual([0, 2, 1]);
		expect(weeks.map((w) => w.current)).toEqual([false, false, true]);
	});

	it('counts by month and by day too', () => {
		const events = [new Date(2027, 1, 16, 8), new Date(2027, 0, 30, 8), new Date(2027, 1, 17, 9)];
		expect(periodsDone(events, 'month', 2, now).map((m) => [m.start.getMonth(), m.done])).toEqual([
			[0, 1],
			[1, 2],
		]);
		expect(periodsDone(events, 'day', 2, now).map((d) => [d.start.getDate(), d.done])).toEqual([
			[16, 1],
			[17, 1],
		]);
	});
});
