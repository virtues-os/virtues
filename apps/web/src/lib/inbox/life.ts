/**
 * The Graph's layout: each project is a cluster of its moments from a four
 * week window, sized by how many it has, and what is in no project sits as
 * stars in the space between the clusters, near the projects it shares a
 * person or a place with. Inbox things sit inside their project's cluster,
 * and the person each project is most often with sits beside it.
 *
 * Everything is placed in a 980 by 640 field. The view scales the field to
 * fit. Placement is seeded by each point's key, so the same record lands in
 * the same spot each time the page is drawn.
 */
import type { FieldPoint } from './graph';

export const FIELD_W = 980;
export const FIELD_H = 640;
/** The weeks the time bar covers, oldest first. */
export const WEEKS = 12;
/** The weeks a window shows. */
export const WINDOW = 4;
/** At most this many moments are drawn in one cluster. The count still says how many there are. */
export const CLUSTER_MAX = 360;
/** At most this many stars are drawn in a window. */
export const STARS_MAX = 600;
/** At most this many people are named on the field. */
export const PEOPLE_MAX = 8;

const WEEK_MS = 7 * 86_400_000;
const GOLDEN = Math.PI * (3 - Math.sqrt(5));
const CX = FIELD_W / 2;
const CY = FIELD_H / 2;

export function hash(s: string): number {
	let h = 2166136261;
	for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
	return h | 0;
}

/** A random stream seeded by a key. */
export function rng(key: string | number): () => number {
	let seed = typeof key === 'number' ? key | 0 : hash(key);
	return () => {
		seed = (seed + 0x6d2b79f5) | 0;
		let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
		t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
}

export interface LifeProject {
	id: string;
	name: string;
	color: string;
	/** An active project gets a place even with nothing in it yet. */
	active?: boolean;
}

export interface LifeInput {
	/** The moments, from `skyPoints`. Points with no day are left out. */
	points: FieldPoint[];
	/** The Inbox's things, as points with `item` set. Each is drawn as a mark. */
	items: FieldPoint[];
	/** Every project a point may be in, in the owner's order. */
	projects: LifeProject[];
	/** The Monday the time bar starts on, local midnight in ms. */
	start: number;
	/** The last week of the window, 0 to WEEKS - 1. */
	week: number;
}

export interface LifeCluster extends LifeProject {
	x: number;
	y: number;
	r: number;
	/** Moments in the window. */
	n: number;
	/** Moments in each of the WEEKS weeks. */
	weekly: number[];
}

export interface LifeDot {
	/** The point's index in `input.points`. */
	i: number;
	x: number;
	y: number;
	/** In no project. */
	star: boolean;
	/** Drawn in this window. */
	on: boolean;
	/** 0 to 1, seeded by the point, for a little variety in size and alpha. */
	j: number;
}

export interface LifeMark {
	/** The point's index in `input.items`. */
	i: number;
	x: number;
	y: number;
}

export interface LifePerson {
	key: string;
	name: string;
	/** The project it stands beside. */
	project: string;
	/** Moments with them in that project in the window. */
	n: number;
	x: number;
	y: number;
}

export interface Life {
	clusters: LifeCluster[];
	dots: LifeDot[];
	marks: LifeMark[];
	people: LifePerson[];
	/** Moments in no project in the window. */
	unfiled: number;
}

/** The week a point falls in, 0 for the first of the time bar, or -1 outside it. */
export function weekOf(p: FieldPoint, start: number): number {
	if (!p.day) return -1;
	const [y, m, d] = p.day.split('-').map(Number);
	const k = Math.floor((new Date(y, m - 1, d).getTime() - start + 3_600_000 * 2) / WEEK_MS);
	return k >= 0 && k < WEEKS ? k : -1;
}

export const inWindow = (wk: number, week: number) => wk > week - WINDOW && wk <= week;

/** Growing, Quieter or Steady, from the last two weeks of the window against the three before. */
export function trend(weekly: number[], week: number): string {
	const sum = (a: number, b: number) => weekly.slice(Math.max(0, a), Math.max(0, b)).reduce((x, y) => x + y, 0);
	const now = sum(week - 1, week + 1);
	const before = sum(week - 4, week - 1);
	if (now > before * 1.35 + 1) return 'Growing';
	if (now < before * 0.65) return 'Quieter';
	return 'Steady';
}

const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v));
/** About half the width of a project's name chip, in the field's units. */
const labelHalf = (name: string) => Math.min(130, name.length * 3.4 + 18);

