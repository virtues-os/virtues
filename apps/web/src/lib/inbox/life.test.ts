import { describe, expect, it } from 'vitest';
import type { FieldPoint } from './graph';
import { CLUSTER_MAX, FIELD_H, FIELD_W, digest, layoutLife, newSince, sinceWords, trend, weekOf, type LifeProject } from './life';

const START = new Date(2026, 8, 21).getTime(); // a Monday
const day = (week: number, d = 0) => {
	const t = new Date(2026, 8, 21 + week * 7 + d);
	return `${t.getFullYear()}-${String(t.getMonth() + 1).padStart(2, '0')}-${String(t.getDate()).padStart(2, '0')}`;
};
const pt = (key: string, week: number, project: string | null, more: Partial<FieldPoint> = {}): FieldPoint => ({
	key,
	label: key,
	kind: 'Messages',
	day: day(week, 2),
	hour: 10,
	project,
	person: null,
	place: null,
	url: null,
	...more,
});

const projects: LifeProject[] = [
	{ id: 'garden', name: 'The new garden', color: '#74C489' },
	{ id: 'bread', name: 'Learning to bake bread', color: '#D4B45A' },
	{ id: 'quiet', name: 'A quiet project', color: '#76AEF2' },
];
const nick = { key: 'person:nick', name: 'Nick' };

/** An invented quarter: the garden busy late, bread steady, and loose moments, some with Nick. */
const points: FieldPoint[] = [
	...Array.from({ length: 40 }, (_, i) => pt(`g${i}`, 8 + (i % 4), 'garden', i % 3 === 0 ? { person: nick } : {})),
	...Array.from({ length: 12 }, (_, i) => pt(`b${i}`, i, 'bread')),
	...Array.from({ length: 20 }, (_, i) => pt(`s${i}`, 9 + (i % 3), null, i < 10 ? { person: nick } : {})),
	pt('old', 2, 'garden'),
];
const life = layoutLife({ points, items: [pt('item:t1', 0, 'bread', { day: null, item: 't1' })], projects, start: START, week: 11 });

describe('layoutLife', () => {
	it('puts a point in its week of the time bar', () => {
		expect(weekOf(pt('a', 0, null), START)).toBe(0);
		expect(weekOf(pt('a', 11, null), START)).toBe(11);
		expect(weekOf(pt('a', 12, null), START)).toBe(-1);
		expect(weekOf(pt('a', 0, null, { day: null }), START)).toBe(-1);
	});

	it('makes a cluster of each project with moments or Inbox things, busiest first', () => {
		expect(life.clusters.map((c) => c.id)).toEqual(['garden', 'bread']);
		const g = life.clusters[0];
		expect(g.n).toBe(40);
		expect(g.weekly.reduce((a, b) => a + b, 0)).toBe(41);
		expect(life.clusters[1].n).toBe(4);
	});

	it('gives an active project a place before it has anything in it', () => {
		const withQuiet = layoutLife({ points, items: [], projects: projects.map((p) => ({ ...p, active: p.id === 'quiet' })), start: START, week: 11 });
		expect(withQuiet.clusters.map((c) => [c.id, c.n])).toEqual([['garden', 40], ['bread', 4], ['quiet', 0]]);
	});

	it('keeps clusters apart and inside the field', () => {
		const [a, b] = life.clusters;
		expect(Math.hypot(a.x - b.x, a.y - b.y)).toBeGreaterThanOrEqual(a.r + b.r + 50);
		for (const c of life.clusters) {
			expect(c.x - c.r).toBeGreaterThanOrEqual(0);
			expect(c.x + c.r).toBeLessThanOrEqual(FIELD_W);
			expect(c.y + c.r).toBeLessThanOrEqual(FIELD_H);
		}
	});

	it('draws only the window, and gives every point a place', () => {
		expect(life.dots).toHaveLength(points.length);
		expect(life.dots.every(Boolean)).toBe(true);
		expect(life.dots[points.length - 1].on).toBe(false);
		expect(life.dots.filter((d) => d.on && !d.star)).toHaveLength(44);
		expect(life.unfiled).toBe(20);
	});

	it('puts a moment with no project outside every cluster, and one with Nick nearer the garden', () => {
		const stars = life.dots.filter((d) => d.on && d.star);
		expect(stars).toHaveLength(20);
		for (const s of stars) for (const c of life.clusters) expect(Math.hypot(s.x - c.x, s.y - c.y)).toBeGreaterThan(c.r);
		const g = life.clusters[0];
		const dist = (from: number, to: number) => {
			const ds = life.dots.slice(from, to);
			return ds.reduce((s, d) => s + Math.hypot(d.x - g.x, d.y - g.y), 0) / ds.length;
		};
		expect(dist(52, 62)).toBeLessThan(dist(62, 72));
	});

	it('lands the same point in the same place each time', () => {
		const again = layoutLife({ points, items: [], projects, start: START, week: 11 });
		expect(again.dots[60]).toEqual(life.dots[60]);
	});

	it('puts an Inbox thing inside its project', () => {
		const b = life.clusters[1];
		const m = life.marks[0];
		expect(Math.hypot(m.x - b.x, m.y - b.y)).toBeLessThanOrEqual(b.r);
	});

	it('names the person a project is most often with', () => {
		expect(life.people.map((p) => [p.name, p.project, p.n])).toEqual([['Nick', 'garden', 14]]);
	});

	it('draws at most CLUSTER_MAX moments in one cluster', () => {
		const many = Array.from({ length: CLUSTER_MAX + 50 }, (_, i) => pt(`m${i}`, 11, 'garden'));
		const big = layoutLife({ points: many, items: [], projects, start: START, week: 11 });
		expect(big.clusters[0].n).toBe(CLUSTER_MAX + 50);
		expect(big.dots.filter((d) => d.on)).toHaveLength(CLUSTER_MAX);
	});

	it('names a project growing, quieter or steady', () => {
		expect(trend([0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 6, 8], 11)).toBe('Growing');
		expect(trend([0, 0, 0, 0, 0, 0, 0, 8, 8, 8, 1, 1], 11)).toBe('Quieter');
		expect(trend([0, 0, 0, 0, 0, 0, 0, 4, 4, 4, 4, 4], 11)).toBe('Steady');
	});
});

