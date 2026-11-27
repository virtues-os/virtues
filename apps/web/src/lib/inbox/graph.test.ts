import { describe, expect, it } from 'vitest';
import type { Note, Task } from '$lib/api/client';
import { linkedTo, subjectOf } from './graph-links';
import { LENSES, cloudRadius, fieldLayout, packCircles, settleLabels, sunflower, threadGroups, type FieldInput } from './graph';
import { NO_PERSON, NO_THREAD } from './items';
import type { InboxItem, Ring } from './items';

function task(id: string, more: Partial<Task> = {}): Task {
	return {
		id,
		title: `Task ${id}`,
		status: 'open',
		assignee: 'you',
		due_on: null,
		due_at: null,
		thread_id: null,
		sort_order: 0,
		created_at: '2026-11-01T00:00:00Z',
		updated_at: '2026-11-01T00:00:00Z',
		closed_at: null,
		...more,
	} as Task;
}

function taskItem(id: string, ring: Ring, more: Partial<Task> = {}): InboxItem {
	const t = task(id, more);
	return { key: `task:${id}`, kind: 'task', ring, title: t.title, meta: 'No date', threadId: t.thread_id, task: t };
}

function noteItem(key: string, subjects: string[], ring: Ring = 2): InboxItem {
	const n = { key, kind: 'clash', text: 'A clash', subjects, about: '', when: 'Friday', action: '', action_route: '', until: '2026-11-30T00:00:00Z' } as Note;
	return { key: `note:${key}`, kind: 'insight', ring, title: n.text, meta: n.when, threadId: null, note: n };
}

const names: Record<string, string> = { 'person:nick': 'Nick', 'person:david': 'David Okafor', 'place:cafe': 'Café Rosa', bread: 'Bread', garden: 'Garden plan' };

function input(items: InboxItem[], box = { w: 1000, h: 600 }): FieldInput {
	return {
		items,
		threadIdOf: (it) => it.task?.thread_id ?? it.threadId,
		threadOrder: ['bread', 'garden'],
		threadName: (id) => names[id] ?? id,
		nameOf: (l) => names[`${l.kind}:${l.id}`] ?? l.id,
		box,
	};
}

const items = [
	taskItem('a', 1, { thread_id: 'garden', person_id: 'nick' }),
	taskItem('b', 2, { thread_id: 'bread', also_about: [{ kind: 'place', id: 'cafe' }] }),
	taskItem('c', 3, { thread_id: 'bread' }),
	taskItem('d', 0),
	noteItem('n1', ['/task/b']),
];

describe('threadGroups', () => {
	it('follows the owner’s order and puts what is in no thread last', () => {
		const groups = threadGroups(input(items));
		expect(groups.map((g) => g.name)).toEqual(['Bread', 'Garden plan', NO_THREAD]);
		expect(groups[0].rows.map((r) => r.key)).toEqual(['task:b', 'task:c']);
	});
});

describe('subjectOf', () => {
	it('takes a task’s home first, then what else it is about', () => {
		expect(subjectOf(items[0], 'person', items)).toEqual({ kind: 'person', id: 'nick' });
		expect(subjectOf(items[1], 'place', items)).toEqual({ kind: 'place', id: 'cafe' });
		expect(subjectOf(items[2], 'place', items)).toBeNull();
	});
	it('gives a note the place of the task it names', () => {
		expect(subjectOf(items[4], 'place', items)).toEqual({ kind: 'place', id: 'cafe' });
	});
});

describe('linkedTo', () => {
	const threadIdOf = (it: InboxItem) => it.task?.thread_id ?? it.threadId;
	it('puts a note about the task first, then the same thread', () => {
		const out = linkedTo(items[1], items, threadIdOf);
		expect(out.map((l) => [l.item.key, l.reason])).toEqual([
			['note:n1', 'about'],
			['task:c', 'thread'],
		]);
	});
	it('links a note to the task it names', () => {
		expect(linkedTo(items[4], items, threadIdOf).map((l) => l.item.key)).toEqual(['task:b']);
	});
	it('links two things about one person', () => {
		const more = [...items, taskItem('e', 3, { also_about: [{ kind: 'person', id: 'nick' }] })];
		expect(linkedTo(more[0], more, threadIdOf).map((l) => [l.item.key, l.reason])).toEqual([['task:e', 'shared']]);
	});
	it('stops at the limit', () => {
		const many = Array.from({ length: 9 }, (_, i) => taskItem(`t${i}`, 2, { thread_id: 'bread' }));
		expect(linkedTo(many[0], many, threadIdOf, 5)).toHaveLength(5);
	});
});

