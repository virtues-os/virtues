// The Inbox as a calendar. Every task, event and project is invented.
import { describe, expect, it } from 'vitest';
import type { CalendarEntry, CalendarWeek, Task } from '$lib/api/client';
import { firstHour, itemDay, layoutDay, monthDays, placeTasks, rangeLabel, shiftAnchor, snapHour, projectMinutes, whenSentence, lengthWords, wallClock, weekDays, weekEvents, type Block } from './calendar';
import type { InboxItem } from './items';

const item = (over: Partial<InboxItem>): InboxItem => ({ key: 'k', kind: 'task', ring: 2, title: 'Oil the hinges', meta: '', projectId: null, ...over });
const task = (over: Partial<Task>) => ({ due_on: null, planned_at: null, ...over }) as Task;
const block = (key: string, start: number, end: number): Block => ({ key, day: '2026-11-24', start, end, title: key, projectId: null });

describe('itemDay', () => {
	it('puts a task on the day it is planned for, else its due day', () => {
		expect(itemDay(item({ task: task({ due_on: '2026-11-20' }) }))).toBe('2026-11-20');
		expect(itemDay(item({ task: task({ due_on: '2026-11-20', planned_at: new Date(2026, 10, 21, 9).toISOString() }) }))).toBe('2026-11-21');
		expect(itemDay(item({}))).toBeNull();
	});
});

describe('days', () => {
	it('starts a week on Monday', () => {
		expect(weekDays(new Date(2026, 10, 25))).toEqual(['2026-11-23', '2026-11-24', '2026-11-25', '2026-11-26', '2026-11-27', '2026-11-28', '2026-11-29']);
		expect(weekDays(new Date(2026, 10, 29))[0]).toBe('2026-11-23');
	});

	it('shows six weeks from the Monday on or before the first', () => {
		const days = monthDays(new Date(2026, 10, 1));
		expect(days).toHaveLength(42);
		expect(days[0]).toBe('2026-10-26');
		expect(monthDays(new Date(2026, 11, 1))[0]).toBe('2026-11-30');
	});

	it('moves a day, a week, or a month to its first, or to today in this month', () => {
		const now = new Date(2026, 10, 25);
		expect(shiftAnchor('day', now, 1, now).getDate()).toBe(26);
		expect(shiftAnchor('week', now, -1, now).getDate()).toBe(18);
		expect(shiftAnchor('month', now, 1, now)).toEqual(new Date(2026, 11, 1));
		expect(shiftAnchor('month', new Date(2026, 9, 1), 1, now)).toEqual(now);
	});

	it('names the range, with the year only when it is not this one', () => {
		const now = new Date(2026, 10, 25);
		expect(rangeLabel('week', now, now)).toBe('Nov 23 – 29');
		expect(rangeLabel('week', new Date(2026, 11, 2), now)).toBe('Nov 30 – Dec 6');
		expect(rangeLabel('day', new Date(2026, 10, 24), now)).toBe('Tuesday, Nov 24');
		expect(rangeLabel('day', new Date(2027, 0, 4), now)).toBe('Monday, Jan 4, 2027');
		expect(rangeLabel('month', now, now)).toBe('November 2026');
	});

	it('reads an instant as the wall clock of a zone, or of the browser with none', () => {
		const at = new Date(Date.UTC(2026, 10, 24, 23, 30));
		expect(wallClock(at, 'UTC')).toEqual({ day: '2026-11-24', hour: 23.5 });
		expect(wallClock(at, 'Asia/Tokyo')).toEqual({ day: '2026-11-25', hour: 8.5 });
		const local = new Date(2026, 10, 24, 9, 15);
		expect(wallClock(local)).toEqual({ day: '2026-11-24', hour: 9.25 });
		expect(wallClock(local, 'Not/AZone')).toEqual({ day: '2026-11-24', hour: 9.25 });
	});
});

describe('placeTasks', () => {
	it('draws a task with a time at its hours, and one with only a day in the all-day strip', () => {
		const at = new Date(2026, 10, 24, 14, 30).toISOString();
		const { timed, allDay } = placeTasks([
			item({ key: 'task:a', title: 'Call David Okafor', task: task({ due_on: '2026-11-24', planned_at: at, duration_minutes: 90 }) }),
			item({ key: 'task:b', title: 'Buy packing tape', task: task({ due_on: '2026-11-24' }) }),
			item({ key: 'task:c', title: 'Fix the hallway door', task: task({ due_on: '2026-11-25', planned_at: new Date(2026, 10, 25, 9).toISOString() }) }),
		]);
		expect(timed.get('2026-11-24')).toMatchObject([{ key: 'task:a', start: 14.5, end: 16 }]);
		expect(timed.get('2026-11-25')).toMatchObject([{ key: 'task:c', start: 9, end: 9.5 }]);
		expect(allDay.get('2026-11-24')?.map((it) => it.key)).toEqual(['task:b']);
	});

	it('places a task with a time in the zone given', () => {
		const at = new Date(Date.UTC(2026, 10, 24, 23, 0)).toISOString();
		const { timed } = placeTasks([item({ key: 'task:e', task: task({ due_on: '2026-11-24', planned_at: at }) })], 'Asia/Tokyo');
		expect(timed.get('2026-11-25')).toMatchObject([{ key: 'task:e', start: 8, end: 8.5 }]);
	});

	it('leaves out what is not a task, and a task with no day', () => {
		const { timed, allDay } = placeTasks([item({ key: 'note:x', kind: 'insight' }), item({ key: 'task:d', task: task({}) })]);
		expect(timed.size + allDay.size).toBe(0);
	});
});