describe('new since you last looked', () => {
	const seen = new Date(2026, 10, 30, 12).getTime();
	const pts = [
		pt('a', 9, 'garden', { day: '2026-11-30', hour: 9, label: 'Seed order', kind: 'Email' }),
		pt('b', 10, 'garden', { day: '2026-12-01', hour: 9, label: 'Seed order', kind: 'Email' }),
		pt('c', 10, 'garden', { day: '2026-12-02', hour: 8, label: 'Messages with Nick' }),
		pt('d', 10, null, { day: '2026-12-02', hour: 7, label: 'Run', kind: 'Workout' }),
		pt('e', 10, 'bread', { day: '2026-12-01', hour: 15, label: 'Bread class', kind: 'Calendar entry' }),
		pt('f', 10, 'bread', { day: '2026-11-30', hour: 13, label: 'Starter', kind: 'Note' }),
	];

	it('counts what happened after the mark, and nothing before there is one', () => {
		expect([...newSince(pts, seen)].sort()).toEqual([1, 2, 3, 4, 5]);
		expect(newSince(pts, null).size).toBe(0);
	});

	it('groups what is new by project, busiest first, loose last, and folds repeats', () => {
		const g = digest(pts, newSince(pts, seen));
		// A tie goes to the project with the newest thing.
		expect(g.map((x) => [x.project, x.n])).toEqual([['garden', 2], ['bread', 2], [null, 1]]);
		const garden = g.find((x) => x.project === 'garden')!;
		expect(garden.rows.map((r) => [r.label, r.like])).toEqual([['Messages with Nick', 1], ['Seed order', 1]]);
		const twice = digest(pts, new Set([0, 1]));
		expect(twice[0].rows).toEqual([{ i: 1, kind: 'Email', label: 'Seed order', like: 2 }]);
	});

	it('says since when in words', () => {
		const now = new Date(2026, 11, 3, 10).getTime();
		expect(sinceWords(new Date(2026, 11, 3, 8).getTime(), now)).toBe('today');
		expect(sinceWords(new Date(2026, 11, 2, 20).getTime(), now)).toBe('since yesterday');
		expect(sinceWords(new Date(2026, 10, 30).getTime(), now)).toMatch(/^since \w+day$/);
		expect(sinceWords(new Date(2026, 10, 1).getTime(), now)).toMatch(/^since Nov 1$/);
	});
});
