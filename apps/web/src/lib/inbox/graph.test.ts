import { describe, expect, it } from 'vitest';
import type { Note, SkyMoment, SkyWeek, Task } from '$lib/api/client';
import { subjectOf } from './graph-links';
import { LENSES, buildField, inboxPoints, isReady, momentMs, nearOf, skyPoints, skyProjects, type FieldPoint } from './graph';
import { NO_PERSON } from './items';
import type { InboxItem, Ring } from './items';
import type { Question } from './questions';

function task(id: string, more: Partial<Task> = {}): Task {
	return {
		id,
		title: `Task ${id}`,
		status: 'open',
		due_on: null,
		planned_at: null,
		project_id: null,
		sort_order: 0,
		created_at: '2026-11-01T00:00:00Z',
		updated_at: '2026-11-01T00:00:00Z',
		closed_at: null,
		...more,
	} as Task;
}

function taskItem(id: string, ring: Ring, more: Partial<Task> = {}): InboxItem {
	const t = task(id, more);
	return { key: `task:${id}`, kind: 'task', ring, title: t.title, meta: 'No date', projectId: t.project_id, task: t };
}

function noteItem(key: string, subjects: string[], ring: Ring = 2): InboxItem {
	const n = { key, kind: 'clash', text: 'A clash', subjects, about: '', when: 'Friday', action: '', action_route: '', until: '2026-11-30T00:00:00Z' } as Note;
	return { key: `note:${key}`, kind: 'insight', ring, title: n.text, meta: n.when, projectId: null, note: n };
}

function moment(id: string, more: Partial<SkyMoment> = {}): SkyMoment {
	return { id, kind: 'stay', start_hour: 9, end_hour: 10, label: `Moment ${id}`, place_id: null, planned: false, url: null, links: [], novelty: null, ...more };
}

/** A week of invented moments: a bakery project, a run with Nick, and a lunch with David Okafor at Café Rosa. */
const week: SkyWeek = {
	start: '2026-11-16',
	days: [
		{
			date: '2026-11-16',
			zone: 'UTC',
			now_hour: null,
			weather: null,
			moments: [
				moment('a', { label: 'Café Rosa', place_id: 'cafe', links: [{ kind: 'person', url: '/person/david', label: 'David Okafor' }] }),
				moment('b', { kind: 'workout', label: 'Run', start_hour: 7, links: [{ kind: 'person', url: '/person/nick', label: 'Nick' }] }),
			],
		},
		{
			date: '2026-11-17',
			zone: 'UTC',
			now_hour: null,
			weather: null,
			moments: [
				moment('c', { kind: 'event', label: 'Bread class', url: '/event/c', links: [{ kind: 'place', url: '/place/school', label: 'Baking school' }] }),
				moment('d', { kind: 'sleep', label: '' }),
			],
		},
	],
	threads: [
		{ kind: 'project', url: '/project/bread', label: 'Learning to bake bread', moments: ['2026-11-17|c', '2026-11-16|a'] },
		{ kind: 'page', url: '/page/p1', label: 'A page', moments: ['2026-11-16|b'] },
	],
};

describe('skyPoints', () => {
	const pts = skyPoints([week]);
	const byKey = Object.fromEntries(pts.map((p) => [p.key, p]));

	it('makes a point of every moment, keyed by day and id', () => {
		expect(pts.map((p) => p.key)).toEqual(['m:2026-11-16|a', 'm:2026-11-16|b', 'm:2026-11-17|c', 'm:2026-11-17|d']);
	});
	it('takes the project from the week, and only from a project', () => {
		expect(byKey['m:2026-11-17|c'].project).toBe('bread');
		expect(byKey['m:2026-11-16|a'].project).toBe('bread');
		expect(byKey['m:2026-11-16|b'].project).toBeNull();
	});
	it('takes the person from the links and the place from the links or place_id', () => {
		expect(byKey['m:2026-11-16|a'].person).toEqual({ key: 'person:david', name: 'David Okafor' });
		expect(byKey['m:2026-11-16|a'].place).toEqual({ key: 'place:cafe', name: 'Café Rosa' });
		expect(byKey['m:2026-11-17|c'].place).toEqual({ key: 'place:school', name: 'Baking school' });
		expect(byKey['m:2026-11-16|b'].place).toBeNull();
	});
	it('names a moment with no label by its kind, and keeps where it opens', () => {
		expect(byKey['m:2026-11-17|d'].label).toBe('Sleep');
		expect(byKey['m:2026-11-17|c'].url).toBe('/event/c');
		expect(byKey['m:2026-11-17|c'].kind).toBe('Calendar entry');
	});
	it('reads each moment once across weeks', () => {
		expect(skyPoints([week, week])).toHaveLength(4);
	});
	it('lists the projects the weeks name', () => {
		expect(skyProjects([week])).toEqual([{ id: 'bread', name: 'Learning to bake bread' }]);
	});
});

