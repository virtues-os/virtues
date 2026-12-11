import { describe, expect, it } from 'vitest';
import { leftOn, QUIET_DAYS, suggestionEnded, timesBack } from './reason-ends';

// An invented clock: a Thursday, early afternoon.
const NOW = new Date(2026, 2, 12, 13, 30);
const task = (over: { due_on?: string | null; planned_at?: string | null; updated_at?: string; recur_every?: number; recur_unit?: 'day' | 'week' }) => ({
	due_on: null,
	planned_at: null,
	updated_at: '2026-02-01T15:00:00',
	...over,
});

describe('when a task leaves Now on its own', () => {
	it('leaves a week after its day, and says the day it left', () => {
		expect(QUIET_DAYS).toBe(7);
		expect(leftOn(task({ due_on: '2026-03-06' }), null, NOW)).toBeNull();
		expect(leftOn(task({ due_on: '2026-03-05' }), null, NOW)).toBe('2026-03-12');
		expect(leftOn(task({ due_on: '2026-03-01' }), null, NOW)).toBe('2026-03-08');
	});

	it('counts from the day a Later time brought it back, or the day it last changed', () => {
		expect(leftOn(task({ due_on: '2026-02-20' }), new Date(2026, 2, 9, 8, 0), NOW)).toBeNull();
		expect(leftOn(task({ due_on: '2026-02-20', updated_at: '2026-03-10T09:00:00' }), null, NOW)).toBeNull();
		expect(leftOn(task({ planned_at: '2026-03-03T16:00:00' }), null, NOW)).toBe('2026-03-10');
	});

	it('counts a task with no day from the day it last changed', () => {
		expect(leftOn(task({ updated_at: '2026-03-05T09:00:00' }), null, NOW)).toBe('2026-03-12');
		expect(leftOn(task({ updated_at: '2026-03-09T09:00:00' }), null, NOW)).toBeNull();
	});

	it('never takes a task that repeats', () => {
		expect(leftOn(task({ due_on: '2026-02-01', recur_every: 1, recur_unit: 'week' }), null, NOW)).toBeNull();
	});
});

describe('how many times a task has come back', () => {
	it('counts the Later times that have passed, and none still to come', () => {
		const reminders = [
			{ id: 'a', remind_at: '2026-03-08T09:00:00', created_at: '2026-03-07T09:00:00' },
			{ id: 'b', remind_at: '2026-03-11T09:00:00', created_at: '2026-03-09T09:00:00' },
			{ id: 'c', remind_at: '2026-03-14T09:00:00', created_at: '2026-03-12T09:00:00' },
		];
		expect(timesBack({ reminders }, NOW)).toBe(2);
		expect(timesBack({}, NOW)).toBe(0);
	});
});

describe('when a suggestion you did not take leaves', () => {
	const made = (created_at: string, until: string | null = null, kind: 'task' | 'who' | 'description' = 'task') => ({ kind, until, created_at });

	it('leaves three days after it was made', () => {
		expect(suggestionEnded(made('2026-03-10T09:00:00'), NOW)).toBe(false);
		expect(suggestionEnded(made('2026-03-09T13:00:00'), NOW)).toBe(true);
	});

	it('leaves when its own date passes', () => {
		expect(suggestionEnded(made('2026-03-12T09:00:00', '2026-03-12T12:00:00'), NOW)).toBe(true);
		expect(suggestionEnded(made('2026-03-12T09:00:00', '2026-03-13T12:00:00'), NOW)).toBe(false);
	});

	it('keeps a question until you answer it', () => {
		expect(suggestionEnded(made('2026-02-01T09:00:00', null, 'who'), NOW)).toBe(false);
	});
});
