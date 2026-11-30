import { describe, expect, it } from 'vitest';
import type { TaskReminder } from '$lib/api/client';
import { backLabel, readReminder, remindChoices, remindDay, remindLabel, remindPhrase, reminderState } from './reminders';

// An invented clock: a Thursday, half past one in the afternoon.
const NOW = new Date(2026, 2, 12, 13, 30);
const at = (day: number, hour: number, minute = 0) => new Date(2026, 2, day, hour, minute);
const reminder = (when: Date, asked: Date, id = 'r'): TaskReminder => ({ id, remind_at: when.toISOString(), created_at: asked.toISOString() });
const task = (reminders: TaskReminder[], due: { on?: string; at?: Date } = {}) => ({
	reminders,
	due_on: due.on ?? null,
	planned_at: due.at ? due.at.toISOString() : null,
});

describe('reminderState', () => {
	it('leaves a task with no reminders in the Inbox', () => {
		expect(reminderState(task([]), NOW)).toEqual({ hiddenUntil: null, cameBackAt: null, cameBackFrom: null, upcoming: [] });
	});

	it('keeps a task out until its reminder, then brings it back', () => {
		const one = task([reminder(at(12, 15), at(12, 13))]);
		expect(reminderState(one, NOW).hiddenUntil).toEqual(at(12, 15));
		const later = reminderState(one, at(12, 15, 1));
		expect(later.hiddenUntil).toBeNull();
		expect(later.cameBackAt).toEqual(at(12, 15));
		expect(later.cameBackFrom).toEqual(at(12, 13));
	});

	it('brings a task back at each of two reminders asked for together', () => {
		const two = task([reminder(at(12, 15), at(12, 13), 'a'), reminder(at(13, 8), at(12, 13), 'b')]);
		expect(reminderState(two, NOW).hiddenUntil).toEqual(at(12, 15));
		// Between the two it is in the Inbox, with one still to come.
		const between = reminderState(two, at(12, 16));
		expect(between.hiddenUntil).toBeNull();
		expect(between.upcoming.map((r) => r.id)).toEqual(['b']);
		expect(reminderState(two, at(13, 9)).cameBackAt).toEqual(at(13, 8));
	});

	it('puts a task off again when you ask after it came back', () => {
		const again = task([reminder(at(12, 10), at(12, 9), 'a'), reminder(at(12, 17), at(12, 13), 'b')]);
		expect(reminderState(again, NOW).hiddenUntil).toEqual(at(12, 17));
	});

	it('lets a planned time win over a later reminder', () => {
		// Planned before the reminder, and not yet come when you asked.
		const due = task([reminder(at(16, 8), at(12, 13))], { at: at(13, 9) });
		expect(reminderState(due, NOW).hiddenUntil).toEqual(at(13, 9));
		expect(reminderState(due, at(13, 10)).hiddenUntil).toBeNull();
	});

	it('still puts off a task that was already due when you asked', () => {
		const today = task([reminder(at(12, 15), at(12, 13))], { on: '2026-03-12' });
		expect(reminderState(today, NOW).hiddenUntil).toEqual(at(12, 15));
	});
});

describe('the reminder menu', () => {
	it('offers an hour from now, this evening, tomorrow morning and Monday morning', () => {
		expect(remindChoices(NOW).map((c) => [c.name, c.when, c.at])).toEqual([
			['In an hour', at(12, 14, 30), '2:30 PM'],
			['This evening', at(12, 18), '6:00 PM'],
			['Tomorrow', at(13, 8), '8:00 AM'],
			['Next week', at(16, 8), 'Mon 8:00 AM'],
		]);
	});

	it('leaves out this evening once the evening is near', () => {
		expect(remindChoices(at(12, 17, 30)).map((c) => c.name)).toEqual(['In an hour', 'Tomorrow', 'Next week']);
	});

	it('names Monday when it is three days off or less, and Sunday for tomorrow on a Saturday', () => {
		expect(remindChoices(at(13, 15, 10)).map((c) => [c.name, c.at])).toEqual([
			['In an hour', '4:10 PM'],
			['This evening', '6:00 PM'],
			['Tomorrow', '8:00 AM'],
			['Monday', '8:00 AM'],
		]);
		expect(remindChoices(at(14, 10)).map((c) => c.name)).toEqual(['In an hour', 'This evening', 'Sunday', 'Monday']);
	});

	it('says the day alone beside a time, and where a task came back from', () => {
		expect(remindDay(at(12, 18), NOW)).toBe('Today');
		expect(remindDay(at(13, 8), NOW)).toBe('Tomorrow');
		expect(remindDay(at(16, 8), NOW)).toBe('Monday');
		expect(backLabel(at(12, 9), NOW)).toBe('Back from earlier');
		expect(backLabel(at(11, 9), NOW)).toBe('Back from yesterday');
		expect(backLabel(at(10, 9), NOW)).toBe('Back from Tuesday');
	});

	it('goes to the next Monday when today is Monday', () => {
		expect(remindChoices(at(16, 9)).at(-1)?.when).toEqual(at(23, 8));
	});

	it('says when in a sentence and in a row', () => {
		expect(remindPhrase(at(12, 15), NOW)).toBe('at 3:00 PM');
		expect(remindPhrase(at(13, 8), NOW)).toBe('tomorrow at 8:00 AM');
		expect(remindPhrase(at(16, 8), NOW)).toBe('Monday at 8:00 AM');
		expect(remindLabel(at(12, 15), NOW)).toBe('3:00 PM');
		expect(remindLabel(at(13, 8), NOW)).toBe('Tomorrow 8:00 AM');
		expect(remindLabel(at(16, 8), NOW)).toBe('Mon 8:00 AM');
	});
});

describe('readReminder', () => {
	it('reads a typed day or time as a moment still to come', () => {
		expect(readReminder('tomorrow', NOW)).toEqual(at(13, 8));
		expect(readReminder('5pm', NOW)).toEqual(at(12, 17));
		expect(readReminder('tomorrow 9am', NOW)).toEqual(at(13, 9));
	});

	it('reads the short forms of am and pm', () => {
		expect(readReminder('7:00p tomorrow', NOW)).toEqual(at(13, 19));
		expect(readReminder('7p tomorrow', NOW)).toEqual(at(13, 19));
		expect(readReminder('7p', NOW)).toEqual(at(12, 19));
		expect(readReminder('9 a.m. fri', NOW)).toEqual(at(13, 9));
	});

	it('reads nothing from words that are not a time', () => {
		expect(readReminder('soonish', NOW)).toBeNull();
		expect(readReminder('', NOW)).toBeNull();
	});
});
