/**
 * The Graph view's layouts, as plain functions so they can be tested
 * without a page.
 *
 * Every Inbox thing is a point. The same points are laid out four ways,
 * and the view moves each point from where one layout puts it to where the
 * next one does:
 *
 *   threads  a cloud for each thread, the largest in the middle, and one
 *            for what is in no thread
 *   time     four columns, Now, Today, This week and Later, read left to
 *            right; inside each, a thread's things sit together
 *   people   a cloud for each person a thing is about, around a cloud in
 *            the middle for what is about nobody
 *   places   a column over each place, standing on one floor, soonest at
 *            the top
 *
 * Inside a cloud the soonest things sit in the middle. Positions are in
 * pixels inside the box the caller gives.
 */
import type { TaskLink } from '$lib/api/client';
import { subjectOf } from './graph-links';
import { RINGS, type InboxItem, NO_PERSON, NO_PLACE, NO_THREAD } from './items';

export const LENSES = ['threads', 'time', 'people', 'places'] as const;
export type Lens = (typeof LENSES)[number];
export const LENS_LABEL: Record<Lens, string> = { threads: 'Threads', time: 'Time', people: 'People', places: 'Places' };


/** The distance between two points, center to center, before a crowded layout shrinks it. */
export const STEP = 18;
/** The smallest distance a crowded layout shrinks to. */
const MIN_STEP = 11;
/** Room above a cloud or a column for its name. */
const NAME_ROOM = 26;
/** The space kept between two clouds. */
const GAP = 20;
/** A sunflower's spacing: the nearest neighbors in it are about this many times `c` apart. */
const SUNFLOWER_NEIGHBOR = 1.77;
const GOLDEN = Math.PI * (3 - Math.sqrt(5));

export interface Point {
	x: number;
	y: number;
}

/** A name drawn on the field: a cloud's or a column's, or a heading on the time axis. */
export interface FieldLabel {
	key: string;
	text: string;
	x: number;
	y: number;
	/** The thread it names, so the view can draw the thread's color beside it. */
	thread?: string;
	/** The widest it may be drawn, for a column's name. */
	width?: number;
	/** `name` is a group's name; `axis` is a heading on the time axis. */
	tone: 'name' | 'axis';
}

export interface FieldLayout {
	points: Record<string, Point>;
	labels: FieldLabel[];
	/** The line the places stand on. */
	floor?: { x1: number; x2: number; y: number };
}

export interface FieldInput {
	items: InboxItem[];
	/** The thread a thing is drawn in, or null. */
	threadIdOf: (it: InboxItem) => string | null;
	/** The threads in the owner's order. A thread not listed comes after them. */
	threadOrder: readonly string[];
	threadName: (id: string) => string;
	/** What a person or a place is called. */
	nameOf: (link: TaskLink) => string;
	box: { w: number; h: number };
}

interface Group {
	key: string;
	name: string;
	thread?: string;
	rows: InboxItem[];
	/** Drawn in the middle of the field. */
	middle?: boolean;
}

/** Soonest first, then in the List's order. */
function soonest(rows: InboxItem[], order: Map<string, number>): InboxItem[] {
	return [...rows].sort((a, b) => a.ring - b.ring || (order.get(a.key) ?? 0) - (order.get(b.key) ?? 0));
}

/** The things grouped by thread, in the owner's order, then what is in no thread. */
export function threadGroups(input: Pick<FieldInput, 'items' | 'threadIdOf' | 'threadOrder' | 'threadName'>): Group[] {
	const by = new Map<string, InboxItem[]>();
	for (const it of input.items) {
		const id = input.threadIdOf(it) ?? '';
		by.set(id, [...(by.get(id) ?? []), it]);
	}
	const rank = (id: string) => {
		const at = input.threadOrder.indexOf(id);
		return id === '' ? Infinity : at < 0 ? input.threadOrder.length : at;
	};
	return [...by.keys()]
		.sort((a, b) => rank(a) - rank(b))
		.map((id) => ({ key: `thread:${id}`, name: id ? input.threadName(id) : NO_THREAD, thread: id || undefined, rows: by.get(id)! }));
}

