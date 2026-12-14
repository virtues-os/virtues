import { describe, expect, it } from 'vitest';
import type { AttentionItem, Note, Task, TaskLink, Waiting } from '$lib/api/client';
import type { TimelineDay } from '$lib/timeline/day';
import { buildItems, changeItem, doneItem, earlierStart, goneStart, inboxItems, laterItems, listSections, pillOf, waitingItem, noteRing, questionItem, reorderValues, SECTION_SHOWN, taskRing, type Arrangement, type InboxItem } from './items';
import { clueLine, distance, placeQuestion, placesNear, reasonLine, typedMatch, visitDay, visitPart, visitWhen, type PlaceQuestion, type PlaceVisit } from './questions';
import { fitLabels, labelWidth, markBox } from './labels';
import { CLOCK_X0, MAP_H, MAP_W, buildRoute, clockScale, dayBars, dayBounds, entriesAhead, geoBox, itemTime, stack } from './route';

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
		project_id: null,
		origin: 'owner',
		source_url: null,
		sort_order: 0,
		closed_at: null,
		created_at: '2026-03-10T15:00:00Z',
		updated_at: '2026-03-10T15:00:00Z',
		...over,
	};
}

describe('rings', () => {
	it('puts a task on the ring of its due day', () => {
		expect(taskRing({ due_on: '2026-03-12' }, NOW)).toBe(1);
		expect(taskRing({ due_on: '2026-03-13' }, NOW)).toBe(2);
		expect(taskRing({ due_on: '2026-03-25' }, NOW)).toBe(3);
		expect(taskRing({ due_on: null }, NOW)).toBe(3);
	});

	it('keeps a task from an earlier day on Today', () => {
		expect(taskRing({ due_on: '2026-03-10' }, NOW)).toBe(1);
	});

	it('puts a note on the ring of the day it stops mattering', () => {
		expect(noteRing({ until: new Date(2026, 2, 12, 18).toISOString() }, NOW)).toBe(1);
		expect(noteRing({ until: new Date(2026, 2, 14, 5).toISOString() }, NOW)).toBe(2);
		// This week ends on Sunday (Mar 15), as a task's does; Monday is later.
		expect(noteRing({ until: new Date(2026, 2, 15, 20).toISOString() }, NOW)).toBe(2);
		expect(noteRing({ until: new Date(2026, 2, 16, 9).toISOString() }, NOW)).toBe(3);
		expect(noteRing({ until: new Date(2026, 3, 12).toISOString() }, NOW)).toBe(3);
	});
});