export function layoutLife({ points, items, projects, start, week }: LifeInput): Life {
	const index = new Map(projects.map((p, k) => [p.id, k]));
	const wk = points.map((p) => weekOf(p, start));
	const proj = points.map((p) => (p.project != null ? (index.get(p.project) ?? -1) : -1));

	// Each project's weekly counts. The cluster's place is chosen from the
	// whole time bar, so it holds still while the window moves.
	const weekly = projects.map(() => new Array<number>(WEEKS).fill(0));
	points.forEach((_, i) => {
		if (wk[i] >= 0 && proj[i] >= 0) weekly[proj[i]][wk[i]]++;
	});
	const itemProj = items.map((p) => (p.project != null ? (index.get(p.project) ?? -1) : -1));
	const total = weekly.map((w) => w.reduce((a, b) => a + b, 0));
	const shown = projects.map((p, k) => p.active || total[k] > 0 || itemProj.includes(k));

	const order = projects.map((_, k) => k).filter((k) => shown[k]).sort((a, b) => total[b] - total[a] || a - b);
	const cl: LifeCluster[] = new Array(projects.length);
	order.forEach((k, j) => {
		const f = Math.sqrt((j + 0.5) / order.length);
		const a = j * GOLDEN + 0.6;
		const n = weekly[k].reduce((s, c, w) => s + (inWindow(w, week) ? c : 0), 0);
		cl[k] = {
			...projects[k],
			x: CX + Math.cos(a) * 330 * f,
			y: CY + Math.sin(a) * 215 * f,
			r: Math.min(130, 8 + Math.sqrt(Math.min(n, CLUSTER_MAX * 2)) * 4.4),
			n,
			weekly: weekly[k],
		};
	});
	const anchors = order.map((k) => [cl[k].x, cl[k].y]);
	// Each cluster keeps a box clear for its dots and the name above them.
	const half = (c: LifeCluster) => Math.max(c.r, labelHalf(c.name)) + 8;
	for (let it = 0; it < 160; it++) {
		for (let a = 0; a < order.length; a++) {
			for (let b = a + 1; b < order.length; b++) {
				const p = cl[order[a]];
				const q = cl[order[b]];
				const dx = q.x - p.x;
				const dy = q.y - p.y;
				const ox = half(p) + half(q) - Math.abs(dx);
				const oy = p.r + q.r + 40 - Math.abs(dy);
				if (ox <= 0 || oy <= 0) continue;
				// Push apart along the axis that overlaps least.
				if (ox * 0.6 < oy) {
					const s = (ox / 2) * (dx < 0 ? -1 : 1);
					p.x -= s;
					q.x += s;
				} else {
					const s = (oy / 2) * (dy < 0 ? -1 : 1);
					p.y -= s;
					q.y += s;
				}
			}
		}
		order.forEach((k, j) => {
			const c = cl[k];
			c.x += (anchors[j][0] - c.x) * 0.03;
			c.y += (anchors[j][1] - c.y) * 0.03;
			c.x = clamp(c.x, half(c) + 20, FIELD_W - half(c) - 20);
			c.y = clamp(c.y, c.r + 70, FIELD_H - c.r - 30);
		});
	}
	const clusters = order.map((k) => cl[k]);

	// Which projects each person and place turns up in, so a star can sit near them.
	const near = new Map<string, Map<number, number>>();
	points.forEach((p, i) => {
		if (proj[i] < 0 || wk[i] < 0) return;
		for (const s of [p.person, p.place]) {
			if (!s) continue;
			const m = near.get(s.key) ?? new Map<number, number>();
			m.set(proj[i], (m.get(proj[i]) ?? 0) + 1);
			near.set(s.key, m);
		}
	});

	const clear = (x: number, y: number): [number, number] => {
		for (const c of clusters) {
			let dx = x - c.x;
			const dy = y - c.y;
			if (Math.hypot(dx, dy) < 1e-6) dx = 1;
			const d = Math.hypot(dx, dy);
			if (d < c.r + 7) {
				x = c.x + (dx / d) * (c.r + 7);
				y = c.y + (dy / d) * (c.r + 7);
			}
		}
		return [clamp(x, 30, FIELD_W - 30), clamp(y, 28, FIELD_H - 28)];
	};
	const weighted = (m: Map<number, number>, u: number) => {
		const all = [...m].filter(([k]) => cl[k]);
		const sum = all.reduce((s, [, c]) => s + c, 0);
		let acc = 0;
		for (const [k, c] of all) {
			acc += c / sum;
			if (u <= acc) return cl[k];
		}
		return all.length ? cl[all[all.length - 1][0]] : null;
	};
	const sizes = new Map(order.map((k) => [k, cl[k].n + 6]));

	const dots: LifeDot[] = new Array(points.length);
	// Moments in each cluster, newest in the middle.
	const members = projects.map(() => [] as number[]);
	const stars: number[] = [];
	points.forEach((_, i) => {
		if (wk[i] < 0 || !inWindow(wk[i], week)) return;
		if (proj[i] >= 0 && cl[proj[i]]) members[proj[i]].push(i);
		else stars.push(i);
	});
	const jit = (i: number) => rng(points[i].key)();
	const sample = (list: number[], max: number) =>
		list.length <= max ? list : list.map((i) => [i, hash(`s${points[i].key}`)] as const).sort((a, b) => a[1] - b[1]).slice(0, max).map(([i]) => i);

	order.forEach((k) => {
		const c = cl[k];
		const mine = sample(members[k], CLUSTER_MAX);
		const g = rng(`cluster:${c.id}:${week}`);
		const n = Math.max(1, mine.length);
		const k1 = g() * 6.28;
		const k2 = g() * 6.28;
		const sq = 0.82 + g() * 0.3;
		const at: [number, number][] = [];
		for (let s = 0; s < n; s++) {
			const a = s * 2.39996 + g() * 0.35;
			const f = Math.sqrt((s + 0.5) / n);
			const bend = 1 + 0.16 * Math.sin(2 * a + k1) + 0.1 * Math.sin(3 * a + k2);
			at.push([c.x + Math.cos(a) * c.r * f * bend + (g() - 0.5) * 3.2, c.y + Math.sin(a) * c.r * f * bend * sq + (g() - 0.5) * 3.2]);
		}
		at.sort((p, q) => Math.hypot(p[0] - c.x, p[1] - c.y) - Math.hypot(q[0] - c.x, q[1] - c.y));
		mine
			.slice()
			.sort((a, b) => wk[b] - wk[a] || points[b].hour - points[a].hour)
			.forEach((i, s) => {
				dots[i] = { i, x: at[s][0], y: at[s][1], star: false, on: true, j: jit(i) };
			});
	});

	for (const i of sample(stars, STARS_MAX)) {
		const p = points[i];
		const h = rng(`star:${p.key}`);
		const like = new Map<number, number>();
		for (const s of [p.person, p.place]) {
			for (const [k, c] of (s && near.get(s.key)) || []) like.set(k, (like.get(k) ?? 0) + c);
		}
		let xy: [number, number];
		const p1 = like.size ? weighted(like, h()) : null;
		if (!p1) {
			xy = clear(40 + h() * (FIELD_W - 80), 36 + h() * (FIELD_H - 72));
		} else if (h() < 0.34 && sizes.size > 1) {
			// Between two projects: the one it is like and another.
			const others = new Map([...sizes].filter(([k]) => cl[k] !== p1));
			const p2 = weighted(others, h()) ?? p1;
			const t = 0.25 + 0.5 * h();
			const nx = -(p2.y - p1.y);
			const ny = p2.x - p1.x;
			const nl = Math.hypot(nx, ny) || 1;
			const off = (h() - 0.5) * 46;
			xy = clear(p1.x + (p2.x - p1.x) * t + (nx / nl) * off, p1.y + (p2.y - p1.y) * t + (ny / nl) * off);
		} else {
			const a = h() * Math.PI * 2;
			const d = p1.r + 8 + Math.pow(h(), 1.7) * (p1.r * 1.3 + 46);
			xy = clear(p1.x + Math.cos(a) * d, p1.y + Math.sin(a) * d);
		}
		dots[i] = { i, x: xy[0], y: xy[1], star: true, on: true, j: jit(i) };
	}

	// Everything else keeps a place, so it can fade in from there when the window moves.
	points.forEach((p, i) => {
		if (dots[i]) return;
		const c = proj[i] >= 0 ? cl[proj[i]] : null;
		const h = rng(`rest:${p.key}`);
		dots[i] = c
			? { i, x: c.x + (h() - 0.5) * c.r, y: c.y + (h() - 0.5) * c.r, star: false, on: false, j: h() }
			: { i, x: 40 + h() * (FIELD_W - 80), y: 36 + h() * (FIELD_H - 72), star: true, on: false, j: h() };
	});

	const marks: LifeMark[] = items.map((p, i) => {
		const c = itemProj[i] >= 0 ? cl[itemProj[i]] : null;
		if (c) {
			const a = i * 2.39996;
			const rr = Math.min(c.r * 0.62, 8 + (i % 4) * 9);
			return { i, x: c.x + Math.cos(a) * rr, y: c.y + Math.sin(a) * rr };
		}
		const h = rng(`item:${p.key}`);
		const [x, y] = clear(CX + (h() - 0.5) * 360, CY + (h() - 0.5) * 220);
		return { i, x, y: Math.max(90, y) };
	});

	// The person each project is most often with, the busiest first.
	const counts = new Map<string, { key: string; name: string; k: number; n: number }>();
	points.forEach((p, i) => {
		if (!p.person?.name || proj[i] < 0 || !cl[proj[i]] || !inWindow(wk[i], week)) return;
		const id = `${p.person.key}|${proj[i]}`;
		const e = counts.get(id) ?? { key: p.person.key, name: p.person.name, k: proj[i], n: 0 };
		e.n++;
		counts.set(id, e);
	});
	const named = new Set<string>();
	const besides = new Map<number, number>();
	const people: LifePerson[] = [];
	for (const e of [...counts.values()].sort((a, b) => b.n - a.n || a.name.localeCompare(b.name))) {
		if (people.length >= PEOPLE_MAX || e.n < 2 || named.has(e.key) || (besides.get(e.k) ?? 0) >= 2) continue;
		named.add(e.key);
		besides.set(e.k, (besides.get(e.k) ?? 0) + 1);
		const c = cl[e.k];
		const a = (Math.abs(hash(e.key)) % 628) / 100;
		people.push({ key: e.key, name: e.name, project: c.id, n: e.n, x: c.x + Math.cos(a) * (c.r + 34), y: c.y + Math.sin(a) * (c.r + 30) });
	}

	return { clusters, dots, marks, people, unfiled: stars.length };
}