function subjectGroups(input: FieldInput, kind: 'person' | 'place'): Group[] {
	const by = new Map<string, { link: TaskLink; rows: InboxItem[] }>();
	const none: InboxItem[] = [];
	for (const it of input.items) {
		const link = subjectOf(it, kind, input.items);
		if (!link) {
			none.push(it);
			continue;
		}
		const g = by.get(link.id) ?? { link, rows: [] };
		g.rows.push(it);
		by.set(link.id, g);
	}
	const named = [...by.values()]
		.map((g) => ({ key: `${kind}:${g.link.id}`, name: input.nameOf(g.link), rows: g.rows }))
		.sort((a, b) => a.name.localeCompare(b.name));
	const rest = none.length ? [{ key: `${kind}:`, name: kind === 'person' ? NO_PERSON : NO_PLACE, rows: none }] : [];
	return kind === 'person' ? [...rest.map((g) => ({ ...g, middle: true })), ...named] : [...named, ...rest];
}

// ── clouds ───────────────────────────────────────────────────────────────

/** A cloud's radius, for `n` points `step` apart. */
export function cloudRadius(n: number, step: number): number {
	return n <= 1 ? step / 2 : (step / SUNFLOWER_NEIGHBOR) * Math.sqrt(n - 0.5) + step / 2;
}

/**
 * `n` points in a sunflower around a center, the first nearest the middle.
 * The half step in the radius keeps the first two as far apart as the rest.
 */
export function sunflower(n: number, step: number, cx: number, cy: number): Point[] {
	const c = step / SUNFLOWER_NEIGHBOR;
	return Array.from({ length: n }, (_, k) => {
		const r = n === 1 ? 0 : c * Math.sqrt(k + 0.5);
		return { x: cx + r * Math.cos(k * GOLDEN), y: cy + r * Math.sin(k * GOLDEN) };
	});
}

/**
 * Circles placed one by one, each at the first spot along a spiral out from
 * the middle where it does not touch one already placed. The first is the
 * middle.
 */
export function packCircles(radii: number[], gap: number): Point[] {
	const out: Point[] = [];
	for (const r of radii) {
		if (out.length === 0) {
			out.push({ x: 0, y: 0 });
			continue;
		}
		let spot: Point = { x: 0, y: 0 };
		for (let t = 0; t < 20000; t++) {
			const ang = t * 0.12;
			const dist = t * 0.6;
			// A wide field has more room across than down, so the spiral is too.
			spot = { x: Math.cos(ang) * dist * 1.5, y: Math.sin(ang) * dist };
			const clear = out.every((q, i) => Math.hypot(q.x - spot.x, q.y - spot.y) >= radii[i] + r + gap);
			if (clear) break;
		}
		out.push(spot);
	}
	return out;
}

function cloudLayout(groups: Group[], input: FieldInput): FieldLayout {
	const { w, h } = input.box;
	const order = new Map(input.items.map((it, i) => [it.key, i]));
	// The largest cloud goes in the middle, unless one asks to be there.
	const ranked = [...groups].sort((a, b) => Number(!!b.middle) - Number(!!a.middle) || b.rows.length - a.rows.length);
	const attempt = (step: number) => {
		// A cloud keeps room above it for its name.
		const radii = ranked.map((g) => cloudRadius(g.rows.length, step) + NAME_ROOM / 2);
		const centers = packCircles(radii, GAP);
		let x1 = Infinity;
		let x2 = -Infinity;
		let y1 = Infinity;
		let y2 = -Infinity;
		centers.forEach((c, i) => {
			x1 = Math.min(x1, c.x - radii[i]);
			x2 = Math.max(x2, c.x + radii[i]);
			y1 = Math.min(y1, c.y - radii[i]);
			y2 = Math.max(y2, c.y + radii[i]);
		});
		return { step, radii, centers, x1, x2, y1, y2 };
	};
	let best = attempt(STEP);
	for (let i = 0; i < 6; i++) {
		const fit = Math.min(w / (best.x2 - best.x1 || 1), h / (best.y2 - best.y1 || 1));
		if (fit >= 1 || best.step <= MIN_STEP) break;
		best = attempt(Math.max(MIN_STEP, best.step * fit));
	}
	// The arrangement is centered in the box.
	const dx = w / 2 - (best.x1 + best.x2) / 2;
	const dy = h / 2 - (best.y1 + best.y2) / 2;
	const points: Record<string, Point> = {};
	const labels: FieldLabel[] = [];
	ranked.forEach((g, i) => {
		const cx = best.centers[i].x + dx;
		const cy = best.centers[i].y + dy + NAME_ROOM / 2;
		const spots = sunflower(g.rows.length, best.step, cx, cy);
		soonest(g.rows, order).forEach((it, k) => (points[it.key] = spots[k]));
		const r = cloudRadius(g.rows.length, best.step);
		labels.push({ key: g.key, text: g.name, x: cx, y: cy - r - 14, thread: g.thread, tone: 'name' });
	});
	return { points, labels };
}