describe('buildItems', () => {
	const note: Note = {
		key: 'clash:a:b',
		kind: 'clash',
		text: 'Bike shop pickup and Garden center visit overlap on Saturday.',
		subjects: ['/project/t_bike', '/project/t_garden'],
		about: 'Fix the bike',
		when: 'Saturday at 10:00 AM',
		action: 'See the day',
		action_route: '/day/2026-03-14',
		until: new Date(2026, 2, 14, 10).toISOString(),
	};
	const alert: AttentionItem = { key: 'backup', kind: 'backup', title: 'Your backup has not run', body: 'Its disk is full.', route: '/virtues/box' };

	it('lists what your server needs first, then by ring', () => {
		const items = buildItems({
			tasks: [task({ id: 'a', due_on: '2026-03-13' }), task({ id: 'b', title: 'Buy seed trays', due_on: '2026-03-12', project_id: 't_garden' })],
			notes: [note],
			attention: [alert],
			active: new Set(['t_garden']),
			now: NOW,
		});
		expect(items.map((i) => i.key)).toEqual(['attention:backup', 'task:b', 'note:clash:a:b', 'task:a']);
		expect(items.map((i) => i.kind)).toEqual(['needs', 'task', 'insight', 'task']);
	});

	/** The List's sections for these things, with invented names for the people and places. */
	const NAMES: Record<string, string> = { p_nick: 'Nick', p_david: 'David Okafor', pl_shop: 'Bike shop', pl_garden: 'Garden center' };
	const sectionsOf = (items: InboxItem[], arrange: Arrangement, over: { questions?: InboxItem[]; suggestions?: InboxItem[]; projects?: { id: string; name: string }[]; open?: Set<string> } = {}) =>
		listSections({
			items,
			questions: over.questions ?? [],
			suggestions: over.suggestions,
			arrange,
			projects: over.projects ?? [],
			nameOf: (link: TaskLink) => NAMES[link.id] ?? link.id,
			open: over.open ?? new Set(),
		});
	const shape = (sections: ReturnType<typeof listSections>) => sections.map((s) => [s.name, s.rows.map((r) => r.key)]);

	it('puts Triage first in the List, then your things by day, and what your server needs last', () => {
		const items = buildItems({
			tasks: [
				task({ id: 'a', due_on: '2026-03-20' }),
				task({ id: 'b', title: 'Buy seed trays', due_on: '2026-03-12' }),
				task({ id: 'w', title: 'Plan the beds', due_on: '2026-03-14' }),
			],
			notes: [note],
			attention: [alert],
			active: new Set(),
			now: NOW,
		});
		const ask: InboxItem = { key: 'ask:home', kind: 'needs', ring: 0, title: 'Is this home?', meta: '', projectId: null };
		// Triage holds what your server asks. What it noticed is read on the
		// day it matters.
		expect(shape(sectionsOf(items, 'time', { questions: [ask] }))).toEqual([
			['Triage', ['ask:home']],
			['Today', ['task:b']],
			['This week', ['note:clash:a:b', 'task:w']],
			['Later', ['task:a']],
			['Your server', ['attention:backup']],
		]);
	});

	it('lists a suggested change under Triage in every arrangement', () => {
		const items = buildItems({ tasks: [task({ id: 'b', due_on: '2026-03-12' })], notes: [note], attention: [alert], active: new Set(), now: NOW });
		const suggested = changeItem({ id: 'sug_1', kind: 'who', sentence: 'Who is Sam?', project_id: null, project_name: null, payload: {}, evidence: [] } as never);
		for (const arrange of ['time', 'threads', 'people', 'places'] as const) {
			const sections = shape(sectionsOf(items, arrange, { suggestions: [suggested] }));
			expect(sections[0]).toEqual(['Triage', ['change:sug_1']]);
			expect(sections.at(-1)).toEqual(['Your server', ['attention:backup']]);
		}
	});

	it('holds a task with no place under Triage until it gets one or is kept as it is', () => {
		const sorted = (over: Partial<Task>) => sectionsOf(buildItems({ tasks: [task({ id: 'loose', title: 'Sharpen the kitchen knives', is_triaged: false, ...over })], notes: [], attention: [], active: new Set(['t_bike']), now: NOW }), 'time')[0].name;
		expect(sorted({})).toBe('Triage');
		expect(sorted({ project_id: 't_bike' })).toBe('Later');
		expect(sorted({ person_id: 'p_nick' })).toBe('Later');
		expect(sorted({ due_on: '2026-03-12' })).toBe('Today');
		expect(sorted({ is_triaged: true })).toBe('Later');
		// A server older than the field does not send it, and its tasks count as sorted.
		expect(sorted({ is_triaged: undefined })).toBe('Later');
	});

	it('lists what your server noticed with the person or place it is about, and otherwise last', () => {
		const tasks = [task({ id: 'call', title: 'Call about the recipe', person_id: 'p_nick', due_on: '2026-03-14' })];
		const about = (subjects: string[], arrange: Arrangement) => {
			const items = buildItems({ tasks, notes: [{ ...note, subjects }], attention: [], active: new Set(), now: NOW });
			return sectionsOf(items, arrange).find((s) => s.rows.some((r) => r.key === 'note:clash:a:b'))?.name;
		};
		// Through a task it names, or by naming the person or place itself.
		expect(about(['/task/call'], 'people')).toBe('Nick');
		expect(about(['/place/pl_shop'], 'places')).toBe('Bike shop');
		// A project has no person or place of its own.
		expect(about(['/project/t_bike'], 'people')).toBe('No person');
		expect(about(['/task/call'], 'places')).toBe('No place');
	});

	it('leaves out a section with nothing in it', () => {
		const items = buildItems({ tasks: [task({ id: 'b', due_on: '2026-03-12' })], notes: [], attention: [], active: new Set(), now: NOW });
		expect(sectionsOf(items, 'time').map((s) => s.name)).toEqual(['Today']);
	});

	it('puts a task with a time before one without on the same day, in time order', () => {
		const items = buildItems({
			tasks: [
				task({ id: 'any', title: 'Buy seed trays', due_on: '2026-03-12' }),
				task({ id: 'late', title: 'Pick up the wheel', due_on: '2026-03-12', planned_at: '2026-03-12T22:00:00Z' }),
				task({ id: 'early', title: 'Water the beds', due_on: '2026-03-12', planned_at: '2026-03-12T15:00:00Z' }),
			],
			notes: [],
			attention: [],
			active: new Set(),
			now: NOW,
		});
		expect(items.map((it) => it.key)).toEqual(['task:early', 'task:late', 'task:any']);
	});

	it('arranges your things by project in the order the projects are given, with what your server needs last', () => {
		const items = buildItems({
			tasks: [
				task({ id: 'bike', title: 'True the front wheel', project_id: 't_bike' }),
				task({ id: 'beds', title: 'Plan the beds', project_id: 't_garden', due_on: '2026-03-12' }),
				task({ id: 'trays', title: 'Buy seed trays', project_id: 't_garden' }),
				task({ id: 'loose', title: 'Sharpen the kitchen knives' }),
				task({ id: 'old', title: 'Sell the trailer', project_id: 't_gone' }),
			],
			notes: [note],
			attention: [alert],
			active: new Set(['t_bike', 't_garden']),
			now: NOW,
		});
		const projects = [
			{ id: 't_garden', name: 'Plan the garden' },
			{ id: 't_bike', name: 'Fix the bike' },
		];
		const sections = sectionsOf(items, 'threads', { projects });
		expect(shape(sections)).toEqual([
			['Plan the garden', ['task:beds', 'task:trays']],
			// What your server noticed about a project's task is listed with the project.
			['Fix the bike', ['note:clash:a:b', 'task:bike']],
			// A project that is not active counts as none.
			['No project', ['task:old', 'task:loose']],
			['Your server', ['attention:backup']],
		]);
		// A project's section names its project, so its heading can open it.
		expect(sections.map((s) => s.project)).toEqual(['t_garden', 't_bike', undefined, undefined]);
	});

	it('keeps a project\'s tasks in the order you gave them, and tasks you never moved nearest first', () => {
		const build = (orders: [number, number, number]) =>
			sectionsOf(
				buildItems({
					tasks: [
						task({ id: 'far', title: 'Buy seed trays', project_id: 't_garden', due_on: '2026-03-30', sort_order: orders[0] }),
						task({ id: 'near', title: 'Plan the beds', project_id: 't_garden', due_on: '2026-03-12', sort_order: orders[1] }),
						task({ id: 'none', title: 'Sharpen the spade', project_id: 't_garden', sort_order: orders[2] }),
					],
					notes: [],
					attention: [],
					active: new Set(['t_garden']),
					now: NOW,
				}),
				'threads',
				{ projects: [{ id: 't_garden', name: 'Plan the garden' }] },
			)[0].rows.map((r) => r.key);
		expect(build([0, 0, 0])).toEqual(['task:near', 'task:far', 'task:none']);
		expect(build([1, 3, 2])).toEqual(['task:far', 'task:none', 'task:near']);
	});

	it('saves one number when a moved task has room between its neighbors', () => {
		const t = (id: string, sort_order: number) => ({ id, sort_order });
		// Between two tasks, before the first and after the last.
		expect([...reorderValues([t('a', 1), t('c', 9), t('b', 2)], 'c')]).toEqual([['c', 1.5]]);
		expect([...reorderValues([t('c', 9), t('a', 1), t('b', 2)], 'c')]).toEqual([['c', 0]]);
		expect([...reorderValues([t('a', 1), t('b', 2), t('c', 0)], 'c')]).toEqual([['c', 3]]);
		// Dropped back where it was: nothing to save.
		expect(reorderValues([t('a', 1), t('b', 2), t('c', 3)], 'b').size).toBe(0);
		expect(reorderValues([t('a', 1)], 'a').size).toBe(0);
	});

	it('numbers the whole section again when two tasks share a number', () => {
		const t = (id: string, sort_order: number) => ({ id, sort_order });
		// Three tasks never moved, all at 0. The last is dragged between the first two.
		const saved = reorderValues([t('a', 0), t('c', 0), t('b', 0)], 'c');
		expect([...saved].sort()).toEqual([['b', 2], ['c', 1]]);
	});

	it('leaves out a task you asked to be reminded of later, and puts it first under Today when it comes back', () => {
		const asked = new Date(2026, 2, 12, 9).toISOString();
		const reminded = (id: string, title: string, when: Date) =>
			task({ id, title, reminders: [{ id: `r_${id}`, remind_at: when.toISOString(), created_at: asked }] });
		const tasks = [
			task({ id: 'today', title: 'Buy seed trays', due_on: '2026-03-12' }),
			reminded('later', 'Call the plumber', new Date(2026, 2, 13, 8)),
			reminded('back', 'Renew the permit', new Date(2026, 2, 12, 11)),
		];
		const build = (showReminded: boolean) => buildItems({ tasks, notes: [], attention: [], active: new Set(), showReminded, now: NOW });
		// The one still to come is out. The one whose time passed is back, first under Today, though it has no date.
		expect(build(false).map((it) => [it.key, it.ring])).toEqual([
			['task:back', 1],
			['task:today', 1],
		]);
		// Asked for, the one that is out is listed and says when it returns.
		const all = build(true);
		expect(all.map((it) => it.key)).toEqual(['task:back', 'task:today', 'task:later']);
		expect(all.find((it) => it.key === 'task:later')?.reminded?.label).toBe('Tomorrow 8:00 AM');
	});

	it('arranges your things by the person or the place each is tied to, by name, then the rest', () => {
		const items = buildItems({
			tasks: [
				task({ id: 'call', title: 'Call about the recipe', person_id: 'p_nick' }),
				task({ id: 'ladder', title: 'Return the ladder', project_id: 't_bike', also_about: [{ kind: 'person', id: 'p_david' }, { kind: 'place', id: 'pl_shop' }] }),
				task({ id: 'trays', title: 'Buy seed trays', place_id: 'pl_garden' }),
				task({ id: 'loose', title: 'Sharpen the kitchen knives' }),
			],
			notes: [],
			attention: [alert],
			active: new Set(['t_bike']),
			now: NOW,
		});
		expect(shape(sectionsOf(items, 'people'))).toEqual([
			['David Okafor', ['task:ladder']],
			['Nick', ['task:call']],
			['No person', ['task:trays', 'task:loose']],
			['Your server', ['attention:backup']],
		]);
		const places = sectionsOf(items, 'places');
		expect(shape(places)).toEqual([
			['Bike shop', ['task:ladder']],
			['Garden center', ['task:trays']],
			['No place', ['task:call', 'task:loose']],
			['Your server', ['attention:backup']],
		]);
		// A person's or a place's section names it, so its heading can open that page.
		expect(places.map((s) => s.subject)).toEqual([{ kind: 'place', id: 'pl_shop' }, { kind: 'place', id: 'pl_garden' }, undefined, undefined]);
	});

	it('shows the first rows of a long section until you show all of it', () => {
		const tasks = Array.from({ length: SECTION_SHOWN + 3 }, (_, i) => task({ id: `t${i}`, title: `Task ${i}`, due_on: '2026-03-12' }));
		const items = buildItems({ tasks, notes: [], attention: [], active: new Set(), now: NOW });
		const today = (open: Set<string>) => sectionsOf(items, 'time', { open }).find((s) => s.name === 'Today')!;
		expect(today(new Set())).toMatchObject({ total: SECTION_SHOWN + 3 });
		expect(today(new Set()).rows).toHaveLength(SECTION_SHOWN);
		expect(today(new Set(['time:today'])).rows).toHaveLength(SECTION_SHOWN + 3);
	});

	it('lists a note by its short title, and by its sentence when the server sends no title', () => {
		const at = (n: Note) => buildItems({ tasks: [], notes: [n], attention: [], active: new Set(), now: NOW })[0].title;
		expect(at({ ...note, title: 'Bike shop pickup overlaps Garden center visit' })).toBe('Bike shop pickup overlaps Garden center visit');
		expect(at(note)).toBe(note.text);
	});

	it('marks a problem on your server with a warning, and a page a skill wrote with a page', () => {
		const wrote: AttentionItem = { key: 'skill_new:r1', kind: 'skill_new', title: 'Morning brief wrote Monday', body: 'Open it to read the page.', route: '/skill/morning-brief' };
		const items = buildItems({ tasks: [], notes: [], attention: [alert, wrote], active: new Set(), now: NOW });
		const glyph = (key: string) => items.find((i) => i.key === `attention:${key}`)?.glyph;
		expect(glyph('backup')).toBe('mynaui:danger-triangle');
		expect(glyph('skill_new:r1')).toBe('mynaui:file-text');
	});

	it('files a note under its first project, and shows a project that is not active as none', () => {
		const active = buildItems({ tasks: [], notes: [note], attention: [], active: new Set(['t_bike']), now: NOW });
		expect(active[0].projectId).toBe('t_bike');
		const parked = buildItems({ tasks: [task({ project_id: 't_bike' })], notes: [], attention: [], active: new Set(), now: NOW });
		expect(parked[0].projectId).toBeNull();
	});
});