describe('inboxPoints', () => {
	const items = [
		taskItem('a', 1, { project_id: 'garden', person_id: 'nick' }),
		taskItem('b', 2, { project_id: 'bread', also_about: [{ kind: 'place', id: 'cafe' }] }),
		noteItem('n1', ['/task/b']),
		{ key: 'ask:p1', kind: 'needs' as const, ring: 0 as Ring, title: 'Is this where you work?', meta: '', projectId: null, question: { key: 'p1' } as unknown as Question },
	];
	const pts = inboxPoints(items, (it) => it.task?.project_id ?? null, (l) => (l.id === 'nick' ? 'Nick' : l.id === 'cafe' ? 'Café Rosa' : l.id));

	it('gives each thing its project, person and place', () => {
		expect(pts[0]).toMatchObject({ key: 'item:task:a', project: 'garden', person: { key: 'person:nick', name: 'Nick' }, item: 'task:a' });
		expect(pts[1].place).toEqual({ key: 'place:cafe', name: 'Café Rosa' });
		expect(pts[2].place).toEqual({ key: 'place:cafe', name: 'Café Rosa' });
	});
	it('marks a question waiting on you as ready', () => {
		expect(pts.map((p) => !!p.ready)).toEqual([false, false, false, true]);
		expect(isReady(items[0])).toBe(false);
	});
	it('reads the note’s place through the task it names', () => {
		expect(subjectOf(items[2], 'place', items)).toEqual({ kind: 'place', id: 'cafe' });
	});
});

/** An invented half year: three projects, two people, two places and some loose moments. */
function halfYear(): { points: FieldPoint[]; start: number; end: number } {
	const start = momentMs('2026-06-01', 0);
	const end = momentMs('2026-11-27', 12);
	const points: FieldPoint[] = [];
	const projects = ['bread', 'garden', 'porch'];
	const people = [
		{ key: 'person:nick', name: 'Nick' },
		{ key: 'person:david', name: 'David Okafor' },
	];
	const places = [
		{ key: 'place:cafe', name: 'Café Rosa' },
		{ key: 'place:home', name: 'Home' },
	];
	for (let i = 0; i < 300; i++) {
		const d = new Date(start + (i / 300) * (end - start));
		const day = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
		points.push({
			key: `m:${day}|${i}`,
			label: `Moment ${i}`,
			kind: 'Place',
			day,
			hour: 10,
			project: i % 4 === 3 ? null : projects[i % 3],
			person: i % 5 === 0 ? people[i % 2] : null,
			place: i % 3 === 0 ? places[(i / 3) % 2] : null,
			url: null,
		});
	}
	points.push({ key: 'item:task:x', label: 'Feed the starter', kind: 'task', day: null, hour: 0, project: 'bread', person: null, place: null, url: null, item: 'task:x' });
	return { points, start, end };
}

const projectList = [
	{ id: 'bread', name: 'Learning to bake bread' },
	{ id: 'garden', name: 'Garden plan' },
	{ id: 'porch', name: 'Repaint the porch' },
	{ id: 'unused', name: 'Spanish lessons' },
];

