import { describe, expect, it } from 'vitest';
import type { Note, Task } from '$lib/api/client';
import type { InboxItem } from './items';
import { inSpan, itemDate, namedPlace, placeOf, spanDays, spanOf, weekStarts } from './map-range';

// Tuesday, November 24, 2026, mid-afternoon.
const NOW = new Date(2026, 10, 24, 14, 30);

const task = (over: Partial<Task>): Task => ({ id: 't1', title: 'Order the cake', notes: null, status: 'open', due_on: null, planned_at: null, project_id: null, ...over }) as Task;
const note = (over: Partial<Note>): Note => ({ key: 'n1', kind: 'clash', text: 'Two plans at once.', subjects: [], about: '', when: 'Today', action: '', action_route: '', until: '', ...over });

describe('the map range', () => {
	it('covers today, the Monday-to-Sunday week, or the month', () => {
		expect(spanOf('day', NOW)).toEqual({ from: new Date(2026, 10, 24), to: new Date(2026, 10, 25) });
		expect(spanOf('week', NOW)).toEqual({ from: new Date(2026, 10, 23), to: new Date(2026, 10, 30) });
		expect(spanOf('month', NOW)).toEqual({ from: new Date(2026, 10, 1), to: new Date(2026, 11, 1) });
		// A Sunday is the last day of its week.
		expect(spanOf('week', new Date(2026, 10, 29, 9)).from).toEqual(new Date(2026, 10, 23));
	});


	it('lists the days of a span and the Mondays of the weeks it touches', () => {
		expect(spanDays(spanOf('week', NOW))).toEqual(['2026-11-23', '2026-11-24', '2026-11-25', '2026-11-26', '2026-11-27', '2026-11-28', '2026-11-29']);
		expect(spanDays(spanOf('month', NOW))).toHaveLength(30);
		expect(weekStarts(spanOf('week', NOW))).toEqual(['2026-11-23']);
		expect(weekStarts(spanOf('month', NOW))).toEqual(['2026-10-26', '2026-11-02', '2026-11-09', '2026-11-16', '2026-11-23', '2026-11-30']);
	});
});

describe('what the map shows for a range', () => {
	it('dates a thing by its due time, its due day, or when a note stops mattering', () => {
		expect(itemDate({ task: task({ due_on: '2026-11-27', planned_at: new Date(2026, 10, 27, 18).toISOString() }) })).toEqual(new Date(2026, 10, 27, 18));
		expect(itemDate({ task: task({ due_on: '2026-11-27' }) })).toEqual(new Date(2026, 10, 27));
		expect(itemDate({ note: note({ until: new Date(2026, 10, 25).toISOString() }) })).toEqual(new Date(2026, 10, 25));
		expect(itemDate({ task: task({}) })).toBeNull();
	});

	it('keeps things for the range or before it, and things with no date', () => {
		const day = spanOf('day', NOW);
		const week = spanOf('week', NOW);
		const friday = { task: task({ due_on: '2026-11-27' }) };
		expect(inSpan(friday, day)).toBe(false);
		expect(inSpan(friday, week)).toBe(true);
		expect(inSpan({ task: task({ due_on: '2026-11-20' }) }, day)).toBe(true);
		expect(inSpan({ task: task({}) }, day)).toBe(true);
		expect(inSpan({ task: task({ due_on: '2026-12-02' }) }, week)).toBe(false);
	});

	it('finds the place of a question, a task and a note', () => {
		const question = { place: { id: 'place_studio', latitude: 10, longitude: 20 } } as unknown as InboxItem['question'];
		expect(placeOf({ question })).toEqual({ id: 'place_studio', lat: 10, lng: 20 });
		expect(placeOf({ task: task({ place_id: 'place_bakery' }) })).toEqual({ id: 'place_bakery', lat: null, lng: null });
		expect(placeOf({ task: task({ person_id: 'person_nick', also_about: [{ kind: 'place', id: 'place_market' }] }) })?.id).toBe('place_market');
		expect(placeOf({ note: note({ subjects: ['/project/th1', '/place/place_library'] }) })?.id).toBe('place_library');
		expect(placeOf({ task: task({ project_id: 'th1' }) })).toBeNull();
	});
});

describe('a calendar entry\'s place', () => {
	const places = [{ name: 'Gym' }, { name: 'Gymnastics Center' }, { name: 'Ab' }, { name: 'Park' }, { name: 'Café Rosa' }];
	it('takes the longest of your place names that the location holds', () => {
		expect(namedPlace('Gymnastics Center, north door', places)?.name).toBe('Gymnastics Center');
		expect(namedPlace('The gym on Oak Street', places)?.name).toBe('Gym');
		expect(namedPlace('Lab meeting', places)).toBeNull();
	});
	it('matches a name only as whole words', () => {
		expect(namedPlace('City Parking, level 2', places)).toBeNull();
		expect(namedPlace('Gymnastics tryouts', places)).toBeNull();
		expect(namedPlace('Picnic at the park', places)?.name).toBe('Park');
		expect(namedPlace('Coffee at café rosa', places)?.name).toBe('Café Rosa');
	});
});