describe('today as a route', () => {
	// An invented day in an invented spot: three stops a few hundred metres apart.
	const at = (h: number, m = 0) => new Date(2026, 2, 12, h, m).getTime();
	const iso = (h: number, m = 0) => new Date(at(h, m)).toISOString();
	const stay = (id: string, name: string, lat: number, lng: number, from: number, to: number) => ({
		id,
		started_at: iso(from),
		ended_at: iso(to),
		latitude: lat,
		longitude: lng,
		place_id: `place_${id}`,
		place_name: name,
		place_is_named: true,
	});
	const event = (id: string, title: string, from: number, to: number, location_name: string | null) => ({
		id,
		title,
		started_at: iso(from),
		ended_at: iso(to),
		is_all_day: false,
		calendar_name: null,
		location_name,
		status: null,
		response_status: null,
	});
	function day(over: Partial<TimelineDay>): TimelineDay {
		return {
			date: '2026-03-12',
			zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
			started_at: iso(0),
			ended_at: new Date(2026, 2, 13).toISOString(),
			stays: [],
			points: [],
			place_titles: {},
			last_point_before: null,
			nights: [],
			sessions: [],
			steps: [],
			step_scale: 1,
			calendar: [],
			...over,
		};
	}
	const stays = [stay('a', 'The boathouse', 10.0, 20.0, 7, 9), stay('b', 'Corner bakery', 10.004, 20.006, 9, 12), stay('c', 'The workshop', 10.002, 20.012, 12, 14)];

	it('has no route on a day with no location', () => {
		const route = buildRoute(day({}), NOW.getTime());
		expect(route.you).toBeNull();
		expect(route.stops).toEqual([]);
		expect(route.at(at(9))).toBeNull();
	});

	it('draws the stops in the box with north up, and puts you at the last one', () => {
		const route = buildRoute(day({ stays }), NOW.getTime());
		const [boat, bakery, shop] = route.stops;
		for (const s of route.stops) {
			expect(s.x).toBeGreaterThan(0);
			expect(s.x).toBeLessThan(MAP_W);
			expect(s.y).toBeGreaterThan(0);
			expect(s.y).toBeLessThan(MAP_H);
		}
		expect(bakery.y).toBeLessThan(boat.y);
		expect(shop.x).toBeGreaterThan(bakery.x);
		expect(route.runs).toHaveLength(1);
		expect(route.ahead).toBe('');
		expect(route.you).toEqual({ x: shop.x, y: shop.y });
		expect(route.at(at(8))).toEqual({ x: boat.x, y: boat.y });
	});

	it('draws on the map\'s own ground when a map is under it', () => {
		const route = buildRoute(day({ stays }), NOW.getTime(), (lat, lng) => [lng * 10_000, lat * 10_000]);
		const want = [
			[200_000, 100_000],
			[200_060, 100_040],
			[200_120, 100_020],
		];
		expect(route.stops).toHaveLength(3);
		route.stops.forEach((s, i) => {
			expect(s.x).toBeCloseTo(want[i][0], 3);
			expect(s.y).toBeCloseTo(want[i][1], 3);
		});
	});

	it('gives the ground the day covers so far, and none on a day with no location', () => {
		expect(geoBox(day({}), NOW.getTime())).toBeNull();
		expect(geoBox(day({ stays }), at(10))).toEqual({ lat0: 10.0, lat1: 10.004, lng0: 20.0, lng1: 20.006 });
	});

	it('leaves out a stay that has not started yet', () => {
		const route = buildRoute(day({ stays }), at(10));
		expect(route.stops.map((s) => s.name)).toEqual(['The boathouse', 'Corner bakery']);
	});

	it('draws the dotted line to a calendar entry ahead whose place is one of the stops', () => {
		const calendar = [
			event('late', 'Varnish the oars', 16, 17, 'The boathouse, by the slipway'),
			event('unplaced', 'Call the timber yard', 15, 16, null),
			event('gone', 'Morning swim', 8, 9, 'The boathouse'),
		];
		const route = buildRoute(day({ stays, calendar }), NOW.getTime());
		const planned = route.stops.filter((s) => s.planned);
		expect(planned.map((s) => s.name)).toEqual(['Varnish the oars']);
		expect(route.ahead.startsWith(`M${route.you?.x.toFixed(1)} ${route.you?.y.toFixed(1)} Q`)).toBe(true);
		expect(route.ahead.endsWith(`${planned[0].x.toFixed(1)} ${planned[0].y.toFixed(1)}`)).toBe(true);
		// During the entry you are at its place; after it the route says nothing.
		expect(route.at(at(16, 30))).toEqual({ x: planned[0].x, y: planned[0].y });
		expect(route.at(at(18))).toBeNull();
	});

	it('shows stops so far and entries not yet over as the clock\'s bars', () => {
		const calendar = [event('late', 'Varnish the oars', 16, 17, null), event('gone', 'Morning swim', 8, 9, null)];
		const bars = dayBars(day({ stays, calendar }), NOW.getTime());
		expect(bars.map((b) => [b.label, b.planned])).toEqual([
			['The boathouse', false],
			['Corner bakery', false],
			['The workshop', false],
			['Varnish the oars', true],
		]);
		expect(bars[2].to).toBe(NOW.getTime());
	});

	it('puts a thing on the clock only when it has a time of its own today', () => {
		const bounds = dayBounds(day({}));
		expect(itemTime({ task: task({ due_on: '2026-03-12', planned_at: iso(17) }) }, bounds)).toBe(at(17));
		expect(itemTime({ task: task({ due_on: '2026-03-12' }) }, bounds)).toBeNull();
		expect(itemTime({ task: task({ due_on: '2026-03-13', planned_at: new Date(2026, 2, 13, 9).toISOString() }) }, bounds)).toBeNull();
	});

	it('starts the clock at 6 AM, or earlier when the day does', () => {
		const bounds = dayBounds(day({}));
		expect(clockScale(bounds, []).fromHour).toBe(6);
		const early = clockScale(bounds, [at(4, 30)]);
		expect(early.fromHour).toBe(4);
		expect(early.x(at(4))).toBe(CLOCK_X0);
		expect(early.x(at(14))).toBeGreaterThan(early.x(at(9)));
		// A night at home that runs from the day's start leaves the clock at 6 AM.
		expect(clockScale(bounds, [at(0), at(9)]).fromHour).toBe(6);
	});

	it('moves a mark down a row when the one before is too close', () => {
		const placed = stack([
			{ key: 'a', x: 100 },
			{ key: 'b', x: 108 },
			{ key: 'c', x: 140 },
		]);
		expect(placed.a.row).toBe(0);
		expect(placed.b.row).toBe(1);
		expect(placed.c.row).toBe(0);
	});
	it('places a planned entry at one of your places looked up by name, and frames the map to reach it', () => {
		const mill = { name: 'The old mill', lat: 10.02, lng: 20.03 };
		const d = day({ stays, calendar: [event('e1', 'Collect the timber', 16, 17, 'The old mill, loading bay')] });
		expect(buildRoute(d, NOW.getTime()).stops.some((s) => s.planned)).toBe(false);
		const route = buildRoute(d, NOW.getTime(), undefined, [mill]);
		expect(route.stops.filter((s) => s.planned).map((s) => s.name)).toEqual(['Collect the timber']);
		expect(route.ahead).not.toBe('');
		expect(geoBox(d, NOW.getTime(), [mill])).toMatchObject({ lat1: 10.02, lng1: 20.03 });
		// A place nothing ahead names does not widen the map.
		expect(geoBox(d, NOW.getTime(), [{ name: 'The far barn', lat: 11, lng: 21 }])).toMatchObject({ lat1: 10.004, lng1: 20.012 });
	});

	it('keeps an entry already under way in the plan, by the time it began', () => {
		const d = day({ stays, calendar: [event('now', 'Glue the frame', 13, 15, 'The workshop'), event('done', 'Morning row', 7, 8, 'The boathouse')] });
		expect(entriesAhead(d, NOW.getTime()).map((e) => e.id)).toEqual(['now']);
		const planned = buildRoute(d, NOW.getTime()).stops.filter((s) => s.planned);
		expect(planned).toHaveLength(1);
		expect(planned[0].from).toBe(at(13));
	});
});

