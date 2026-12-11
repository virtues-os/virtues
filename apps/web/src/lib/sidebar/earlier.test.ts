import { describe, expect, it } from 'vitest';
import { arrange, earlierDays, placeAll, placeNew, QUIET_MS, type PlaceContext } from './earlier';

const HOUR = 60 * 60 * 1000;
// A Wednesday morning, local time.
const NOW = new Date(2026, 2, 11, 9, 0).getTime();

const row = (url: string, hoursAgo: number) => ({ url, ts: NOW - hoursAgo * HOUR });
const ctx = (over: Partial<PlaceContext> = {}): PlaceContext => ({
	now: NOW,
	related: new Set(),
	onScreen: new Set(),
	...over,
});
const urls = (rows: { url: string }[]) => rows.map((r) => r.url);

describe('placing rows', () => {
	it('folds a row nobody opened or changed for a day into Earlier', () => {
		const rows = [row('/chat/a', 2), row('/page/b', 30), row('/chat/c', 23)];
		const { recent, earlier } = arrange(rows, placeAll(rows, ctx()), { floor: 0 });
		expect(urls(recent)).toEqual(['/chat/a', '/chat/c']);
		expect(urls(earlier)).toEqual(['/page/b']);
	});

	it('keeps a related row in Recents and puts it first', () => {
		const rows = [row('/chat/a', 2), row('/page/old', 200)];
		const placed = placeAll(rows, ctx({ related: new Set(['/page/old']) }));
		expect(urls(arrange(rows, placed, { floor: 0 }).recent)).toEqual(['/page/old', '/chat/a']);
	});

	it('counts a row on screen as opened now', () => {
		const rows = [row('/chat/a', 2), row('/page/beside', 72)];
		const placed = placeAll(rows, ctx({ onScreen: new Set(['/page/beside']) }));
		const { recent, earlier } = arrange(rows, placed, { floor: 0 });
		expect(urls(recent)).toEqual(['/page/beside', '/chat/a']);
		expect(earlier).toEqual([]);
	});

	it('keeps at least five rows, pins included, taking the newest quiet ones', () => {
		const rows = [row('/chat/a', 1), row('/chat/q1', 30), row('/chat/q2', 40), row('/chat/q3', 50), row('/chat/q4', 60)];
		const placed = placeAll(rows, ctx());
		const withPin = arrange(rows, placed, { pins: 1 });
		expect(urls(withPin.recent)).toEqual(['/chat/a', '/chat/q1', '/chat/q2', '/chat/q3']);
		expect(urls(withPin.earlier)).toEqual(['/chat/q4']);
		expect(urls(arrange(rows, placed, { pins: 6 }).recent)).toEqual(['/chat/a']);
	});

	it('does not move a placed row when it changes again', () => {
		const rows = [row('/chat/a', 1), row('/chat/b', 3)];
		const placed = placeAll(rows, ctx());
		// A reply lands in b: its time moves, its place does not.
		const later = [row('/chat/a', 1), { url: '/chat/b', ts: NOW }];
		expect(urls(arrange(later, placed).recent)).toEqual(['/chat/a', '/chat/b']);
	});

	it('places a new row at its own time and leaves the others', () => {
		const rows = [row('/chat/a', 1), row('/page/q', 48)];
		const placed = placeAll(rows, ctx());
		const more = [...rows, { url: '/chat/new', ts: NOW }];
		const next = placeNew(more, placed, ctx());
		expect(next).not.toBe(placed);
		expect(next.get('/page/q')).toBe(placed.get('/page/q'));
		expect(urls(arrange(more, next, { floor: 0 }).recent)).toEqual(['/chat/new', '/chat/a']);
		expect(placeNew(more, next, ctx())).toBe(next);
	});

	it('treats a row with no place as new', () => {
		const { recent } = arrange([row('/chat/unplaced', 500)], new Map(), { floor: 0 });
		expect(urls(recent)).toEqual(['/chat/unplaced']);
	});

	it('calls a row quiet at exactly a day', () => {
		const rows = [{ url: '/chat/edge', ts: NOW - QUIET_MS }];
		expect(placeAll(rows, ctx()).get('/chat/edge')?.quiet).toBe(true);
	});
});

describe('Earlier by day', () => {
	const rows = [
		row('/chat/y1', 12), // Tuesday 9 PM: Yesterday
		row('/chat/y2', 20), // Tuesday 1 PM
		row('/page/m', 40), // Monday 5 PM
		row('/chat/old', 24 * 20), // weeks ago
	];
	const placed = placeAll(rows, ctx());

	it('groups by day, newest first, under Yesterday, weekdays, then dates', () => {
		const days = earlierDays(rows, placed, 20, NOW);
		expect(days.map((d) => d.label)).toEqual([
			'Yesterday',
			new Date(NOW - 40 * HOUR).toLocaleDateString(undefined, { weekday: 'long' }),
			new Date(NOW - 24 * 20 * HOUR).toLocaleDateString(undefined, { month: 'long', day: 'numeric' }),
		]);
		expect(days[0].rows.map((r) => r.row.url)).toEqual(['/chat/y1', '/chat/y2']);
	});

	it('stops where the room ends, counting a day label as a row', () => {
		// Yesterday's label and its two rows fill three; Monday needs two more.
		expect(earlierDays(rows, placed, 4, NOW).map((d) => d.rows.length)).toEqual([2]);
		expect(earlierDays(rows, placed, 5, NOW).map((d) => d.rows.length)).toEqual([2, 1]);
		expect(earlierDays(rows, placed, 1, NOW)).toEqual([]);
	});

	it('says Today for a row Recents had no room for', () => {
		const today = [row('/chat/t', 1)];
		expect(earlierDays(today, placeAll(today, ctx()), 5, NOW)[0].label).toBe('Today');
	});
});