// ── columns ──────────────────────────────────────────────────────────────

/**
 * Points in rows `across` wide, every other row set half a step over so the
 * rows nest. A short last row is centered.
 */
function rows(n: number, across: number, step: number): Point[] {
	const rise = step * 0.88;
	return Array.from({ length: n }, (_, i) => {
		const row = Math.floor(i / across);
		const inRow = Math.min(across, n - row * across);
		const col = i % across;
		const shift = row % 2 ? step / 4 : -step / 4;
		return { x: (col - (inRow - 1) / 2) * step + (inRow > 1 ? shift : 0), y: row * rise };
	});
}

const rowsHeight = (n: number, across: number, step: number) => (Math.ceil(n / across) - 1) * step * 0.88;

function timeLayout(input: FieldInput): FieldLayout {
	const { w, h } = input.box;
	const order = new Map(input.items.map((it, i) => [it.key, i]));
	const threads = threadGroups(input);
	const rank = new Map(threads.flatMap((g, gi) => g.rows.map((it) => [it.key, gi] as const)));
	const colW = w / RINGS.length;
	const columns = RINGS.map((_, ring) =>
		input.items
			.filter((it) => it.ring === ring)
			// A thread's things sit together, soonest first, then in the List's order.
			.sort(
				(a, b) =>
					(rank.get(a.key) ?? 0) - (rank.get(b.key) ?? 0) ||
					(a.task?.due_on ?? '9').localeCompare(b.task?.due_on ?? '9') ||
					(order.get(a.key) ?? 0) - (order.get(b.key) ?? 0),
			),
	);
	let step = STEP;
	let across = 1;
	let tallest = 0;
	for (let i = 0; i < 8; i++) {
		across = Math.max(1, Math.min(8, Math.floor((colW - 32) / step)));
		tallest = Math.max(0, ...columns.map((c) => (c.length ? rowsHeight(c.length, across, step) : 0)));
		const room = h - NAME_ROOM - 24;
		if (tallest <= room || step <= MIN_STEP) break;
		step = Math.max(MIN_STEP, step * Math.sqrt(room / tallest));
	}
	const top = Math.max(NAME_ROOM, (h - tallest) / 2);
	const points: Record<string, Point> = {};
	const labels: FieldLabel[] = [];
	columns.forEach((col, ring) => {
		const cx = colW * (ring + 0.5);
		rows(col.length, across, step).forEach((p, i) => (points[col[i].key] = { x: cx + p.x, y: top + p.y }));
		labels.push({ key: `time:${ring}`, text: RINGS[ring], x: cx, y: top - NAME_ROOM + 4, width: colW - 16, tone: 'axis' });
	});
	return { points, labels };
}

function placesLayout(input: FieldInput): FieldLayout {
	const { w, h } = input.box;
	const order = new Map(input.items.map((it, i) => [it.key, i]));
	const groups = subjectGroups(input, 'place');
	const colW = Math.min(240, w / Math.max(1, groups.length));
	const left = (w - colW * groups.length) / 2;
	const floor = h - NAME_ROOM;
	let step = STEP;
	let across = 1;
	for (let i = 0; i < 8; i++) {
		across = Math.max(1, Math.min(12, Math.floor((colW - 12) / step)));
		const tallest = Math.max(0, ...groups.map((g) => rowsHeight(g.rows.length, across, step)));
		const room = floor - step - 8;
		if (tallest <= room || step <= MIN_STEP) break;
		step = Math.max(MIN_STEP, step * Math.sqrt(room / tallest));
	}
	const points: Record<string, Point> = {};
	const labels: FieldLabel[] = [];
	groups.forEach((g, i) => {
		const cx = left + colW * (i + 0.5);
		// Rows fill from the floor up, the latest at the bottom, so the soonest end on top.
		const stack = soonest(g.rows, order).reverse();
		rows(stack.length, across, step).forEach((p, k) => (points[stack[k].key] = { x: cx + p.x, y: floor - step / 2 - p.y }));
		labels.push({ key: g.key, text: g.name, x: cx, y: floor + 14, width: colW - 8, tone: 'name' });
	});
	return { points, labels, floor: groups.length ? { x1: left, x2: left + colW * groups.length, y: floor } : undefined };
}

