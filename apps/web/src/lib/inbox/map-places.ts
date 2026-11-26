/**
 * A week or a month on the map, as plain functions so it can be tested
 * without a page. Your server reads these ranges a week at a time
 * (`getSkyWeek`): each day's stays, calendar entries and workouts, by hour,
 * with the place each was at. The day's own path is not in that read, so a
 * week is drawn from its places: a circle at each, sized by the hours spent
 * there, and a straight leg between places you went from one to the next.
 *
 * Also here: the bars of a day in the week's foot, the hours each day of a
 * month spent away from home, and where the pins for things at one place
 * sit around it.
 */
import type { SkyDay, SkyMoment } from '$lib/api/client';
import type { GeoBox } from './route';

/** A part of a day that says where you were or planned to be. */
function placed(m: SkyMoment): boolean {
	if (m.kind === 'sleep') return false;
	return m.kind === 'stay' || m.planned || m.place_id !== null;
}

const clip = (h: number) => Math.min(24, Math.max(0, h));
const span = (m: SkyMoment) => Math.max(0, clip(m.end_hour) - clip(m.start_hour));

/** A place over the range: its name, and the hours you were there and planned to be there. */
export interface RangePlace {
	id: string;
	name: string;
	hours: number;
	planned: number;
}

/**
 * The places of a range's days, most hours first. A place's name is the
 * label of its longest stay. Only parts of a day with a place count.
 */
export function rangePlaces(days: Pick<SkyDay, 'moments'>[]): RangePlace[] {
	const by = new Map<string, RangePlace & { longest: number }>();
	for (const d of days) {
		for (const m of d.moments) {
			if (!m.place_id || m.kind === 'sleep') continue;
			const h = span(m);
			const p = by.get(m.place_id) ?? { id: m.place_id, name: m.label, hours: 0, planned: 0, longest: -1 };
			if (m.planned) p.planned += h;
			else p.hours += h;
			if (m.kind === 'stay' && h > p.longest) {
				p.longest = h;
				p.name = m.label;
			}
			by.set(m.place_id, p);
		}
	}
	return [...by.values()]
		.map((p) => ({ id: p.id, name: p.name, hours: p.hours, planned: p.planned }))
		.sort((a, b) => b.hours + b.planned - (a.hours + a.planned) || a.name.localeCompare(b.name));
}

/** A trip between two places, and how many times the range made it. */
export interface Leg {
	a: string;
	b: string;
	times: number;
	/** Every trip on it is still ahead. */
	planned: boolean;
}

/**
 * The legs of a range: each time one part of a day at a place is followed by
 * one at another place, in time order, across the range's days. A leg and
 * its way back are one leg.
 */
export function rangeLegs(days: Pick<SkyDay, 'moments'>[]): Leg[] {
	const by = new Map<string, Leg>();
	let last: { id: string; planned: boolean } | null = null;
	for (const d of days) {
		const order = d.moments.filter((m) => m.place_id && m.kind !== 'sleep').sort((x, y) => x.start_hour - y.start_hour);
		for (const m of order) {
			const id = m.place_id as string;
			if (last && last.id !== id) {
				const [a, b] = last.id < id ? [last.id, id] : [id, last.id];
				const key = `${a}|${b}`;
				const leg = by.get(key) ?? { a, b, times: 0, planned: true };
				leg.times += 1;
				leg.planned = leg.planned && m.planned;
				by.set(key, leg);
			}
			last = { id, planned: m.planned };
		}
	}
	return [...by.values()];
}

/** A bar in a day of the week's foot, in hours from local midnight. */
export interface HourBar {
	key: string;
	label: string;
	from: number;
	to: number;
	planned: boolean;
}

/** The bars of one day in a week: where you were, and the calendar entries still ahead. */
export function hourBars(day: Pick<SkyDay, 'moments'>): HourBar[] {
	return day.moments
		.filter((m) => placed(m) && span(m) > 0)
		.map((m) => ({ key: m.id, label: m.label, from: clip(m.start_hour), to: clip(m.end_hour), planned: m.planned }))
		.sort((a, b) => a.from - b.from);
}

