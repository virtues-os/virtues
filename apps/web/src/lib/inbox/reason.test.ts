import { describe, expect, it } from 'vitest';
import type { Task, Waiting } from '$lib/api/client';
import { buildItems, changeItem, doneItem, waitingItem } from './items';
import { reasonOf } from './reason';

// An invented clock: a Thursday, early afternoon.
const NOW = new Date(2026, 2, 12, 13, 30);

function task(over: Partial<Task>): Task {
	return {
		id: 'task_1',
		title: 'Order a new chain',
		notes: null,
		status: 'open',
		due_on: null,
		planned_at: null,
		project_id: 'thr_bike',
		origin: 'owner',
		source_url: null,
		sort_order: 0,
		closed_at: null,
		created_at: '2026-03-10T15:00:00',
		updated_at: '2026-03-10T15:00:00',
		...over,
	};
}

const waiting = (over: Partial<Waiting>): Waiting => ({
	key: 'message:c_run:m2',
	kind: 'message',
	who: 'Maya',
	person_id: null,
	sender: '+15125550101',
	title: 'Does Sunday still work?',
	occurred_at: '2026-03-12T11:40:00',
	project_id: null,
	why: 'Here because Maya asked you something and you have not replied.',
	brought: false,
	open_url: null,
	turns: [],
	preview: null,
	ended_at: null,
	all_day: false,
	location: null,
	...over,
});

/** The reason of one task, as the Inbox would list it. */
function reason(over: Partial<Task>, showReminded = false): string {
	const [it] = buildItems({ tasks: [task(over)], notes: [], attention: [], active: new Set(['thr_bike']), showReminded, now: NOW });
	return reasonOf(it, NOW);
}

describe('the reason under a task', () => {
	it('says the time it is planned for today, and that the time has passed', () => {
		expect(reason({ planned_at: '2026-03-12T16:00:00' })).toBe('Planned 4:00 PM');
		expect(reason({ planned_at: '2026-03-12T09:00:00' })).toBe('Was planned 9:00 AM');
	});

	it('says it is due today, and leaves how often it repeats to the row', () => {
		expect(reason({ due_on: '2026-03-12' })).toBe('Due today');
		expect(reason({ due_on: '2026-03-12', recur_every: 1, recur_unit: 'day' })).toBe('Due today');
	});

	it('says a task that repeats every day is due today while it is open', () => {
		expect(reason({ due_on: '2026-03-10', recur_every: 1, recur_unit: 'day' })).toBe('Due today');
		expect(reason({ due_on: '2026-03-10', recur_every: 1, recur_unit: 'week' })).toBe('Was due Tue, Mar 10');
	});

	it('says a task left Now after a week, and that it asks after three times back', () => {
		expect(reason({ due_on: '2026-03-02', updated_at: '2026-03-01T15:00:00' })).toBe('Set aside after a week');
		const back = (day: number) => ({ id: `r${day}`, remind_at: `2026-03-${String(day).padStart(2, '0')}T09:00:00`, created_at: `2026-03-${String(day - 1).padStart(2, '0')}T09:00:00` });
		expect(reason({ reminders: [back(6), back(8), back(10)] })).toBe('Set aside three times');
	});

	it('names a day gone by by its date, never by a count of days', () => {
		expect(reason({ due_on: '2026-03-06' })).toBe('Was due Fri, Mar 6');
		expect(reason({ planned_at: '2026-03-11T16:00:00' })).toBe('Was planned Wed, Mar 11 4:00 PM');
	});

	it('names the day a task in Later waits for', () => {
		expect(reason({ due_on: '2026-03-13' })).toBe('Due tomorrow');
		expect(reason({ due_on: '2026-03-14' })).toBe('Due Saturday');
		expect(reason({ planned_at: '2026-03-14T17:00:00' })).toBe('Planned Saturday 5:00 PM');
		expect(reason({ is_triaged: true })).toBe('No day');
	});

	it('says when a task set for later comes back, and where it came back from', () => {
		const later = { id: 'r1', remind_at: '2026-03-13T08:00:00', created_at: '2026-03-12T09:00:00' };
		expect(reason({ reminders: [later] }, true)).toBe('Back tomorrow at 8:00 AM');
		const back = { id: 'r2', remind_at: '2026-03-12T08:00:00', created_at: '2026-03-11T09:00:00' };
		expect(reason({ reminders: [back] })).toBe('Back from yesterday');
	});

	it('says the day a new task with no place was added', () => {
		expect(reason({ project_id: null, is_triaged: false, created_at: '2026-03-12T08:00:00' })).toBe('Added today');
	});

	it('says the day a task was finished', () => {
		const done = doneItem(task({ status: 'done', closed_at: '2026-03-10T10:00:00' }), new Set());
		expect(reasonOf(done, NOW)).toBe('Done Tue, Mar 10');
	});
});

describe('the reason under what waits on you', () => {
	const row = (over: Partial<Waiting>) => reasonOf(waitingItem(waiting(over), new Set()), NOW);

	it('says since when a message waits on your reply', () => {
		expect(row({})).toBe('Waiting on your reply since 11:40 AM');
		expect(row({ occurred_at: '2026-03-09T09:00:00' })).toBe('Waiting on your reply since Mon, Mar 9');
	});

	it('says mail wrote back, or that you asked for it', () => {
		expect(row({ kind: 'email' })).toBe('Wrote back at 11:40 AM');
		expect(row({ kind: 'email', occurred_at: '2026-03-09T09:00:00' })).toBe('Wrote back Mon, Mar 9');
		expect(row({ kind: 'email', brought: true })).toBe('You asked your Inbox to bring this');
	});

	it('says when an invite is for', () => {
		expect(row({ kind: 'invite', occurred_at: '2026-03-14T18:00:00' })).toBe('Saturday 6:00 PM, no answer yet');
		expect(row({ kind: 'invite', occurred_at: '2026-03-14T00:00:00', all_day: true })).toBe('Saturday, no answer yet');
	});
});

describe('the reason under what your server suggests', () => {
	it('says what kind of suggestion it is', () => {
		const change = (kind: 'task' | 'who' | 'description') =>
			reasonOf(changeItem({ id: 's1', kind, project_id: null, project_name: null, sentence: 'A sentence.', evidence: [], payload: { title: 'Return the boxes' }, until: null, created_at: '2026-03-12T08:00:00' }), NOW);
		expect(change('task')).toBe('Suggested task');
		expect(change('who')).toBe('Needs your answer');
		expect(change('description')).toBe('Suggested change');
	});
});