/** A point's time, local, in ms, or null for one with no day. */
export function pointMs(p: FieldPoint): number | null {
	if (!p.day) return null;
	const [y, m, d] = p.day.split('-').map(Number);
	return new Date(y, m - 1, d).getTime() + p.hour * 3_600_000;
}

/**
 * The points that happened after you last marked the field seen, by index.
 * With no mark yet nothing is new: the first visit sets the mark.
 */
export function newSince(points: FieldPoint[], seenAt: number | null): Set<number> {
	const out = new Set<number>();
	if (seenAt == null) return out;
	points.forEach((p, i) => {
		const t = pointMs(p);
		if (t != null && t > seenAt) out.add(i);
	});
	return out;
}

export interface DigestRow {
	/** The first point it stands for. */
	i: number;
	kind: string;
	label: string;
	/** How many new points share its kind and label. */
	like: number;
}

export interface DigestGroup {
	/** The project's id, or null for what is in no project. */
	project: string | null;
	n: number;
	rows: DigestRow[];
}

/**
 * What is new, by project, the busiest first (on a tie, the one with the
 * newest thing) and what is in no project last. Points with the same kind and label are one row, so ten emails
 * from one thread read once.
 */
export function digest(points: FieldPoint[], fresh: Set<number>, rowsMax = 4): DigestGroup[] {
	const groups = new Map<string | null, { n: number; rows: Map<string, DigestRow> }>();
	for (const i of [...fresh].sort((a, b) => (pointMs(points[b]) ?? 0) - (pointMs(points[a]) ?? 0))) {
		const p = points[i];
		const g = groups.get(p.project) ?? { n: 0, rows: new Map<string, DigestRow>() };
		g.n++;
		const key = `${p.kind}|${p.label}`;
		const row = g.rows.get(key);
		if (row) row.like++;
		else g.rows.set(key, { i, kind: p.kind, label: p.label, like: 1 });
		groups.set(p.project, g);
	}
	return [...groups]
		.map(([project, g]) => ({ project, n: g.n, rows: [...g.rows.values()].slice(0, rowsMax) }))
		.sort((a, b) => (a.project === null ? 1 : 0) - (b.project === null ? 1 : 0) || b.n - a.n);
}

/** "since Tuesday" within the last week, otherwise "since Nov 30". */
export function sinceWords(seenAt: number, now: number): string {
	const d = new Date(seenAt);
	const start = new Date(now);
	start.setHours(0, 0, 0, 0);
	if (seenAt >= start.getTime()) return 'today';
	if (seenAt >= start.getTime() - 86_400_000) return 'since yesterday';
	if (seenAt >= start.getTime() - 6 * 86_400_000) return `since ${d.toLocaleDateString(undefined, { weekday: 'long' })}`;
	return `since ${d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' })}`;
}