/** Where each thing goes in a layout, and the names drawn with it. */
export function fieldLayout(lens: Lens, input: FieldInput): FieldLayout {
	if (input.items.length === 0 || input.box.w <= 0 || input.box.h <= 0) return { points: {}, labels: [] };
	const out =
		lens === 'time' ? timeLayout(input) : lens === 'places' ? placesLayout(input) : cloudLayout(lens === 'people' ? subjectGroups(input, 'person') : threadGroups(input), input);
	return { ...out, labels: settleLabels(out.labels, input.box) };
}

/** Below this field width, names are drawn smaller (the view matches it). */
export const NARROW_FIELD = 480;

/** About how wide a label is drawn, in px: label text, padding and the thread's dot. */
export function labelWidth(l: FieldLabel, small = false): number {
	const text = l.text.length * (small ? 6 : 7) + 8 + (l.thread ? 14 : 0);
	return l.width ? Math.min(l.width, text) : text;
}

/**
 * Keep the names on a crowded field readable. Each is held inside the box.
 * One that would cover a name already placed tries other spots around its
 * group: a line or two above and below, then to the left and right. If no
 * spot is clear, it goes where it overlaps least, so every group keeps its
 * name; only a name with no room anywhere near is left out. Labels are
 * centered on their x and y, as the view draws them. A narrow field uses
 * the smaller size the view draws there.
 */
export function settleLabels(labels: FieldLabel[], box: { w: number; h: number }): FieldLabel[] {
	const small = box.w < NARROW_FIELD;
	const LINE = small ? 18 : 20;
	type Rect = { x0: number; x1: number; y0: number; y1: number };
	const placed: Rect[] = [];
	const out: FieldLabel[] = [];
	const overlap = (r: Rect) =>
		placed.reduce((sum, p) => sum + Math.max(0, Math.min(r.x1, p.x1) - Math.max(r.x0, p.x0)) * Math.max(0, Math.min(r.y1, p.y1) - Math.max(r.y0, p.y0)), 0);
	for (const l of labels) {
		const half = labelWidth(l, small) / 2;
		const clampX = (x: number) => Math.min(Math.max(x, half), Math.max(half, box.w - half));
		const clampY = (y: number) => Math.min(Math.max(y, LINE / 2), Math.max(LINE / 2, box.h - LINE / 2));
		const side = half + 12;
		const spots = [
			[l.x, l.y],
			[l.x, l.y - LINE],
			[l.x, l.y + LINE],
			[l.x, l.y - 2 * LINE],
			[l.x, l.y + 2 * LINE],
			[l.x - side, l.y],
			[l.x + side, l.y],
			[l.x - side, l.y + LINE],
			[l.x + side, l.y + LINE],
		].map(([x, y]) => {
			const cx = clampX(x);
			const cy = clampY(y);
			const r = { x0: cx - half, x1: cx + half, y0: cy - LINE / 2, y1: cy + LINE / 2 };
			return { x: cx, y: cy, r, cost: overlap(r) };
		});
		const clear = spots.find((p) => p.cost === 0);
		const best = clear ?? spots.reduce((a, b) => (b.cost < a.cost ? b : a));
		// With no clear spot, a name that would sit mostly on top of another is left out.
		if (!clear && best.cost > (best.r.x1 - best.r.x0) * LINE * 0.5) continue;
		placed.push(best.r);
		out.push({ ...l, x: best.x, y: best.y });
	}
	return out;
}
