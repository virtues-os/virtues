/**
 * The invented life on Welcome's sheet: ten pieces of one person's week, and
 * the geometry of the five pictures they turn into. Every name, place and
 * value here is made up for this page.
 *
 * Coordinates are in the sheet's own 672 x 720 frame; WelcomeSheet scales
 * the frame to fit. The charts' wobble comes from a seeded generator, so the
 * sheet draws the same every time.
 */
import type { StartWith } from '$lib/settings/startWith';

export const SHEET_W = 672;
export const SHEET_H = 720;

/** The dinner photo: "People enjoying a candlelit dinner at a dimly lit
 *  restaurant" by Romain Gal (@wamstudio) on Unsplash, under the Unsplash
 *  License, https://unsplash.com/photos/UEjjO-aJtZ8 */
export const DINNER_PHOTO = '/onboarding/dinner.webp';

export type PieceId =
	| 'dinner'
	| 'invite'
	| 'text'
	| 'sleep'
	| 'heard'
	| 'hr'
	| 'map'
	| 'card'
	| 'mail'
	| 'reminder';

export interface Piece {
	id: PieceId;
	w: number;
	h: number;
	/** Where its center rests on the sheet, and its tilt in degrees. */
	x: number;
	y: number;
	r: number;
}

/** In the order they land. At rest they lie in three loose columns, tilted
 *  at most 1.5 degrees, with at least 15px between any two, so none covers
 *  another. */
export const PIECES: readonly Piece[] = [
	{ id: 'dinner', w: 216, h: 160, x: 364, y: 97, r: 1.5 },
	{ id: 'invite', w: 224, h: 72, x: 126, y: 60, r: -1 },
	{ id: 'text', w: 232, h: 72, x: 132, y: 238, r: 1 },
	{ id: 'sleep', w: 168, h: 96, x: 578, y: 84, r: 1 },
	{ id: 'heard', w: 248, h: 96, x: 536, y: 251, r: -1.5 },
	{ id: 'hr', w: 200, h: 96, x: 364, y: 371, r: -0.5 },
	{ id: 'map', w: 216, h: 144, x: 364, y: 635, r: 1.5 },
	{ id: 'card', w: 208, h: 72, x: 128, y: 420, r: -1 },
	{ id: 'mail', w: 232, h: 96, x: 544, y: 490, r: 1 },
	{ id: 'reminder', w: 224, h: 72, x: 126, y: 610, r: 0.5 },
];

/** How a piece leaves once it reaches its place in a picture: it shrinks
 *  into a dot, melts into what is drawn there, or turns into a point of
 *  light for the mark. */
export type Leave = 'shrink' | 'melt' | 'spark';

export interface Target {
	x: number;
	y: number;
	scale: number;
	leave: Leave;
}

const fx = (n: number) => Number(n.toFixed(1));

function seeded(seed: number) {
	let s = seed;
	return () => {
		s = (s * 16807) % 2147483647;
		return s / 2147483647;
	};
}

const rnd = seeded(23);

// ── Insights: every night as a dot by sleep length, in two rows ──────────

const sx = (h: number) => 216 + (h - 5) * 100;

export interface Dot {
	x: number;
	y: number;
	color: string;
	/** Seconds after the picture opens. */
	d: number;
}

function rowDots(vals: number[], cy: number, color: string, seedIdx: number): Dot[] {
	const pts = vals.map((h) => ({ x: sx(h) + (rnd() - 0.5) * 6, y: cy + (rnd() - 0.5) * 18, d: 0 }));
	// The dots appear outward from the one the piece shrank into.
	const s0 = pts[seedIdx];
	pts
		.map((q, i) => [Math.hypot(q.x - s0.x, q.y - s0.y), i] as const)
		.sort((a, b) => a[0] - b[0])
		.forEach(([, i], rank) => (pts[i].d = rank === 0 ? 0.55 : 0.62 + rank * 0.02));
	return pts.map((q) => ({ x: fx(q.x), y: fx(q.y), color, d: q.d }));
}