describe('placing names beside marks', () => {
	const bounds = { w: 400, h: 300 };
	const stop = (key: string, x: number, y: number, pinned = true) => ({ key, text: 'The boathouse', x, y, size: 12, right: true, pinned });

	it('keeps the names of marks that sit close together apart', () => {
		const marks = [stop('a', 100, 100), stop('b', 106, 108), stop('c', 112, 96)];
		const placed = fitLabels(marks, marks.map(markBox), bounds);
		const boxes = marks.map((m) => {
			const p = placed[m.key];
			expect(p).not.toBeNull();
			return { x1: p?.x ?? 0, y1: p?.y ?? 0, x2: (p?.x ?? 0) + labelWidth(m.text), y2: (p?.y ?? 0) + 20 };
		});
		for (let i = 0; i < boxes.length; i++) {
			for (let j = i + 1; j < boxes.length; j++) {
				const apart = boxes[i].x2 <= boxes[j].x1 || boxes[j].x2 <= boxes[i].x1 || boxes[i].y2 <= boxes[j].y1 || boxes[j].y2 <= boxes[i].y1;
				expect(apart).toBe(true);
			}
		}
	});

	it('turns a name to the other side at the edge of the drawing', () => {
		const placed = fitLabels([stop('a', 380, 100)], [], bounds).a;
		expect(placed).not.toBeNull();
		expect((placed?.x ?? 0) + labelWidth('The boathouse')).toBeLessThanOrEqual(380);
		// On the left it is drawn ending at its anchor, a fixed gap from the mark.
		expect(placed?.right).toBe(false);
		expect(placed?.anchor).toBe(380 - 6 - 5);
	});

	it('anchors a name on the right at its near edge', () => {
		const placed = fitLabels([stop('a', 100, 100)], [], bounds).a;
		expect(placed?.right).toBe(true);
		expect(placed?.anchor).toBe(100 + 6 + 5);
	});

	it('gives a name that sits away from its mark a line back to it', () => {
		// Everything beside the mark is taken, so the name moves further off.
		const wall = { x1: 0, y1: 77, x2: 400, y2: 123 };
		const placed = fitLabels([stop('a', 100, 100)], [wall], bounds).a;
		expect(placed?.lead).not.toBeNull();
	});

	it('leaves out a name that fits nowhere, unless it is pinned', () => {
		const full = [{ x1: 0, y1: 0, x2: 400, y2: 300 }];
		expect(fitLabels([stop('a', 100, 100, false)], full, bounds).a).toBeNull();
		expect(fitLabels([stop('a', 100, 100, true)], full, bounds).a).not.toBeNull();
	});
});