/**
 * A few words under a day of the week: the place that took the most of the
 * day, leaving out `usual` (the place that takes most of the week, which
 * says nothing new on any one day). A day still ahead names its first
 * calendar entry. Empty when nothing stands out.
 */
export function dayNote(day: Pick<SkyDay, 'moments'>, usual: string | null): string {
	const lived = day.moments.filter((m) => m.place_id && !m.planned && m.kind !== 'sleep' && m.place_id !== usual);
	if (lived.length > 0) {
		const hours = new Map<string, { label: string; h: number }>();
		for (const m of lived) {
			const p = hours.get(m.place_id as string) ?? { label: m.label, h: 0 };
			p.h += span(m);
			hours.set(m.place_id as string, p);
		}
		return [...hours.values()].sort((a, b) => b.h - a.h)[0].label;
	}
	const ahead = day.moments.filter((m) => m.planned).sort((a, b) => a.start_hour - b.start_hour);
	return ahead[0]?.label ?? '';
}

/**
 * The hours of a day spent at places other than home: recorded hours for a
 * day so far, and the calendar's planned hours for what is still ahead.
 * With no home known, every hour at a place counts.
 */
export function awayHours(day: Pick<SkyDay, 'moments'>, home: string | null): { lived: number; planned: number } {
	let lived = 0;
	let planned = 0;
	for (const m of day.moments) {
		if (m.kind === 'sleep' || !placed(m)) continue;
		if (home && m.place_id === home) continue;
		if (m.planned) planned += span(m);
		else if (m.place_id) lived += span(m);
	}
	return { lived, planned };
}

/** The radius of a place's circle on the map, by the hours spent there. */
export function placeRadius(hours: number, range: 'week' | 'month'): number {
	return 5 + Math.sqrt(Math.max(0, hours)) * (range === 'week' ? 1.5 : 1.05);
}

/**
 * Where the pins for `n` things at one place sit: on a ring around it, fanned
 * out from the side that faces away from the middle of the map, so they
 * spread into open ground.
 */
export function fanAround(at: { x: number; y: number }, n: number, middle: { x: number; y: number }, ring = 26, step = 44): { x: number; y: number }[] {
	const dx = at.x - middle.x;
	const dy = at.y - middle.y;
	const out = Math.hypot(dx, dy) > 1 ? Math.atan2(dy, dx) : -Math.PI / 2;
	return Array.from({ length: n }, (_, k) => {
		const a = out + (((k - (n - 1) / 2) * step) * Math.PI) / 180;
		return { x: at.x + Math.cos(a) * ring, y: at.y + Math.sin(a) * ring };
	});
}

/** The ground that holds every one of these points and the box given, or null when there is nothing. */
export function boxAround(geo: { lat: number; lng: number }[], also: GeoBox | null = null): GeoBox | null {
	if (geo.length === 0) return also;
	const lats = geo.map((g) => g.lat);
	const lngs = geo.map((g) => g.lng);
	if (also) {
		lats.push(also.lat0, also.lat1);
		lngs.push(also.lng0, also.lng1);
	}
	return { lat0: Math.min(...lats), lat1: Math.max(...lats), lng0: Math.min(...lngs), lng1: Math.max(...lngs) };
}

/** Two boxes with the same numbers, so a box built again from the same ground does not move the map. */
export function sameBox(a: GeoBox | null, b: GeoBox | null): boolean {
	if (!a || !b) return a === b;
	return a.lat0 === b.lat0 && a.lat1 === b.lat1 && a.lng0 === b.lng0 && a.lng1 === b.lng1;
}

/**
 * Whether a point lies within `km` of a box, for keeping a day's map on the
 * day's own ground: a pin for a place in another city would zoom the day
 * out until its route is a dot.
 */
export function nearBox(box: GeoBox, g: { lat: number; lng: number }, km: number): boolean {
	const lat = Math.min(box.lat1, Math.max(box.lat0, g.lat));
	const lng = Math.min(box.lng1, Math.max(box.lng0, g.lng));
	const dy = (g.lat - lat) * 111.32;
	const dx = (g.lng - lng) * 111.32 * Math.cos((g.lat * Math.PI) / 180);
	return Math.hypot(dx, dy) <= km;
}
