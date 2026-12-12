import { describe, expect, it } from 'vitest';
import type { Note, SkyMoment, SkyWeek, Task } from '$lib/api/client';
import { subjectOf } from './graph-links';
import { inboxPoints, isReady, skyPoints, skyProjects } from './graph';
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

describe('skyPoints with conversations', () => {
	const talk: SkyWeek = {
		...week,
		days: [
			{
				...week.days[0],
				conversations: [
					{ id: 'ms_1', kind: 'message', start_hour: 18, end_hour: 18.5, label: '', url: '/conversation/ms_1', project: { id: 'garden', name: 'The new garden' }, links: [{ kind: 'person', url: '/person/nick', label: 'Nick' }] },
					{ id: 'as_1', kind: 'voice', start_hour: 20, end_hour: 20.2, label: 'Seed order', url: '/conversation/as_1', project: null, links: [] },
				],
			},
			week.days[1],
		],
	};
	const pts = skyPoints([talk]);
	const byKey = Object.fromEntries(pts.map((p) => [p.key, p]));

	it('makes a point of every conversation after the day\'s moments', () => {
		expect(pts.map((p) => p.key)).toEqual(['m:2026-11-16|a', 'm:2026-11-16|b', 'm:2026-11-16|conversation:ms_1', 'm:2026-11-16|conversation:as_1', 'm:2026-11-17|c', 'm:2026-11-17|d']);
	});
	it('takes a conversation\'s project, person, kind and page from it', () => {
		const m = byKey['m:2026-11-16|conversation:ms_1'];
		expect([m.project, m.person?.key, m.kind, m.label, m.url]).toEqual(['garden', 'person:nick', 'Messages', 'Messages', '/conversation/ms_1']);
		expect(byKey['m:2026-11-16|conversation:as_1'].project).toBeNull();
	});
	it('lists a project only a conversation is filed in', () => {
		expect(skyProjects([talk])).toEqual([{ id: 'bread', name: 'Learning to bake bread' }, { id: 'garden', name: 'The new garden' }]);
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