describe('sunflower and packCircles', () => {
	it('starts a sunflower in the middle and keeps points apart', () => {
		expect(sunflower(1, 18, 4, 6)).toEqual([{ x: 4, y: 6 }]);
		const pts = sunflower(30, 18, 0, 0);
		let nearest = Infinity;
		for (let i = 0; i < pts.length; i++) for (let j = i + 1; j < pts.length; j++) nearest = Math.min(nearest, Math.hypot(pts[i].x - pts[j].x, pts[i].y - pts[j].y));
		expect(nearest).toBeGreaterThan(18 * 0.6);
		expect(Math.max(...pts.map((p) => Math.hypot(p.x, p.y)))).toBeLessThanOrEqual(cloudRadius(30, 18));
	});
	it('never lets two circles touch', () => {
		const radii = [60, 40, 40, 30, 20, 20, 10];
		const c = packCircles(radii, 12);
		for (let i = 0; i < c.length; i++) for (let j = i + 1; j < c.length; j++) expect(Math.hypot(c[i].x - c[j].x, c[i].y - c[j].y)).toBeGreaterThanOrEqual(radii[i] + radii[j] + 12 - 1e-6);
	});
});

describe('fieldLayout', () => {
	it('places every thing in every layout, inside the box', () => {
		for (const lens of LENSES) {
			const out = fieldLayout(lens, input(items));
			expect(Object.keys(out.points).sort()).toEqual(items.map((i) => i.key).sort());
			for (const p of Object.values(out.points)) {
				expect(p.x).toBeGreaterThanOrEqual(0);
				expect(p.x).toBeLessThanOrEqual(1000);
				expect(p.y).toBeGreaterThanOrEqual(0);
				expect(p.y).toBeLessThanOrEqual(600);
			}
		}
	});
	it('puts the four times in order, left to right', () => {
		const out = fieldLayout('time', input(items));
		expect(out.labels.map((l) => l.text)).toEqual(['Now', 'Today', 'This week', 'Later']);
		expect(out.points['task:d'].x).toBeLessThan(out.points['task:a'].x);
		expect(out.points['task:a'].x).toBeLessThan(out.points['task:b'].x);
		expect(out.points['task:b'].x).toBeLessThan(out.points['task:c'].x);
	});
	it('puts what is about nobody in the middle of the people', () => {
		const out = fieldLayout('people', input(items));
		const own = out.labels.find((l) => l.text === NO_PERSON)!;
		const nick = out.labels.find((l) => l.text === 'Nick')!;
		expect(own).toBeTruthy();
		expect(Math.abs(own.x - 500)).toBeLessThan(Math.abs(nick.x - 500) + 1);
	});
	it('stands the places on one floor', () => {
		const out = fieldLayout('places', input(items));
		expect(out.floor).toBeTruthy();
		for (const p of Object.values(out.points)) expect(p.y).toBeLessThan(out.floor!.y);
		expect(out.labels.map((l) => l.text)).toEqual(['Café Rosa', 'No place']);
	});
	it('shrinks a crowded field to fit', () => {
		const crowd = Array.from({ length: 400 }, (_, i) => taskItem(`x${i}`, (i % 4) as Ring, { thread_id: i % 2 ? 'bread' : 'garden' }));
		for (const lens of LENSES) {
			const out = fieldLayout(lens, input(crowd, { w: 700, h: 420 }));
			const ys = Object.values(out.points).map((p) => p.y);
			expect(Math.max(...ys) - Math.min(...ys)).toBeLessThan(420 + 40);
		}
	});
	it('draws nothing with nothing to draw', () => {
		expect(fieldLayout('threads', input([]))).toEqual({ points: {}, labels: [] });
	});

	it('keeps names inside the field and off each other', () => {
		const box = { w: 300, h: 400 };
		const out = settleLabels(
			[
				{ key: 'a', text: 'Garden plan', x: 100, y: 100, tone: 'name' },
				{ key: 'b', text: 'Wedding toast', x: 110, y: 100, tone: 'name' },
				{ key: 'c', text: 'Repaint the hallway', x: 295, y: 200, tone: 'name' },
			],
			box,
		);
		const a = out.find((l) => l.key === 'a')!;
		const b = out.find((l) => l.key === 'b')!;
		// A narrow field draws names on 18px lines.
		expect(Math.abs(a.y - b.y) >= 18 || Math.abs(a.x - b.x) >= 60).toBe(true);
		const c = out.find((l) => l.key === 'c')!;
		expect(c.x + ('Repaint the hallway'.length * 6 + 8) / 2).toBeLessThanOrEqual(box.w);
	});

	it('keeps a name for every group on a crowded narrow field when there is room', () => {
		const box = { w: 327, h: 420 };
		const names = ['Plan the Lisbon trip', 'Kitchen remodel', 'Garden plan', 'Repaint the hallway', 'The car', 'Home insurance', 'Friday review', 'Wedding toast', 'Bike tune-up'];
		// Clouds bunched around the middle, as the threads layout does on a phone.
		const labels = names.map((text, i) => ({ key: `t${i}`, text, x: 120 + (i % 3) * 50, y: 150 + Math.floor(i / 3) * 40, thread: `t${i}`, tone: 'name' as const }));
		const out = settleLabels(labels, box);
		expect(out.length).toBe(names.length);
		for (const l of out) {
			expect(l.x - (l.text.length * 6 + 22) / 2).toBeGreaterThanOrEqual(0);
			expect(l.x + (l.text.length * 6 + 22) / 2).toBeLessThanOrEqual(box.w);
		}
	});
});
