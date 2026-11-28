/**
 * The Graph view's data and layouts, as plain functions so they can be
 * tested without a page.
 *
 * Every moment your server read into the sky weeks (a stay, a calendar
 * entry, a workout, a night's sleep) is a point, and every thing in the
 * Inbox is one more point drawn as a ring on top. The same points are laid
 * out four ways, in a cube about two units across, and the view moves each
 * point from where one layout puts it to where the next one does:
 *
 *   threads  a cloud for each thread, drawn out along an axis with a knot
 *            in it. A moment in no thread is dust: it lies between the
 *            threads its person or place also appears in, or loose in the
 *            middle when it shares neither
 *   time     two turns of a spiral over the weeks loaded, older lower
 *   people   a small cloud around each person, and one in the middle for
 *            what names nobody
 *   places   a column over each place, older at the bottom, on a floor
 *            that holds what names no place
 *
 * Positions come from a random stream seeded by each point's key, so a
 * point keeps its place when more weeks load around it.
 */
import type { SkyMoment, SkyWeek, TaskLink } from '$lib/api/client';
import { subjectOf } from './graph-links';
import { NO_PERSON, NO_PLACE, type InboxItem } from './items';

export const LENSES = ['threads', 'time', 'people', 'places'] as const;
export type Lens = (typeof LENSES)[number];
export const LENS_LABEL: Record<Lens, string> = { threads: 'Threads', time: 'Time', people: 'People', places: 'Places' };
/** How far each layout tips toward you, in radians. */
export const LENS_PITCH: readonly number[] = [0.2, 0.3, 0.55, 0.4];

/** The most people, and places, that get a cloud or a column of their own. The rest share one. */
export const HUBS = 8;
export const OTHER_PEOPLE = 'Other people';
export const OTHER_PLACES = 'Other places';

/** What a moment is, as the card's kicker names it. */
export const MOMENT_KIND: Record<SkyMoment['kind'], string> = { stay: 'Place', event: 'Calendar entry', workout: 'Workout', sleep: 'Sleep' };

/** A person or a place a point names. */
export interface Subject {
	key: string;
	name: string | null;
}

/** One point before it is laid out. */
export interface FieldPoint {
	/** `m:<date>|<id>` for a moment, `item:<key>` for an Inbox thing. */
	key: string;
	label: string;
	/** What it is, for the card's kicker. */
	kind: string;
	/** Its local day, `YYYY-MM-DD`, or null for now. */
	day: string | null;
	hour: number;
	thread: string | null;
	person: Subject | null;
	place: Subject | null;
	/** Where it opens, for a moment that has one record. */
	url: string | null;
	/** The Inbox thing it draws. */
	item?: string;
	/** A result or a question waiting on you. */
	ready?: boolean;
}

export interface FieldThread {
	id: string;
	name: string;
}

/** A name drawn on the field at a point in the layout's space. */
export interface FieldLabel {
	p: [number, number, number];
	text: string;
	serif: boolean;
	/** The thread it names, by index, so the view draws its color beside it. */
	thread?: number;
}

export interface Field {
	/** Every point, moments first, then the Inbox. */
	points: FieldPoint[];
	index: Map<string, number>;
	n: number;
	/** How many points are moments. The Inbox starts here. */
	n0: number;
	/** The threads that have a point, in the order given. */
	threads: FieldThread[];
	/** Each point's thread by index, or -1. */
	th: Int16Array;
	/** Each point's time, 0 at the start of the range to 1 at its end. */
	tt: Float32Array;
	/** Each point's person cloud and place column by index, or -1. */
	per: Int16Array;
	plc: Int16Array;
	sz: Float32Array;
	ph: Float32Array;
	/** How late each point sets off when the layout changes, 0 to 1. */
	dl: Float32Array;
	ready: Uint8Array;
	/** One position array per lens, x y z per point, in LENSES order. */
	lay: Float32Array[];
	/** Pairs of neighbors in one thread, as point indices, for the fine lines. */
	pairs: Int32Array;
	labels: FieldLabel[][];
	/** The range the time layouts cover, in ms. */
	start: number;
	end: number;
}

const TAU = Math.PI * 2;
const GOLDEN = Math.PI * (3 - Math.sqrt(5));

function hash(s: string): number {
	let h = 2166136261;
	for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
	return h | 0;
}