describe('a change your server suggests', () => {
	const change = {
		id: 'sug_1',
		kind: 'task' as const,
		sentence: 'Heard something like a request at 5:40 pm: Bring the charger',
		evidence: [{ text: 'Recording, 5:40 pm', route: '/record/communication_transcription/tr_1' }],
		payload: { title: 'Bring the charger' },
		until: null,
		created_at: '2030-01-03T17:50:00Z'
	};

	it('names its project when it is about one', () => {
		const item = changeItem({ ...change, project_id: 't_house', project_name: 'House' });
		expect([item.meta, item.projectId]).toEqual(['House', 't_house']);
	});

	it('says nothing about a project when it is about none', () => {
		const item = changeItem({ ...change, project_id: null, project_name: null });
		expect([item.title, item.meta, item.projectId]).toEqual(['Bring the charger', '', null]);
	});

	it('lists a suggested task by its title alone', () => {
		const item = changeItem({ ...change, sentence: 'A possible task from your email: Reply to David', payload: { title: 'Reply to David' }, project_id: null, project_name: null });
		expect(item.title).toBe('Reply to David');
	});

	it('falls back to the sentence when a task has no title', () => {
		const item = changeItem({ ...change, payload: {}, project_id: null, project_name: null });
		expect(item.title).toBe(change.sentence);
	});
});