describe('weekEvents', () => {
	const entry = (over: Partial<CalendarEntry>): CalendarEntry => ({ id: 'e', title: 'e', start_hour: 0, end_hour: 1, is_all_day: false, calendar_name: null, location_name: null, url: `/record/calendar_event/${over.id ?? 'e'}`, project_id: null, ...over });
	const week: CalendarWeek = {
		start: '2026-11-23',
		days: [
			{
				date: '2026-11-24',
				zone: 'UTC',
				events: [
					entry({ id: 'trip', title: 'Lake trip', is_all_day: true, start_hour: 0, end_hour: 24 }),
					entry({ id: 'e1', title: 'Lunch with Nick', start_hour: 13, end_hour: 14, project_id: 'th1' }),
					entry({ id: 'e2', title: 'Late show', start_hour: 0, end_hour: 1 }),
					entry({ id: 'e3', title: 'Pick up the bread', start_hour: 15, end_hour: 15 }),
				],
			},
		],
	};

	it('puts entries with hours on the grid and all-day ones in the strip, with their active project', () => {
		const { timed, allDay } = weekEvents(week, new Set(['th1']));
		expect(timed.get('2026-11-24')!.map((e) => [e.title, e.start, e.end, e.projectId])).toEqual([
			['Lunch with Nick', 13, 14, 'th1'],
			['Late show', 0, 1, null],
			['Pick up the bread', 15, 15, null],
		]);
		expect(allDay.get('2026-11-24')!.map((e) => [e.title, e.start, e.url])).toEqual([['Lake trip', -1, '/record/calendar_event/trip']]);
		expect(weekEvents(week, new Set()).timed.get('2026-11-24')![0].projectId).toBeNull();
	});
});

describe('layoutDay', () => {
	it('gives blocks that overlap their own lanes, and a block alone the whole column', () => {
		const laid = layoutDay([block('a', 9, 10), block('b', 9.5, 11), block('c', 10, 10.5), block('d', 14, 15)]);
		const of = (k: string) => laid.find((b) => b.key === k)!;
		expect([of('a').lane, of('b').lane, of('c').lane]).toEqual([0, 1, 0]);
		expect(of('a').lanes).toBe(2);
		expect(of('d')).toMatchObject({ lane: 0, lanes: 1 });
	});

	it('counts short blocks by the height they are drawn at', () => {
		const laid = layoutDay([block('a', 9, 9.1), block('b', 9.2, 9.3)], 0.5);
		expect(laid.every((b) => b.lanes === 2)).toBe(true);
	});

	it('opens the grid at 8 AM unless something starts sooner', () => {
		expect(firstHour([])).toBe(8);
		expect(firstHour([block('a', 6.5, 7)])).toBe(6);
	});
});

describe('projectMinutes', () => {
	const b = (key: string, start: number, end: number, projectId: string | null): Block => ({ key, day: '2026-11-24', start, end, title: key, projectId });
	it('adds timed tasks and events per project, rounded to five minutes', () => {
		const out = projectMinutes([b('a', 9, 10.5, 't1'), b('b', 14, 14.33, 't1'), b('c', 8, 9, 't2')]);
		expect(out.get('t1')).toBe(110);
		expect(out.get('t2')).toBe(60);
	});
	it('leaves out all-day tasks and things in no project', () => {
		const out = projectMinutes([b('a', -1, -1, 't1'), b('b', 9, 10, null)]);
		expect(out.size).toBe(0);
	});
});

describe('snapHour', () => {
	it('lands on the nearest quarter hour', () => {
		expect(snapHour(9.1)).toBe(9);
		expect(snapHour(9.13)).toBe(9.25);
		expect(snapHour(14.9)).toBe(15);
	});
});

describe('whenSentence', () => {
	const now = new Date(2026, 10, 25, 9);
	it('says the day, the time and how long in one sentence', () => {
		expect(whenSentence({ due_on: null, planned_at: new Date(2026, 10, 27, 10).toISOString(), duration_minutes: 60 }, now)).toBe('Planned Friday at 10:00 AM, for an hour.');
		expect(whenSentence({ due_on: '2026-11-26', planned_at: null, duration_minutes: null }, now)).toBe('Due tomorrow, no time planned.');
		expect(whenSentence({ due_on: null, planned_at: null, duration_minutes: 30 }, now)).toBe('No day yet. It takes 30 minutes.');
	});
	it('names lengths as a sentence would', () => {
		expect([lengthWords(45), lengthWords(60), lengthWords(120)]).toEqual(['45 minutes', 'an hour', '2 hours']);
	});
});