/** A random stream seeded by a key, with a Gaussian and a unit vector from it. */
function stream(key: string) {
	let seed = hash(key);
	const rnd = () => {
		seed = (seed + 0x6d2b79f5) | 0;
		let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
		t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
	const gs = () => {
		let u = 0;
		while (u === 0) u = rnd();
		return Math.sqrt(-2 * Math.log(u)) * Math.cos(TAU * rnd());
	};
	const unit = (): [number, number, number] => {
		const a = [gs(), gs(), gs()];
		const l = Math.hypot(a[0], a[1], a[2]) || 1;
		return [a[0] / l, a[1] / l, a[2] / l];
	};
	return { rnd, gs, unit };
}

const routeId = (url: string, kind: string) => url.match(new RegExp(`^/${kind}/([^/?#]+)`))?.[1] ?? null;

/** A local day and hour as ms. */
export function momentMs(day: string, hour: number): number {
	const [y, m, d] = day.split('-').map(Number);
	return new Date(y, m - 1, d).getTime() + hour * 3_600_000;
}

/**
 * The moments in sky weeks as points. A moment's thread is the first
 * thread the week files it under; its person and place are its first
 * links of each kind, or for the place its `place_id`.
 */
export function skyPoints(weeks: Iterable<SkyWeek>): FieldPoint[] {
	const out: FieldPoint[] = [];
	const seen = new Set<string>();
	for (const w of weeks) {
		const threadOf = new Map<string, string>();
		for (const th of w.threads) {
			const id = th.kind === 'thread' ? routeId(th.url, 'thread') : null;
			if (!id) continue;
			for (const m of th.moments) if (!threadOf.has(m)) threadOf.set(m, id);
		}
		for (const d of w.days) {
			for (const m of d.moments) {
				const id = `${d.date}|${m.id}`;
				if (seen.has(id)) continue;
				seen.add(id);
				const pl = m.links.find((l) => l.kind === 'person');
				const ql = m.links.find((l) => l.kind === 'place');
				const placeId = (ql && routeId(ql.url, 'place')) ?? m.place_id;
				out.push({
					key: `m:${id}`,
					label: m.label || MOMENT_KIND[m.kind],
					kind: MOMENT_KIND[m.kind],
					day: d.date,
					hour: m.start_hour,
					thread: threadOf.get(id) ?? null,
					person: pl ? { key: `person:${routeId(pl.url, 'person') ?? pl.url}`, name: pl.label || null } : null,
					place: placeId ? { key: `place:${placeId}`, name: ql?.label || (m.kind === 'stay' ? m.label : null) || null } : null,
					url: m.url,
				});
			}
		}
	}
	return out;
}

/** The threads the sky weeks file moments under, by the name each week gives them. */
export function skyThreads(weeks: Iterable<SkyWeek>): FieldThread[] {
	const out = new Map<string, FieldThread>();
	for (const w of weeks) {
		for (const th of w.threads) {
			const id = th.kind === 'thread' ? routeId(th.url, 'thread') : null;
			if (id && !out.has(id)) out.set(id, { id, name: th.label || 'Untitled thread' });
		}
	}
	return [...out.values()];
}

/** A result to accept, or a question for you. The view gives it the accent ripple. */
export function isReady(it: InboxItem): boolean {
	return it.kind === 'needs' && (it.task?.status === 'ready' || !!it.question);
}

/** The Inbox as points: each thing's thread, and the first person and place it is about. */
export function inboxPoints(items: InboxItem[], threadIdOf: (it: InboxItem) => string | null, nameOf: (link: TaskLink) => string): FieldPoint[] {
	const subject = (it: InboxItem, kind: 'person' | 'place'): Subject | null => {
		const link = subjectOf(it, kind, items);
		return link ? { key: `${kind}:${link.id}`, name: nameOf(link) } : null;
	};
	return items.map((it) => ({
		key: `item:${it.key}`,
		label: it.title,
		kind: it.kind,
		day: null,
		hour: 0,
		thread: threadIdOf(it),
		person: subject(it, 'person'),
		place: subject(it, 'place'),
		url: null,
		item: it.key,
		ready: isReady(it),
	}));
}

/** Where each place's column stands on the floor (x, z). */
const COLUMN_AT: readonly [number, number][] = [
	[0, 0],
	[0.5, -0.32],
	[0.32, 0.42],
	[-0.52, 0.3],
	[-0.3, -0.52],
	[-0.66, -0.12],
	[0.68, 0.18],
	[0.1, -0.68],
];

/** Where each person's cloud sits, around a ring. */
function hubAt(i: number, n: number): [number, number, number] {
	const a = (i / Math.max(1, n)) * TAU;
	return [Math.cos(a) * 0.72, Math.sin(i * 1.9) * 0.14, Math.sin(a) * 0.72];
}

/** The middle of each thread's cloud, spread over a sphere. */
function threadCenters(k: number): [number, number, number][] {
	if (k === 1) return [[0, 0, 0]];
	const r = k <= 3 ? 0.45 : 0.68;
	return Array.from({ length: k }, (_, i) => {
		const y = 1 - ((i + 0.5) / k) * 2;
		const rad = Math.sqrt(1 - y * y);
		const a = i * GOLDEN;
		return [Math.cos(a) * rad * r, y * r * 0.85, Math.sin(a) * rad * r];
	});
}

/** The subjects named most, the first `HUBS - 1` of them, or all of them when they fit. */
function hubs(points: FieldPoint[], pick: (p: FieldPoint) => Subject | null): { slot: Map<string, number>; names: string[]; other: boolean } {
	const count = new Map<string, { n: number; name: string | null }>();
	for (const p of points) {
		const s = pick(p);
		if (!s) continue;
		const c = count.get(s.key) ?? { n: 0, name: null };
		c.n += 1;
		c.name ??= s.name;
		count.set(s.key, c);
	}
	const ranked = [...count.entries()].sort((a, b) => b[1].n - a[1].n || a[0].localeCompare(b[0]));
	const other = ranked.length > HUBS;
	const own = other ? ranked.slice(0, HUBS - 1) : ranked;
	const slot = new Map<string, number>();
	own.forEach(([key], i) => slot.set(key, i));
	if (other) for (const [key] of ranked.slice(HUBS - 1)) slot.set(key, HUBS - 1);
	return { slot, names: own.map(([, c]) => c.name ?? ''), other };
}

export interface FieldInput {
	points: FieldPoint[];
	/** Every thread a point may name, in the order the legend lists them. */
	threads: FieldThread[];
	start: number;
	end: number;
	/** What a month is called on the spiral. */
	monthName?: (ms: number) => string;
}

const defaultMonth = (ms: number) => new Date(ms).toLocaleDateString(undefined, { month: 'short', year: 'numeric' });

export function buildField({ points: input, threads: known, start, end, monthName = defaultMonth }: FieldInput): Field {
	// Threads with a point, in the order given, then any the list did not name.
	const used = new Set(input.map((p) => p.thread).filter((t): t is string => !!t));
	const threads: FieldThread[] = known.filter((t) => used.has(t.id));
	for (const id of used) if (!threads.some((t) => t.id === id)) threads.push({ id, name: 'Untitled thread' });
	const tIndex = new Map(threads.map((t, i) => [t.id, i]));
	const K = threads.length;

	// Moments first, the loose ones then each thread's together, so a thread
	// draws in one color run and its fine lines join its own points. The
	// Inbox comes last, so it draws on top.
	const moments = input.filter((p) => !p.item);
	const inbox = input.filter((p) => !!p.item);
	const thOf = (p: FieldPoint) => (p.thread ? (tIndex.get(p.thread) ?? -1) : -1);
	moments.sort((a, b) => thOf(a) - thOf(b));
	const points = [...moments, ...inbox];
	const n = points.length;
	const n0 = moments.length;

	const people = hubs(points, (p) => p.person);
	const places = hubs(points, (p) => p.place);
	const nPeople = people.names.length + (people.other ? 1 : 0);
	const nPlaces = places.names.length + (places.other ? 1 : 0);

	const th = new Int16Array(n);
	const tt = new Float32Array(n);
	const per = new Int16Array(n);
	const plc = new Int16Array(n);
	const sz = new Float32Array(n);
	const ph = new Float32Array(n);
	const dl = new Float32Array(n);
	const ready = new Uint8Array(n);
	const span = Math.max(1, end - start);

	// Which threads each person and place turns up in, for the dust between them.
	const affinity = new Map<string, Map<number, number>>();
	const note = (s: Subject | null, k: number) => {
		if (!s || k < 0) return;
		const m = affinity.get(s.key) ?? new Map<number, number>();
		m.set(k, (m.get(k) ?? 0) + 1);
		affinity.set(s.key, m);
	};

	const rngs = points.map((p) => stream(p.key));
	points.forEach((p, i) => {
		const r = rngs[i];
		th[i] = thOf(p);
		tt[i] = p.item ? 0.975 + r.rnd() * 0.025 : Math.min(1, Math.max(0, ((p.day ? momentMs(p.day, p.hour) : end) - start) / span));
		per[i] = p.person ? (people.slot.get(p.person.key) ?? -1) : -1;
		plc[i] = p.place ? (places.slot.get(p.place.key) ?? -1) : -1;
		sz[i] = p.item ? 2 : 0.55 + Math.pow(r.rnd(), 3) * 1.5;
		ph[i] = r.rnd() * TAU;
		dl[i] = p.item ? r.rnd() * 0.5 : r.rnd();
		ready[i] = p.ready ? 1 : 0;
		note(p.person, th[i]);
		note(p.place, th[i]);
	});

	const ctr = threadCenters(K);
	const spread = Math.max(0.45, Math.min(1, Math.sqrt(8 / Math.max(1, K))));
	const shape = threads.map((t) => {
		const r = stream(`thread:${t.id}`);
		const u = r.unit();
		return { axis: r.unit(), knot: [u[0] * 0.13 * spread, u[1] * 0.13 * spread, u[2] * 0.13 * spread] };
	});
	const ring = Math.min(0.05, 0.4 / Math.max(1, K));

	const lay = LENSES.map(() => new Float32Array(n * 3));
	const set = (l: number, i: number, x: number, y: number, z: number) => {
		lay[l][i * 3] = x;
		lay[l][i * 3 + 1] = y;
		lay[l][i * 3 + 2] = z;
	};

	for (let i = 0; i < n; i++) {
		const { rnd, gs, unit } = rngs[i];
		const k = th[i];
		const p = points[i];
		const item = !!p.item;

		// Threads.
		if (k >= 0) {
			const c = ctr[k];
			const s = spread;
			if (item) set(0, i, c[0] + gs() * 0.05 * s, c[1] + gs() * 0.05 * s, c[2] + gs() * 0.05 * s);
			else if (rnd() < 0.18) {
				const kn = shape[k].knot;
				set(0, i, c[0] + kn[0] + gs() * 0.03 * s, c[1] + kn[1] + gs() * 0.03 * s, c[2] + kn[2] + gs() * 0.03 * s);
			} else {
				const a = shape[k].axis;
				const g = gs() * 0.2 * s;
				set(0, i, c[0] + a[0] * g + gs() * 0.06 * s, c[1] + a[1] * g + gs() * 0.06 * s, c[2] + a[2] * g + gs() * 0.06 * s);
			}
		} else {
			// Dust lies between the threads its person and place also turn up in.
			const near = new Map<number, number>();
			for (const s of [p.person, p.place]) for (const [t, c] of (s && affinity.get(s.key)) ?? []) near.set(t, (near.get(t) ?? 0) + c);
			const best = [...near.entries()].sort((a, b) => b[1] - a[1] || a[0] - b[0]);
			if (item) set(0, i, -0.12 + gs() * 0.12, 0.08 + gs() * 0.12, -0.15 + gs() * 0.12);
			else if (best.length >= 2) {
				const a = ctr[best[0][0]];
				const b = ctr[best[1][0]];
				const u = rnd();
				const bow = Math.sin(Math.PI * u) * 0.14;
				const x = a[0] + (b[0] - a[0]) * u;
				const y = a[1] + (b[1] - a[1]) * u;
				const z = a[2] + (b[2] - a[2]) * u;
				const l = Math.hypot(x, y, z) || 1;
				set(0, i, x + (x / l) * bow + gs() * 0.03, y + (y / l) * bow + gs() * 0.03, z + (z / l) * bow + gs() * 0.03);
			} else if (best.length === 1) {
				const c = ctr[best[0][0]];
				set(0, i, c[0] + gs() * 0.16, c[1] + gs() * 0.16, c[2] + gs() * 0.16);
			} else set(0, i, gs() * 0.5, gs() * 0.42, gs() * 0.5);
		}

		// Time: two turns of a spiral, so the same part of each half stacks.
		const a2 = tt[i] * 2 * TAU - Math.PI / 2;
		const r2 = 0.56 + (k >= 0 ? (k - (K - 1) / 2) * ring : gs() * 0.16) + gs() * 0.012;
		set(1, i, Math.cos(a2) * r2, (0.5 - tt[i]) * 1.45 + gs() * 0.012, Math.sin(a2) * r2);

		// People.
		if (per[i] >= 0) {
			const h = hubAt(per[i], nPeople);
			const d = unit();
			const rr = 0.03 + Math.abs(gs()) * 0.07;
			set(2, i, h[0] + d[0] * rr, h[1] + d[1] * rr, h[2] + d[2] * rr);
		} else set(2, i, gs() * 0.13, gs() * 0.13, gs() * 0.13);

		// Places.
		if (plc[i] >= 0) {
			const q = COLUMN_AT[plc[i]];
			set(3, i, q[0] + gs() * 0.03, 0.55 - tt[i] * 1.05, q[1] + gs() * 0.03);
		} else set(3, i, gs() * 0.5, 0.56 + rnd() * 0.01, gs() * 0.5);
	}

	// Fine lines: every fifth moment in a thread to its nearest in the threads layout.
	const M = lay[0];
	const d2 = (a: number, b: number) => {
		const x = M[a * 3] - M[b * 3];
		const y = M[a * 3 + 1] - M[b * 3 + 1];
		const z = M[a * 3 + 2] - M[b * 3 + 2];
		return x * x + y * y + z * z;
	};
	const pairs: number[] = [];
	for (let i = 0; i < n0; i += 5) {
		if (th[i] < 0) continue;
		let best = -1;
		let bd = Infinity;
		for (let j = i + 1; j < Math.min(i + 36, n0); j++) {
			if (th[j] !== th[i]) break;
			const d = d2(i, j);
			if (d < bd) {
				bd = d;
				best = j;
			}
		}
		if (best >= 0) pairs.push(i, best);
	}

	const marks = [0, 0.25, 0.5, 0.75, 1];
	const labels: FieldLabel[][] = [
		threads.map((t, i) => ({ p: [ctr[i][0], ctr[i][1] - 0.2 * spread, ctr[i][2]], text: t.name, serif: true, thread: i })),
		marks.map((q) => {
			const a = q * 2 * TAU - Math.PI / 2;
			return { p: [Math.cos(a) * 0.9, (0.5 - q) * 1.45, Math.sin(a) * 0.9], text: q === 1 ? 'Today' : monthName(start + q * span), serif: q === 1 };
		}),
		[
			...people.names.map((name, i) => {
				const h = hubAt(i, nPeople);
				return { p: [h[0] * 1.14, h[1] - 0.15, h[2] * 1.14] as [number, number, number], text: name || 'Someone', serif: true };
			}),
			...(people.other ? [{ p: hubAt(HUBS - 1, nPeople).map((v, j) => (j === 1 ? v - 0.15 : v * 1.14)) as [number, number, number], text: OTHER_PEOPLE, serif: false }] : []),
			{ p: [0, -0.24, 0], text: NO_PERSON, serif: false },
		],
		[
			...places.names.map((name, i) => ({ p: [COLUMN_AT[i][0], 0.66, COLUMN_AT[i][1]] as [number, number, number], text: name || 'A place', serif: true })),
			...(places.other ? [{ p: [COLUMN_AT[HUBS - 1][0], 0.66, COLUMN_AT[HUBS - 1][1]] as [number, number, number], text: OTHER_PLACES, serif: false }] : []),
			...(nPlaces > 0 && points.some((_, i) => plc[i] < 0) ? [{ p: [0.62, 0.62, 0.7] as [number, number, number], text: NO_PLACE, serif: false }] : []),
		],
	];

	return {
		points,
		index: new Map(points.map((p, i) => [p.key, i])),
		n,
		n0,
		threads,
		th,
		tt,
		per,
		plc,
		sz,
		ph,
		dl,
		ready,
		lay,
		pairs: Int32Array.from(pairs),
		labels,
		start,
		end,
	};
}

/**
 * The points closest to point `i`, closest first: in the same thread, then
 * naming the same person or place, then nearest in time. There are no
 * embeddings in the app, so nothing here is closeness in meaning.
 */
export function nearOf(f: Field, i: number, limit = 5): number[] {
	const me = f.points[i];
	const score = (j: number) => {
		const p = f.points[j];
		let s = 0;
		if (f.th[i] >= 0 && f.th[j] === f.th[i]) s += 4;
		if (me.person && p.person?.key === me.person.key) s += 2;
		if (me.place && p.place?.key === me.place.key) s += 2;
		return s;
	};
	const best: { j: number; s: number; d: number }[] = [];
	for (let j = 0; j < f.n; j++) {
		if (j === i) continue;
		const s = score(j);
		const d = Math.abs(f.tt[j] - f.tt[i]);
		const beats = (x: { s: number; d: number }) => s > x.s || (s === x.s && d < x.d);
		if (best.length < limit || beats(best[best.length - 1])) {
			let at = best.length;
			while (at > 0 && beats(best[at - 1])) at--;
			best.splice(at, 0, { j, s, d });
			if (best.length > limit) best.pop();
		}
	}
	return best.map((b) => b.j);
}