describe('server questions', () => {
	const place = (over: Partial<PlaceQuestion> = {}): PlaceQuestion => ({
		ask: 'place',
		changed: false,
		id: 'pl_1',
		latitude: 29.95,
		longitude: -90.07,
		hours: 2.6,
		overnight: false,
		naming: { candidates: [], lodging: null },
		rejected_match: null,
		title: 'New Orleans',
		best_day: '2026-03-10',
		hours_a_week: 3,
		nights_a_week: 0,
		...over,
	});
	const cafe = { name: 'Corner Cup', meters: 22, category: 'dining', lat: 29.95, lon: -90.07 };
	const shop = { name: 'Reed Hardware', meters: 41, category: 'shopping', lat: 29.95, lon: -90.07 };

	it('asks about home and work with a yes or a no', () => {
		const home = placeQuestion(place({ ask: 'home', nights_a_week: 5.6 }));
		expect(home.text).toBe('Is this home?');
		expect(home.context).toBe('About 6 nights a week there');
		expect(home.replies.map((r) => r.answer.kind)).toEqual(['home', 'not_home']);
		expect(home.typed).toBeNull();
		const work = placeQuestion(place({ ask: 'work', changed: true, hours_a_week: 0.4 }));
		expect(work.text).toBe('Is this where you work now?');
		expect(work.context).toBe('Less than an hour a week there');
		expect(work.replies.map((r) => r.answer.kind)).toEqual(['work', 'not_work']);
	});

	it('offers the close places to pick from, nearest first, and never one you turned down', () => {
		const q = placeQuestion(place({ naming: { candidates: [cafe, shop], lodging: null } }));
		expect(q.text).toBe('Where were you?');
		expect(q.picks.map((p) => [p.name, p.note])).toEqual([
			['Corner Cup', '20 m'],
			['Reed Hardware', '40 m'],
		]);
		expect(q.preselect).toBeNull();
		expect(q.typed?.label).toBe('Somewhere else? Say it your way');
		expect(q.passing).toBe(true);
		const turnedDown = placeQuestion(place({ naming: { candidates: [cafe], lodging: null }, rejected_match: 'Corner Cup' }));
		expect(turnedDown.picks).toEqual([]);
		expect(turnedDown.typed?.label).toBe('Say it your way');
	});

	it('puts the place your calendar names first, chosen', () => {
		const q = placeQuestion(place({ naming: { candidates: [cafe, shop], lodging: null }, suggested: 'Reed Hardware' }));
		expect(q.picks.map((p) => [p.name, p.note])).toEqual([
			['Reed Hardware', 'On your calendar'],
			['Corner Cup', '20 m'],
		]);
		expect(q.preselect).toBe('Reed Hardware');
		expect(q.context).toBe('Your calendar says Reed Hardware');
	});

	it('says why your server asks in one sentence', () => {
		expect(reasonLine({ test: 'returns', day: '2026-10-03', days: 6 })).toBe("You've been here on 6 days since Oct 3.");
		expect(reasonLine({ test: 'night', day: '2026-11-14', days: 0 })).toBe('You spent the night here on Nov 14.');
		expect(reasonLine({ test: 'favorite', day: '2026-11-20', days: 0 })).toBe('You took a favorite photo here on Nov 20.');
		expect(reasonLine(null)).toBeNull();
	});

	it('asks where you stayed after a night, and never offers passing through', () => {
		const far = { name: 'Harbor Inn', meters: 180, category: 'lodging', lat: 29.95, lon: -90.07 };
		const open = placeQuestion(place({ overnight: true, naming: { candidates: [cafe], lodging: far } }));
		expect(open.text).toBe('Where did you stay that night?');
		expect(open.picks.map((p) => p.name)).toEqual(['Harbor Inn']);
		expect(open.preselect).toBeNull();
		expect(open.passing).toBe(false);
		const close = placeQuestion(place({ overnight: true, naming: { candidates: [], lodging: { ...far, meters: 30 } } }));
		expect(close.preselect).toBe('Harbor Inn');
	});

	it('asks once about a name you typed with a note in it', () => {
		const day = '2026-10-17';
		const q = placeQuestion(place({ title: 'that bakery / by the ferry', reason: { test: 'name', day, days: 0 }, naming: { candidates: [cafe], lodging: null } }));
		expect(q.text).toBe('Is this the right name?');
		expect(q.prefill).toBe('that bakery / by the ferry');
		expect(q.keep).toBe(true);
		expect(q.passing).toBe(false);
		expect(q.picks.map((p) => p.name)).toEqual(['Corner Cup']);
		expect(reasonLine(q.place.reason)).toBeNull();
	});

	it('finds the nearby place your own words mean', () => {
		const bagels = { name: 'Corner Bakery & Bagels', meters: 80, category: 'dining', lat: 0, lon: 0 };
		const cafes = [
			{ name: 'Harbor Cafe', meters: 200, category: 'dining', lat: 0, lon: 0 },
			{ name: 'Café Rosa', meters: 40, category: 'dining', lat: 0, lon: 0 },
		];
		const near = [cafe, shop, bagels, ...cafes];
		expect(typedMatch('the bagel place by work', near)?.name).toBe('Corner Bakery & Bagels');
		expect(typedMatch('reed hardware', near)?.name).toBe('Reed Hardware');
		expect(typedMatch('the cafe by the station', near)?.name).toBe('Café Rosa');
		expect(typedMatch('my friend’s house', near)).toBeNull();
		expect(typedMatch('the place by work', near)).toBeNull();
		expect(distance(1234)).toBe('1.2 km');
		const q = place({ naming: { candidates: [cafe], lodging: null, nearby: [bagels, cafe] }, rejected_match: 'Reed Hardware' });
		expect(placesNear(q).map((p) => p.name)).toEqual(['Corner Cup', 'Corner Bakery & Bagels']);
	});

	it('says what else happened on a visit, in the place’s own time', () => {
		const visit: PlaceVisit = { started_at: '2026-10-17T19:10:00Z', ended_at: '2026-10-17T21:40:00Z', tz: 'UTC', clues: [] };
		expect(visitWhen(visit)).toBe('Saturday, Oct 17 · 7:10 – 9:40 pm');
		expect(visitWhen({ ...visit, tz: 'America/Chicago' })).toBe('Saturday, Oct 17 · 2:10 – 4:40 pm');
		expect(visitWhen({ ...visit, started_at: '2026-10-17T11:30:00Z' })).toBe('Saturday, Oct 17 · 11:30 am – 9:40 pm');
		expect(visitDay({ ...visit, tz: 'America/Chicago' })).toEqual({ date: '2026-10-17', name: 'Saturday' });
		expect(visitPart({ ...visit, tz: 'America/Chicago' })).toBe('That afternoon');
		expect(visitPart({ ...visit, ended_at: '2026-10-18T08:00:00Z' })).toBe('That night');
		const at = visit.started_at;
		expect(clueLine({ at, kind: 'paid', name: 'Corner Bakery', cents: 640, currency: 'USD' })).toBe('Paid $6.40 at Corner Bakery.');
		expect(clueLine({ at, kind: 'paid', name: 'Padaria Rosa', cents: 940, currency: 'EUR' })).toBe('Paid €9.40 at Padaria Rosa.');
		expect(clueLine({ at, kind: 'event', name: 'Lunch with Nick' })).toBe('On your calendar: Lunch with Nick.');
		expect(clueLine({ at, kind: 'talked', name: 'Plans for the weekend?' })).toBe('A conversation: Plans for the weekend?');
		expect(clueLine({ at, kind: 'sent', name: 'David Okafor', words: 'At the bakery by the ferry' })).toBe('Messaged David: “At the bakery by the ferry”');
		expect(clueLine({ at, kind: 'sent', words: 'On our way' })).toBe('You wrote: “On our way”');
		expect(clueLine({ at, kind: 'photos', count: 3, favorites: 1 })).toBe('Took 3 photos. You kept one as a favorite.');
		expect(clueLine({ at, kind: 'photos', count: 1, favorites: 1 })).toBe('Took a photo you kept as a favorite.');
	});

	it('lists a question as a thing that waits on you and is always shown', () => {
		const it = questionItem(placeQuestion(place({ ask: 'home' })));
		expect(it).toMatchObject({ key: 'ask:place:pl_1', kind: 'needs', title: 'Is this home?', meta: 'New Orleans' });
	});

	it('marks a question with what it is about: a house for home, a pin for any other place', () => {
		expect(questionItem(placeQuestion(place({ ask: 'home' }))).glyph).toBe('mynaui:map-pin-house');
		expect(questionItem(placeQuestion(place({ ask: 'work' }))).glyph).toBe('mynaui:map-pin');
		expect(questionItem(placeQuestion(place())).glyph).toBe('mynaui:map-pin');
	});
});