const walkDots = rowDots([7.5, 7.6, 7.6, 7.7, 7.7, 7.8, 7.8, 7.9, 7.9, 8.0, 8.1], 236, 'var(--color-foreground)', 5);
const otherDots = rowDots(
	[5.3, 5.4, 5.6, 6.8, 6.9, 6.9, 7.0, 7.0, 7.1, 7.1, 7.2, 7.2, 7.2, 7.3, 7.3, 7.4, 7.4, 7.5, 7.6],
	300,
	'var(--color-border-strong)',
	9,
);

const xa = sx(7.8);
const xb = sx(7.1);
export const strip = {
	dots: [...walkDots, ...otherDots],
	ticks: [5, 6, 7, 8, 9].map((h) => ({ x: sx(h), label: `${h} h` })),
	xa,
	xb,
	lx: xa + 8,
	bracket: `M ${xb} 284 V 268 H ${xa} V 252`,
};

const ly = (h: number) => 536 - (h - 5) * 14;
const lowVals = [
	7.1, 6.9, 7.3, 7.0, 7.4, 6.8, 7.2, 5.4, 5.2, 5.6, 6.7, 7.0, 7.3, 7.5, 7.1, 6.9, 7.2, 7.4, 7.0, 6.8, 7.3, 7.6, 7.1,
	7.2, 6.9, 7.4, 7.5, 7.0, 7.3, 7.2,
];
/** A month of nights, with the three short ones that began a hard week. */
export const low = {
	by: fx(ly(7.6)),
	bh: fx(ly(6.6) - ly(7.6)),
	dots: lowVals.map((h, i) => ({
		x: fx(40 + i * 20.4),
		y: fx(ly(h)),
		color: i >= 7 && i <= 9 ? 'var(--color-foreground)' : 'var(--color-border-strong)',
		d: Number((1.2 + i * 0.012).toFixed(3)),
	})),
};

// ── Owning my data outright: every piece gathers into the ∴ ──────────────

export const MARK_CENTER = [336, 228] as const;
const NODES = [
	[336, 193],
	[306, 245],
	[366, 245],
] as const;

const RING = PIECES.map((_, i) => {
	const a = ((-90 + (i * 360) / PIECES.length) * Math.PI) / 180;
	return [MARK_CENTER[0] + 150 * Math.cos(a), MARK_CENTER[1] + 150 * Math.sin(a)] as const;
});

const TURN = (150 * Math.PI) / 180;
/** One point per piece. Each starts where its piece shrank on the ring,
 *  turned back by the group's spin, and comes home to a node of the mark. */
export const sparks = RING.map(([x, y], i) => {
	const [nx, ny] = NODES[i % 3];
	const rx = x - MARK_CENTER[0];
	const ry = y - MARK_CENTER[1];
	const lx = MARK_CENTER[0] + rx * Math.cos(TURN) - ry * Math.sin(TURN);
	const lyy = MARK_CENTER[1] + rx * Math.sin(TURN) + ry * Math.cos(TURN);
	return { nx, ny, dx: fx(lx - nx), dy: fx(lyy - ny), d: Number((0.9 + i * 0.04).toFixed(2)) };
});

/** What the ownership picture says once the mark has formed. */
export const OWNED = ['Your server keeps your data.', 'Nobody sells it or builds a profile from it.'];

// ── A second brain that fills itself: projects on a week axis ─────────────

const wx = (w: number) => 332 + w * 42;

export const weeks = ['Sep 21', '28', 'Oct 5', '12', '19', '26', 'Nov 2', '9'].map((label, w) => ({
	label,
	x: wx(w),
	d: 0.05 + w * 0.02,
}));

function project(name: string, next: string, top: number, active: number[], evidence: string, d: number, dn: number) {
	const y = top + 12;
	const newest = active[active.length - 1];
	return {
		name,
		next,
		top,
		y,
		d,
		evidence,
		x1: wx(active[0]),
		x2: wx(newest),
		nx: wx(newest),
		ly: y + 24,
		dots: active.slice(0, -1).map((w, i) => ({ x: wx(w), d: d + 0.15 + i * 0.03 })),
		dn,
	};
}

