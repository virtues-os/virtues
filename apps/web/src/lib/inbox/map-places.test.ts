import { describe, expect, it } from 'vitest';
import type { SkyMoment } from '$lib/api/client';
import { awayHours, boxAround, dayNote, fanAround, hourBars, nearBox, placeRadius, rangeLegs, rangePlaces, sameBox } from './map-places';
import { FRAME, plainFit } from './route';

// An invented week in an invented town.
const m = (id: string, kind: SkyMoment['kind'], from: number, to: number, label: string, place_id: string | null, planned = false): SkyMoment => ({
	id,
	kind,
	start_hour: from,
	end_hour: to,
	label,
	place_id,
	planned,
	url: null,
	links: [],
	novelty: null,
});

const monday = {
	moments: [
		m('s0', 'sleep', -2, 7, 'Asleep', null),
		m('v1', 'stay', -2, 8.5, 'Home', 'home'),
		m('v2', 'stay', 9, 17.5, 'Studio North', 'studio'),
		m('w1', 'workout', 18, 19, 'Run, 5.2 km, Riverside Park', 'park'),
		m('v3', 'stay', 19.5, 26, 'Home', 'home'),
	],
};
const tuesday = {
	moments: [
		m('v4', 'stay', 0, 8.5, 'Home', 'home'),
		m('v5', 'stay', 9, 13, 'Studio North', 'studio'),
		m('v6', 'stay', 13, 14, 'Corner Bakery', 'bakery'),
		m('e1', 'event', 19, 20, 'Measure the bedroom', null, true),
	],
};

describe('a week on the map', () => {
	it('sums the hours at each place, most first, and names it by its longest stay', () => {
		const places = rangePlaces([monday, tuesday]);
		expect(places.map((p) => [p.id, p.name, p.hours])).toEqual([
			['home', 'Home', 8.5 + 4.5 + 8.5],
			['studio', 'Studio North', 8.5 + 4],
			['bakery', 'Corner Bakery', 1],
			['park', 'Run, 5.2 km, Riverside Park', 1],
		]);
	});

	it('counts the trips between places, either way, across days', () => {
		const legs = rangeLegs([monday, tuesday]);
		const of = (a: string, b: string) => legs.find((l) => (l.a === a && l.b === b) || (l.a === b && l.b === a))?.times;
		expect(of('home', 'studio')).toBe(2);
		expect(of('studio', 'park')).toBe(1);
		expect(of('park', 'home')).toBe(1);
		expect(of('studio', 'bakery')).toBe(1);
		// Monday night at home runs into Tuesday morning at home: no trip.
		expect(legs.reduce((n, l) => n + l.times, 0)).toBe(5);
	});

	it('draws a day as bars by hour, clipped to the day, with no sleep', () => {
		const bars = hourBars(monday);
		expect(bars.map((b) => [b.key, b.from, b.to])).toEqual([
			['v1', 0, 8.5],
			['v2', 9, 17.5],
			['w1', 18, 19],
			['v3', 19.5, 24],
		]);
		expect(hourBars(tuesday).at(-1)).toMatchObject({ key: 'e1', planned: true });
	});

	it('notes the place that took most of a day, past the usual one', () => {
		expect(dayNote(monday, 'home')).toBe('Studio North');
		expect(dayNote(monday, 'studio')).toBe('Home');
		const ahead = { moments: [m('e2', 'event', 10, 11, 'Movers arrive', null, true)] };
		expect(dayNote(ahead, 'home')).toBe('Movers arrive');
		expect(dayNote({ moments: [] }, null)).toBe('');
	});

	it('counts the hours away from home, lived and planned', () => {
		expect(awayHours(monday, 'home')).toEqual({ lived: 8.5 + 1, planned: 0 });
		expect(awayHours(tuesday, 'home')).toEqual({ lived: 5, planned: 1 });
		expect(awayHours(tuesday, null).lived).toBe(8.5 + 5);
	});

	it('grows a place circle with its hours', () => {
		expect(placeRadius(0, 'week')).toBe(5);
		expect(placeRadius(16, 'week')).toBe(11);
		expect(placeRadius(100, 'month')).toBeCloseTo(15.5);
	});
});

describe('map geometry', () => {
	it('fans pins away from the middle of the map', () => {
		const [one] = fanAround({ x: 200, y: 100 }, 1, { x: 100, y: 100 });
		expect(one.x).toBeCloseTo(226);
		expect(one.y).toBeCloseTo(100);
		const three = fanAround({ x: 100, y: 100 }, 3, { x: 100, y: 100 });
		// At the middle, they fan out above the place.
		expect(three[1].y).toBeCloseTo(74);
		expect(three[0].x).toBeLessThan(three[2].x);
	});

	it('takes the ground around points and a box', () => {
		expect(boxAround([])).toBeNull();
		expect(boxAround([{ lat: 1, lng: 2 }, { lat: 3, lng: 0 }])).toEqual({ lat0: 1, lat1: 3, lng0: 0, lng1: 2 });
		expect(boxAround([{ lat: 1, lng: 2 }], { lat0: 0, lat1: 0.5, lng0: 2, lng1: 4 })).toEqual({ lat0: 0, lat1: 1, lng0: 2, lng1: 4 });
	});

	it('keeps a point near a box, by kilometres', () => {
		const box = { lat0: 0, lat1: 0.01, lng0: 0, lng1: 0.01 };
		expect(nearBox(box, { lat: 0.005, lng: 0.005 }, 5)).toBe(true);
		expect(nearBox(box, { lat: 0.05, lng: 0.005 }, 5)).toBe(true);
		expect(nearBox(box, { lat: 0.1, lng: 0.005 }, 5)).toBe(false);
	});

	it('knows a box built again from the same ground', () => {
		const box = { lat0: 0, lat1: 1, lng0: 2, lng1: 3 };
		expect(sameBox(box, { ...box })).toBe(true);
		expect(sameBox(box, { ...box, lat1: 1.5 })).toBe(false);
		expect(sameBox(null, null)).toBe(true);
		expect(sameBox(box, null)).toBe(false);
	});

	it('fits the ground the right way round in a drawing smaller than the frame', () => {
		const box = { lat0: 0, lat1: 0.01, lng0: 0, lng1: 0.01 };
		const project = plainFit(box, { w: 200, h: 160 });
		const [west] = project(0.005, 0);
		const [east] = project(0.005, 0.01);
		const [, north] = project(0.01, 0.005);
		const [, south] = project(0, 0.005);
		expect(east).toBeGreaterThan(west);
		expect(south).toBeGreaterThan(north);
		for (const x of [west, east]) expect(x).toBeGreaterThanOrEqual(0);
		for (const x of [west, east]) expect(x).toBeLessThanOrEqual(200);
		for (const y of [north, south]) expect(y).toBeLessThanOrEqual(160);
		expect(FRAME.x * 2).toBeGreaterThan(200);
	});
});