describe('the Inbox holds only what waits on you now', () => {
	const waiting = (over: Partial<Waiting>): Waiting => ({
		key: 'message:c_run:m2',
		kind: 'message',
		who: 'Maya',
		person_id: null,
		sender: '+15125550101',
		title: 'Does Sunday still work?',
		occurred_at: '2026-03-12T09:00:00Z',
		project_id: null,
		why: 'Here because Maya asked you something and you have not replied.',
		brought: false,
		open_url: 'sms:+15125550101',
		turns: [],
		preview: null,
		ended_at: null,
		all_day: false,
		location: null,
		...over,
	});

	it('lists today and Triage, people waiting, what your server raised, then earlier days, and nothing later', () => {
		const items = buildItems({
			tasks: [
				task({ id: 'today', title: 'Call the plumber', due_on: '2026-03-12', is_triaged: true }),
				task({ id: 'late', title: 'Send the lease', due_on: '2026-03-10', is_triaged: true }),
				task({ id: 'week', title: 'Book the movers', due_on: '2026-03-14', is_triaged: true }),
				task({ id: 'loose', title: 'Buy stamps', is_triaged: false }),
			],
			notes: [],
			attention: [],
			active: new Set(),
			now: NOW,
		});
		const maya = waitingItem(waiting({}), new Set());
		const list = inboxItems({ items, questions: [], suggestions: [], waiting: [maya] }, NOW);
		expect(list.map((it) => it.key)).toEqual(['task:today', 'task:loose', 'waiting:message:c_run:m2', 'task:late']);
	});

	it('lists earlier days with the most recent first', () => {
		const items = buildItems({
			tasks: [
				task({ id: 'mon', title: 'Send the lease', due_on: '2026-03-09', is_triaged: true }),
				task({ id: 'wed', title: 'Measure the windows', due_on: '2026-03-11', is_triaged: true }),
			],
			notes: [],
			attention: [],
			active: new Set(),
			now: NOW,
		});
		expect(inboxItems({ items, questions: [], suggestions: [], waiting: [] }, NOW).map((it) => it.key)).toEqual(['task:wed', 'task:mon']);
	});

	it('moves a task that asked for a week with no answer to Later, and lists it in Now on the day it left', () => {
		// Due Thursday the 5th: it asks through Wednesday the 11th and leaves overnight.
		const late = task({ id: 'late', title: 'Start on the present', due_on: '2026-03-05', updated_at: '2026-03-01T15:00:00Z', is_triaged: true });
		const older = task({ id: 'older', title: 'Cancel the old plan', due_on: '2026-03-02', updated_at: '2026-03-01T15:00:00Z', is_triaged: true });
		const fresh = task({ id: 'fresh', title: 'Measure the windows', due_on: '2026-03-06', updated_at: '2026-03-01T15:00:00Z', is_triaged: true });
		const items = buildItems({ tasks: [late, older, fresh], notes: [], attention: [], active: new Set(), showReminded: true, now: NOW });
		const now = inboxItems({ items, questions: [], suggestions: [], waiting: [] }, NOW);
		expect(now.map((it) => [it.key, !!it.gone])).toEqual([['task:fresh', false], ['task:late', true]]);
		expect(goneStart(now)).toBe('task:late');
		expect(earlierStart(now, NOW)).toBe('task:fresh');
		expect(laterItems(items).map((it) => it.key).sort()).toEqual(['task:late', 'task:older']);
	});

	it('keeps a late task in Now for a week from the day it last changed or came back', () => {
		const touched = task({ id: 'touched', title: 'Call about the quote', due_on: '2026-02-20', updated_at: '2026-03-08T15:00:00Z', is_triaged: true });
		const back = task({
			id: 'back', title: 'Order tape', due_on: '2026-02-20', updated_at: '2026-02-20T15:00:00Z', is_triaged: true,
			reminders: [{ id: 'r1', remind_at: '2026-03-09T15:00:00Z', created_at: '2026-03-01T15:00:00Z' }],
		});
		const items = buildItems({ tasks: [touched, back], notes: [], attention: [], active: new Set(), now: NOW });
		expect(items.map((it) => it.setAside)).toEqual([undefined, undefined]);
	});

	it('never moves a task that repeats, and reads a daily one as for today', () => {
		const daily = task({ id: 'dog', title: 'Walk the dog', due_on: '2026-02-20', updated_at: '2026-02-20T15:00:00Z', recur_every: 1, recur_unit: 'day', is_triaged: true });
		const items = buildItems({ tasks: [daily], notes: [], attention: [], active: new Set(), now: NOW });
		expect(items[0].setAside).toBeUndefined();
		expect(earlierStart(inboxItems({ items, questions: [], suggestions: [], waiting: [] }, NOW), NOW)).toBeNull();
	});

	it('asks about a task once it has come back three times', () => {
		const at = (day: number) => ({ id: `r${day}`, remind_at: `2026-03-${String(day).padStart(2, '0')}T15:00:00Z`, created_at: `2026-03-${String(day - 1).padStart(2, '0')}T15:00:00Z` });
		const twice = task({ id: 'twice', title: 'Think about a desk', project_id: 'thr_home', reminders: [at(8), at(10)] });
		const thrice = task({ id: 'thrice', title: 'Think about a lamp', project_id: 'thr_home', reminders: [at(6), at(8), at(10)] });
		const items = buildItems({ tasks: [twice, thrice], notes: [], attention: [], active: new Set(), now: NOW });
		expect(items.map((it) => [it.key, !!it.asking])).toEqual([['task:twice', false], ['task:thrice', true]]);
	});

	it('names the first row left from an earlier day, and none when every row is for today', () => {
		const one = (id: string, due_on: string) => task({ id, title: id, due_on, is_triaged: true });
		const rows = (tasks: Task[]) => inboxItems({ items: buildItems({ tasks, notes: [], attention: [], active: new Set(), now: NOW }), questions: [], suggestions: [], waiting: [] }, NOW);
		expect(earlierStart(rows([one('today', '2026-03-12'), one('mon', '2026-03-09'), one('wed', '2026-03-11')]), NOW)).toBe('task:wed');
		expect(earlierStart(rows([one('today', '2026-03-12')]), NOW)).toBeNull();
	});

	it('homes a waiting item in its project only while the project is active', () => {
		const w = waiting({ project_id: 'thr_run' });
		expect(waitingItem(w, new Set(['thr_run'])).projectId).toBe('thr_run');
		expect(waitingItem(w, new Set()).projectId).toBeNull();
		expect(waitingItem(waiting({ kind: 'invite' }), new Set()).glyph).toBe('mynaui:calendar');
	});

	it('puts each row under its kind pill, with what your server raised under Virtues', () => {
		const [t] = buildItems({ tasks: [task({ due_on: '2026-03-12' })], notes: [], attention: [], active: new Set(), now: NOW });
		expect(pillOf(t)).toBe('tasks');
		expect(pillOf(waitingItem(waiting({}), new Set()))).toBe('messages');
		expect(pillOf(waitingItem(waiting({ kind: 'email' }), new Set()))).toBe('email');
		expect(pillOf(waitingItem(waiting({ kind: 'invite' }), new Set()))).toBe('invites');
		const ask = changeItem({ id: 'sug_1', kind: 'who', sentence: 'Who is Sam?', project_id: null, project_name: null, payload: {}, evidence: [] } as never);
		expect(pillOf(ask)).toBe('virtues');
	});

	it('lists under Later what is set for later and what is for a day to come, soonest first, a task with no day last', () => {
		const items = buildItems({
			tasks: [
				task({ id: 'none', title: 'Buy stamps', is_triaged: true }),
				task({ id: 'sat', title: 'Book the movers', due_on: '2026-03-14' }),
				task({ id: 'today', title: 'Call the plumber', due_on: '2026-03-12' }),
				task({ id: 'away', title: 'Renew the passport', due_on: '2026-03-10', reminders: [{ id: 'r1', remind_at: '2026-03-13T09:00:00', created_at: '2026-03-12T08:00:00' }] }),
				task({ id: 'loose', title: 'Fix the gate', is_triaged: false }),
			],
			notes: [],
			attention: [],
			active: new Set(),
			showReminded: true,
			now: NOW,
		});
		expect(laterItems(items).map((it) => it.key)).toEqual(['task:away', 'task:sat', 'task:none']);
	});

	it('lists a finished task under Done with the day it was finished', () => {
		const it = doneItem(task({ id: 'fin', status: 'done', closed_at: '2026-03-11T10:00:00', project_id: 'thr_run' }), new Set(['thr_run']));
		expect(it).toMatchObject({ key: 'task:fin', kind: 'task', done: true, projectId: 'thr_run' });
		expect(it.meta).toMatch(/Mar 11/);
	});
});
