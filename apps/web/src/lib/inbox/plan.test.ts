import { describe, expect, it } from 'vitest';
import type { Task } from '$lib/api/client';
import { wallClock, type Block } from './calendar';
import type { InboxItem } from './items';
import { freeSlot, proposePlan, zonedAt } from './plan';

const task = (key: string, title: string, minutes: number | null, extra: Partial<Task> = {}): InboxItem =>
	({ key, kind: 'task', title, projectId: null, task: { id: key, title, duration_minutes: minutes, due_on: '2026-11-24', planned_at: null, ...extra } as Task }) as unknown as InboxItem;
const ev = (day: string, start: number, end: number, title = 'Meeting'): Block => ({ key: `${day}|${title}|${start}`, day, start, end, title, projectId: null, url: '/x' });

describe('freeSlot', () => {
	it('finds the first quarter hour that fits between 9 AM and 6 PM', () => {
		expect(freeSlot([{ start: 9, end: 10.1 }], 1, 0)).toBe(10.25);
		expect(freeSlot([], 0.5, 13.1)).toBe(13.25);
	});
	it('places from the end of the day when asked', () => {
		expect(freeSlot([{ start: 17, end: 18 }], 1, 0, true)).toBe(16);
	});
	it('says when nothing fits', () => {
		expect(freeSlot([{ start: 9, end: 18 }], 0.5, 0)).toBeNull();
		expect(freeSlot([], 1, 17.5)).toBeNull();
	});
});

describe('proposePlan', () => {
	const days = ['2026-11-23', '2026-11-24', '2026-11-25'];
	it('fits tasks with a day around the calendar, from today on', () => {
		const a = task('a', 'Call the dentist', 30);
		const b = task('b', 'Old errand', 30, { due_on: '2026-11-23' });
		const plan = proposePlan('week', {
			days,
			today: '2026-11-24',
			nowHour: 8,
			timed: (d) => (d === '2026-11-24' ? [ev(d, 9, 10)] : []),
			allDay: (d) => (d === '2026-11-24' ? [a] : d === '2026-11-23' ? [b] : []),
		});
		expect(plan.moves.map((m) => [m.key, m.day, m.start, m.end])).toEqual([['a', '2026-11-24', 10, 10.5]]);
		expect(plan.left).toEqual([]);
	});
	it('starts today from now, and names what did not fit', () => {
		const a = task('a', 'Write the toast', 120);
		const plan = proposePlan('today', { days, today: '2026-11-24', nowHour: 16.5, timed: () => [], allDay: () => [a] });
		expect(plan.moves).toEqual([]);
		expect(plan.left.map((it) => it.key)).toEqual(['a']);
		expect(plan.note).toContain('Write the toast');
	});
	it('moves an evening task into the day', () => {
		const a = task('a', 'Sort the boxes', 60);
		const late: Block = { key: 'a', day: '2026-11-24', start: 19, end: 20, title: 'Sort the boxes', item: a, projectId: null };
		const plan = proposePlan('evenings', { days, today: '2026-11-24', nowHour: 8, timed: (d) => (d === '2026-11-24' ? [late] : []), allDay: () => [] });
		expect(plan.moves.map((m) => [m.day, m.start, m.from])).toEqual([['2026-11-24', 9, { day: '2026-11-24', start: 19 }]]);
	});
	it('says so when there is nothing to do', () => {
		const plan = proposePlan('evenings', { days, today: '2026-11-24', nowHour: 8, timed: () => [], allDay: () => [] });
		expect(plan.moves).toEqual([]);
		expect(plan.note).toBe('Nothing is planned after 6:00 PM.');
	});
});

describe('zonedAt', () => {
	it('reads back as the same day and hour in the zone', () => {
		for (const zone of ['America/Chicago', 'Asia/Tokyo', 'Europe/Lisbon']) {
			const at = zonedAt('2026-11-24', 10.25, zone);
			expect(wallClock(at, zone)).toEqual({ day: '2026-11-24', hour: 10.25 });
		}
	});
});