describe('buildField', () => {
	const { points, start, end } = halfYear();
	const f = buildField({ points, projects: projectList, start, end, monthName: () => 'Month' });

	it('lays out every point in every lens at a finite place', () => {
		expect(f.n).toBe(points.length);
		for (let l = 0; l < LENSES.length; l++) {
			expect(f.lay[l]).toHaveLength(f.n * 3);
			for (const v of f.lay[l]) expect(Number.isFinite(v)).toBe(true);
		}
	});

	it('lists only the projects that have a point, in the order given', () => {
		expect(f.projects.map((t) => t.id)).toEqual(['bread', 'garden', 'porch']);
	});

	it('puts the Inbox after the moments, so it draws on top', () => {
		expect(f.n0).toBe(300);
		expect(f.points[f.n - 1].item).toBe('task:x');
	});

	it('gathers a project into its own cloud', () => {
		const M = f.lay[0];
		const center = (k: number) => {
			const c = [0, 0, 0];
			let n = 0;
			for (let i = 0; i < f.n0; i++) {
				if (f.th[i] !== k) continue;
				for (let a = 0; a < 3; a++) c[a] += M[i * 3 + a];
				n++;
			}
			return c.map((v) => v / n);
		};
		const centers = [0, 1, 2].map(center);
		const spread = (k: number) => {
			let s = 0;
			let n = 0;
			for (let i = 0; i < f.n0; i++) {
				if (f.th[i] !== k) continue;
				s += Math.hypot(M[i * 3] - centers[k][0], M[i * 3 + 1] - centers[k][1], M[i * 3 + 2] - centers[k][2]);
				n++;
			}
			return s / n;
		};
		const apart = Math.hypot(centers[0][0] - centers[1][0], centers[0][1] - centers[1][1], centers[0][2] - centers[1][2]);
		expect(spread(0)).toBeLessThan(apart);
		expect(spread(1)).toBeLessThan(apart);
	});

	it('runs time in order, older lower on the spiral', () => {
		const order = [...Array(f.n0).keys()].sort((a, b) => f.tt[a] - f.tt[b]);
		const first = order[0];
		const lastI = order[order.length - 1];
		expect(f.tt[first]).toBeLessThan(f.tt[lastI]);
		// Screen y grows downward, so older is the larger y.
		expect(f.lay[1][first * 3 + 1]).toBeGreaterThan(f.lay[1][lastI * 3 + 1]);
		expect(f.labels[1].map((l) => l.text)).toEqual(['Month', 'Month', 'Month', 'Month', 'Today']);
	});

	it('names each person and the middle for what names nobody', () => {
		expect(f.labels[2].map((l) => l.text).sort()).toEqual(['David Okafor', 'Nick', NO_PERSON]);
	});

	it('stands each place in a column, older at the bottom', () => {
		const home = [...Array(f.n0).keys()].filter((i) => f.points[i].place?.key === 'place:home').sort((a, b) => f.tt[a] - f.tt[b]);
		expect(f.lay[3][home[0] * 3 + 1]).toBeGreaterThan(f.lay[3][home[home.length - 1] * 3 + 1]);
		expect(f.labels[3].map((l) => l.text).slice(0, 2).sort()).toEqual(['Café Rosa', 'Home']);
	});

	it('keeps a point where it was when more points arrive', () => {
		const more = buildField({ points: [...points, { ...points[0], key: 'm:2026-11-27|new' }], projects: projectList, start, end });
		const i = f.index.get(points[5].key)!;
		const j = more.index.get(points[5].key)!;
		expect(more.lay[1][j * 3]).toBeCloseTo(f.lay[1][i * 3], 5);
	});

	it('draws nothing with nothing to draw', () => {
		const none = buildField({ points: [], projects: projectList, start, end });
		expect(none.n).toBe(0);
		expect(none.projects).toEqual([]);
	});
});

describe('nearOf', () => {
	const base = { kind: 'Place', hour: 9, person: null, place: null, url: null };
	const points: FieldPoint[] = [
		{ ...base, key: 'm:2026-11-20|me', label: 'Lunch with Nick', day: '2026-11-20', project: 'bread', person: { key: 'person:nick', name: 'Nick' } },
		{ ...base, key: 'm:2026-06-02|same-project', label: 'Starter, day three', day: '2026-06-02', project: 'bread' },
		{ ...base, key: 'm:2026-07-01|same-person', label: 'Run with Nick', day: '2026-07-01', project: null, person: { key: 'person:nick', name: 'Nick' } },
		{ ...base, key: 'm:2026-11-21|soon', label: 'Walk', day: '2026-11-21', project: null },
		{ ...base, key: 'm:2026-06-03|far', label: 'Voice note', day: '2026-06-03', project: null },
		{ ...base, key: 'm:2026-11-19|both', label: 'Bread with Nick', day: '2026-11-19', project: 'bread', person: { key: 'person:nick', name: 'Nick' } },
	];
	const f = buildField({ points, projects: [{ id: 'bread', name: 'Bread' }], start: momentMs('2026-06-01', 0), end: momentMs('2026-11-27', 0) });
	const keyOf = (i: number) => f.points[i].key;

	it('ranks the same project, then the same person or place, then time', () => {
		const me = f.index.get('m:2026-11-20|me')!;
		expect(nearOf(f, me, 5).map(keyOf)).toEqual(['m:2026-11-19|both', 'm:2026-06-02|same-project', 'm:2026-07-01|same-person', 'm:2026-11-21|soon', 'm:2026-06-03|far']);
	});
	it('stops at the limit and leaves out the point itself', () => {
		const me = f.index.get('m:2026-11-20|me')!;
		const out = nearOf(f, me, 2);
		expect(out).toHaveLength(2);
		expect(out).not.toContain(me);
	});
});