export const projects = [
	project('Planning Lisbon in May', 'book the Alfama flat', 80, [3, 4, 5, 6, 7], 'Did you book Alfama yet?', 0.05, 0.55),
	project('Moving apartments', 'call the landlord Friday', 148, [0, 1, 2, 4, 5, 7], 'Reminder for Friday', 0.09, 0.59),
	project("Mom's seventieth", 'pick the restaurant', 216, [2, 4, 6, 7], 'Ask Maya at dinner Tuesday', 0.13, 0.63),
	project('Getting back to running', 'Saturday, river path', 284, [0, 1, 3, 4, 5, 6], '', 0.17, 0.5),
];

/** What the server picked up that is not on any project: the things one
 *  person can't keep in their head alongside everything they are working on.
 *  The week is Nick's, an invented person, so nothing reads as the viewer's. */
export const caught = [
	{ y: 440, icon: 'mynaui:microphone', what: 'Laundry before Sunday.', source: 'Nick told Sam on Saturday night.', d: 0.67 },
	{ y: 500, icon: 'mynaui:mail', what: 'Book the oil change.', source: 'The garage emailed on Oct 30.', d: 0.71 },
	{ y: 560, icon: 'mynaui:file-text', what: 'Renew the passport before Lisbon.', source: 'It runs out in June.', d: 0.75 },
	{ y: 620, icon: 'mynaui:chat', what: 'Text David back about Sunday.', source: 'He asked on Friday.', d: 0.79 },
];

// ── Knowing my normal: ninety days of resting heart rate, with life on it ─

const hx = (i: number) => 40 + (i * 552) / 89;
const hy = (v: number) => 296 - ((v - 52) / 14) * 144;

const rhr = Array.from({ length: 90 }, (_, i) => {
	let v = 60 + (rnd() - 0.5) * 1.2;
	if (i >= 14 && i <= 24) v += 3.6 * Math.sin(((i - 14) / 10) * Math.PI);
	if (i >= 44 && i <= 52) v -= 3.2 * Math.sin(((i - 44) / 8) * Math.PI);
	if (i >= 62) v = 60 - ((i - 62) / 27) * 4 + (rnd() - 0.5) * 0.6;
	return i === 89 ? 56 : v;
});

function pin(i: number, label: string, above: boolean, d: number) {
	const py = hy(rhr[i]);
	return above
		? { x: fx(hx(i)), py: fx(py), y1: fx(py - 4), y2: fx(py - 16), ty: fx(py - 20), label, d }
		: { x: fx(hx(i)), py: fx(py), y1: fx(py + 4), y2: fx(py + 16), ty: fx(py + 28), label, d };
}

export const hero = {
	by: fx(hy(62)),
	bh: fx(hy(58) - hy(62)),
	line: rhr.map((v, i) => `${fx(hx(i))},${fx(hy(v))}`).join(' '),
	ty: fx(hy(56)),
	tly: fx(hy(56) + 4),
	notes: [pin(19, 'Packing week', true, 0.8), pin(48, 'Week off', false, 0.9), pin(76, 'Back to running', false, 1.0)],
	dates: [
		{ x: 40, label: 'Aug 13', anchor: 'start' },
		{ x: fx(hx(30)), label: 'Sep 12', anchor: 'middle' },
		{ x: fx(hx(60)), label: 'Oct 12', anchor: 'middle' },
		{ x: 592, label: 'Nov 10', anchor: 'end' },
	],
};

// label, today's value, note, usual center, usual low, usual high, today's
// position, when the value appears.
const METRICS: [string, string, string, number, number, number, number, number][] = [
	['Sleep', '7 h 14', 'About usual', 0.5, 0.38, 0.62, 0.52, 0.59],
	['Heart rate variability', '61 ms', 'Above usual', 0.45, 0.33, 0.57, 0.78, 0.5],
	['Time outside', '1 h 40', 'Twice the usual', 0.3, 0.2, 0.4, 0.85, 0.54],
	['Spending this week', '$412', 'About usual', 0.5, 0.35, 0.65, 0.55, 0.63],
	['Time in meetings', '6 h 10', 'Below usual', 0.6, 0.48, 0.72, 0.3, 0.62],
	['Time with friends', '9 h', 'Above usual', 0.4, 0.28, 0.52, 0.72, 0.66],
];

