/**
 * The Map view's range (a day, a week or a month) as plain functions, so
 * it can be tested without a page: where each range starts and ends, which
 * things in the Inbox fall in it, and which place a thing has. The ranges
 * and their headings are the Calendar's (lib/inbox/calendar), and a week
 * starts on the Monday your server's week reads start on (chat/sky).
 */
import { fromIsoDay, isoDay } from '$lib/tasks/due';
import { weekMonday } from '$lib/components/chat/sky';
import type { CalendarRange } from './calendar';
import type { InboxItem } from './items';

export type MapRange = CalendarRange;

/** A stretch of local days, from the start of `from` up to (not including) `to`. */
export interface Span {
	from: Date;
	to: Date;
}

const addDays = (d: Date, n: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);
const mondayOf = (d: Date) => fromIsoDay(weekMonday(isoDay(d)));

/** The days a range covers around `now`: today, the Monday-to-Sunday week holding it, or its month. */
export function spanOf(range: MapRange, now: Date): Span {
	const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
	if (range === 'day') return { from: today, to: addDays(today, 1) };
	if (range === 'week') {
		const from = mondayOf(today);
		return { from, to: addDays(from, 7) };
	}
	return { from: new Date(now.getFullYear(), now.getMonth(), 1), to: new Date(now.getFullYear(), now.getMonth() + 1, 1) };
}

/** The local days of a span, as `YYYY-MM-DD`. */
export function spanDays(span: Span): string[] {
	const out: string[] = [];
	for (let d = span.from; d < span.to; d = addDays(d, 1)) out.push(isoDay(d));
	return out;
}

/**
 * The Mondays of the weeks a span touches, as `YYYY-MM-DD`. Your server
 * reads a week at a time, so a month is read as the four to six weeks it
 * touches.
 */
export function weekStarts(span: Span): string[] {
	const out: string[] = [];
	for (let d = mondayOf(span.from); d < span.to; d = addDays(d, 7)) out.push(isoDay(d));
	return out;
}

/** When a thing is for: a task's due time or day, or the moment a note stops mattering. Null when it has no date. */
export function itemDate(it: Pick<InboxItem, 'task' | 'note'>): Date | null {
	if (it.task?.planned_at) return new Date(it.task.planned_at);
	if (it.task?.due_on) return fromIsoDay(it.task.due_on);
	if (it.note?.until) {
		const t = new Date(it.note.until);
		return Number.isNaN(t.getTime()) ? null : t;
	}
	return null;
}

/**
 * A thing belongs on the map for a span when it is for some time before the
 * span ends, or for no set time. A thing for an earlier day is still to do,
 * so it stays.
 */
export function inSpan(it: Pick<InboxItem, 'task' | 'note'>, span: Span): boolean {
	const d = itemDate(it);
	return !d || d < span.to;
}

/** The place a thing is at: its id, and where it is when the thing itself says. */
export interface ItemPlace {
	id: string;
	lat: number | null;
	lng: number | null;
}

/**
 * The place a thing has: the place a question asks about, a task's home or
 * the first place it is also about, or the first place a note names.
 */
export function placeOf(it: Pick<InboxItem, 'task' | 'note' | 'question'>): ItemPlace | null {
	if (it.question) return { id: it.question.place.id, lat: it.question.place.latitude, lng: it.question.place.longitude };
	if (it.task) {
		const id = it.task.place_id ?? it.task.also_about?.find((l) => l.kind === 'place')?.id;
		return id ? { id, lat: null, lng: null } : null;
	}
	if (it.note) {
		for (const s of it.note.subjects) {
			const m = s.match(/^\/place\/([^/?#]+)/);
			if (m) return { id: m[1], lat: null, lng: null };
		}
	}
	return null;
}

/**
 * The one of your places a calendar entry's location names: the longest
 * name it holds as whole words, so "Gymnastics Center" wins over "Gym", and
 * "City Parking" is not the place called "Park". A name shorter than three
 * letters matches nothing.
 */
export function namedPlace<T extends { name: string }>(location: string, places: T[]): T | null {
	let best: T | null = null;
	for (const p of places) {
		const name = p.name.trim();
		if (name.length < 3 || (best && name.length <= best.name.trim().length)) continue;
		const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
		if (new RegExp(`(?<![\\p{L}\\p{N}])${escaped}(?![\\p{L}\\p{N}])`, 'iu').test(location)) best = p;
	}
	return best;
}