export const tiles = METRICS.map(([label, value, note, c, lo, hi, today, dv], k) => {
	const X = 40 + (k % 3) * 208;
	const T = 360 + Math.floor(k / 3) * 164;
	const ty = (n: number) => T + 132 - n * 52;
	let n = 0;
	const vals = Array.from({ length: 90 }, (_, i) => {
		n = 0.7 * n + 0.3 * (rnd() - 0.5) * 0.6;
		let v = c + n;
		if (i > 83) v += (today - v) * ((i - 83) / 6);
		return Math.max(0.04, Math.min(0.96, v));
	});
	const tx = (i: number) => X + 2 + (i * 172) / 89;
	const d = 0.2 + k * 0.04;
	return {
		label,
		value,
		note,
		x: X,
		y: T,
		by: fx(ty(hi)),
		bh: fx(ty(lo) - ty(hi)),
		line: vals.map((v, i) => `${fx(tx(i))},${fx(ty(v))}`).join(' '),
		tx: fx(tx(89)),
		ty: fx(ty(vals[89])),
		d,
		dv,
		dt: d + 0.9,
	};
});

// ── A journal that writes itself: the day as a timeline, 30px an hour ────
// Sleep and transit are compressed, and an hour nothing explains is dashed.

type BlockKind = 'event' | 'muted' | 'unknown';

function block(label: string, time: string, y: number, h: number, kind: BlockKind, lit = 0) {
	return { label, time, y, h, ty: y + 12, kind, lit };
}

export const dayBlocks = [
	block('Sleep', 'to 7:40', 192, 24, 'muted'),
	block('Walk', '8:20-9:12', 236, 26, 'event', 0.55),
	block('', '9:12-10:12', 266, 26, 'unknown'),
	block('Café Rosa', '10:12-10:50', 296, 19, 'event', 0.59),
	block('Work', '11:00-17:30', 320, 195, 'event'),
	block('Transit', '17:30-19:00', 519, 20, 'muted'),
	block('Dinner', '19:30-22:45', 554, 98, 'event', 0.63),
	block('Sleep', '', 656, 24, 'muted'),
].map((b, i) => ({ ...b, d: 0.1 + i * 0.03 }));

// ── Where each piece goes in each picture ────────────────────────────────

const t = (x: number, y: number, scale: number, leave: Leave): Target => ({ x, y, scale, leave });

const ownership: Partial<Record<PieceId, Target>> = {};
PIECES.forEach((p, i) => (ownership[p.id] = t(RING[i][0], RING[i][1], 0.45, 'spark')));

const seedA = walkDots[5];
const seedB = otherDots[9];

/** The pieces each picture uses, in the order they set off. A piece not
 *  listed leaves the sheet. */
export const TARGETS: Record<StartWith, Partial<Record<PieceId, Target>>> = {
	days: {
		map: t(120, 249, 0.6, 'shrink'),
		card: t(120, 305, 0.6, 'shrink'),
		invite: t(120, 603, 0.6, 'shrink'),
		dinner: t(452, 284, 1.15, 'melt'),
	},
	numbers: {
		hr: t(72, 68, 0.5, 'melt'),
		sleep: t(80, 394, 0.45, 'melt'),
		card: t(80, 558, 0.45, 'melt'),
	},
	threads: {
		text: t(wx(7), 92, 0.6, 'shrink'),
		reminder: t(wx(7), 160, 0.6, 'shrink'),
		invite: t(wx(7), 228, 0.6, 'shrink'),
		heard: t(200, 462, 0.6, 'shrink'),
		mail: t(200, 522, 0.6, 'shrink'),
	},
	insights: {
		map: t(seedA.x, seedA.y, 0.5, 'shrink'),
		sleep: t(seedB.x, seedB.y, 0.5, 'shrink'),
	},
	ownership,
};
