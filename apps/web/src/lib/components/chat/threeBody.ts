/**
 * Three equal masses under Newtonian gravity, G = m = 1.
 *
 * The first arrangement is the figure-eight choreography (Chenciner and
 * Montgomery, 2000; numerics from Simó): three bodies chasing one another
 * round a single figure-eight, period ≈ 6.3259. It is a real solution and it
 * is stable, so left alone it holds — and any kick sends the system chaotic,
 * which is the point of letting someone throw a body. `ARRANGEMENTS` holds
 * it with three more exact starting states: Lagrange's triangle and Euler's
 * line, which are solutions that come apart with equal masses, and a close
 * pair with a third body circling it on a tilted orbit, which holds.
 *
 * Integration is kick-drift-kick leapfrog (symplectic, so energy does not
 * creep over a long watch) with a step that shrinks as the closest pair
 * closes in, plus a small softening so a near-collision cannot blow up.
 */

export type Vec3 = [number, number, number];

export interface Bodies {
	pos: [Vec3, Vec3, Vec3];
	vel: [Vec3, Vec3, Vec3];
}

export const FIGURE_EIGHT_PERIOD = 6.32591398;

const SOFTENING_SQ = 1e-4;
const MAX_STEP = 0.002;

export function figureEight(): Bodies {
	const x = 0.97000436;
	const y = -0.24308753;
	const vx = -0.93240737;
	const vy = -0.86473146;
	return {
		pos: [
			[x, y, 0],
			[0, 0, 0],
			[-x, -y, 0],
		],
		vel: [
			[-vx / 2, -vy / 2, 0],
			[vx, vy, 0],
			[-vx / 2, -vy / 2, 0],
		],
	};
}

/** Lagrange's solution: the bodies at the corners of an equilateral triangle, turning as one. */
export function lagrangeTriangle(): Bodies {
	const r = 1;
	// Each body is pulled toward the center by the other two: v² = 1 / (√3 r).
	const v = Math.sqrt(1 / (Math.sqrt(3) * r));
	const at = (a: number): Vec3 => [r * Math.cos(a), r * Math.sin(a), 0];
	const going = (a: number): Vec3 => [-v * Math.sin(a), v * Math.cos(a), 0];
	const angles = [Math.PI / 2, Math.PI / 2 + (2 * Math.PI) / 3, Math.PI / 2 + (4 * Math.PI) / 3];
	return { pos: [at(angles[0]), at(angles[1]), at(angles[2])], vel: [going(angles[0]), going(angles[1]), going(angles[2])] };
}
export const LAGRANGE_PERIOD = 2 * Math.PI * Math.sqrt(Math.sqrt(3));

const EULER_REACH = 1.1;

/** Euler's solution: the bodies in a line, the outer two circling the one at rest between them. */
export function eulerLine(): Bodies {
	const a = EULER_REACH;
	// An outer body is pulled by the middle one at `a` and the far one at `2a`: v² = 5 / (4a).
	const v = Math.sqrt(5 / (4 * a));
	return {
		pos: [
			[-a, 0, 0],
			[0, 0, 0],
			[a, 0, 0],
		],
		vel: [
			[0, -v, 0],
			[0, 0, 0],
			[0, v, 0],
		],
	};
}
export const EULER_PERIOD = (2 * Math.PI * EULER_REACH) / Math.sqrt(5 / (4 * EULER_REACH));

const PAIR_GAP = 0.36;
const PAIR_DISTANCE = 2.1;
const PAIR_TILT = 0.5;

/**
 * A close pair with the third body circling it: the pair turns about its own
 * middle, and the pair and the third body turn about the middle of all three
 * on an orbit tilted out of the pair's plane. The outer orbit is about six
 * times the pair's width, which is wide enough to hold.
 */
export function pairAndThird(): Bodies {
	const out = Math.sqrt(3 / PAIR_DISTANCE);
	const dir: Vec3 = [0, Math.cos(PAIR_TILT), Math.sin(PAIR_TILT)];
	const inner = Math.sqrt(1 / (2 * PAIR_GAP));
	const middle = -PAIR_DISTANCE / 3;
	const drift: Vec3 = [(-out / 3) * dir[0], (-out / 3) * dir[1], (-out / 3) * dir[2]];
	return {
		pos: [
			[middle - PAIR_GAP / 2, 0, 0],
			[middle + PAIR_GAP / 2, 0, 0],
			[(2 * PAIR_DISTANCE) / 3, 0, 0],
		],
		vel: [
			[drift[0], drift[1] - inner, drift[2]],
			[drift[0], drift[1] + inner, drift[2]],
			[((2 * out) / 3) * dir[0], ((2 * out) / 3) * dir[1], ((2 * out) / 3) * dir[2]],
		],
	};
}
export const PAIR_PERIOD = 2 * Math.PI * Math.sqrt(PAIR_DISTANCE ** 3 / 3);

export interface Arrangement {
	id: string;
	start(): Bodies;
	/** One turn of it, in time units. */
	period: number;
	/** What the figure's caption says while it is left alone. */
	caption: string;
	/** What an image description calls it. */
	label: string;
}

/** The starting states the figure steps through, the figure-eight first. */
export const ARRANGEMENTS: readonly Arrangement[] = [
	{
		id: 'eight',
		start: figureEight,
		period: FIGURE_EIGHT_PERIOD,
		caption: 'Three equal masses, one figure-eight orbit (Chenciner and Montgomery, 2000). It holds.',
		label: 'Three equal masses orbiting one another in a figure-eight',
	},
	{
		id: 'triangle',
		start: lagrangeTriangle,
		period: LAGRANGE_PERIOD,
		caption: 'Lagrange’s triangle (1772). With equal masses it cannot hold, and it comes apart in a few turns.',
		label: 'Three equal masses at the corners of a turning triangle',
	},
	{
		id: 'line',
		start: eulerLine,
		period: EULER_PERIOD,
		caption: 'Euler’s line (1767). Two bodies circle a third at rest, until the smallest error tips it.',
		label: 'Three equal masses in a turning line',
	},
	{
		id: 'pair',
		start: pairAndThird,
		period: PAIR_PERIOD,
		caption: 'A close pair and a third body circling it on a tilted orbit. This one holds.',
		label: 'A close pair of masses with a third circling them',
	},
];

function accelerations(pos: Bodies["pos"]): { acc: [Vec3, Vec3, Vec3]; minDist: number } {
	const acc: [Vec3, Vec3, Vec3] = [
		[0, 0, 0],
		[0, 0, 0],
		[0, 0, 0],
	];
	let minDist = Infinity;
	for (let i = 0; i < 3; i++) {
		for (let j = i + 1; j < 3; j++) {
			const dx = pos[j][0] - pos[i][0];
			const dy = pos[j][1] - pos[i][1];
			const dz = pos[j][2] - pos[i][2];
			const r2 = dx * dx + dy * dy + dz * dz;
			minDist = Math.min(minDist, Math.sqrt(r2));
			const s = r2 + SOFTENING_SQ;
			const inv = 1 / (s * Math.sqrt(s));
			acc[i][0] += dx * inv;
			acc[i][1] += dy * inv;
			acc[i][2] += dz * inv;
			acc[j][0] -= dx * inv;
			acc[j][1] -= dy * inv;
			acc[j][2] -= dz * inv;
		}
	}
	return { acc, minDist };
}

/** Advance the system by `duration` time units, in place. */
export function advance(b: Bodies, duration: number): void {
	let left = duration;
	let { acc, minDist } = accelerations(b.pos);
	// A cap on work per call: a very close pass would otherwise stall a frame.
	for (let n = 0; left > 1e-12 && n < 20000; n++) {
		const dt = Math.min(left, MAX_STEP, 0.02 * minDist ** 1.5 + 1e-5);
		for (let i = 0; i < 3; i++) {
			for (let k = 0; k < 3; k++) {
				b.vel[i][k] += 0.5 * dt * acc[i][k];
				b.pos[i][k] += dt * b.vel[i][k];
			}
		}
		({ acc, minDist } = accelerations(b.pos));
		for (let i = 0; i < 3; i++) {
			for (let k = 0; k < 3; k++) b.vel[i][k] += 0.5 * dt * acc[i][k];
		}
		left -= dt;
	}
}

/** Total energy, kinetic plus (softened) potential. */
export function energy(b: Bodies): number {
	let e = 0;
	for (let i = 0; i < 3; i++) {
		const [vx, vy, vz] = b.vel[i];
		e += 0.5 * (vx * vx + vy * vy + vz * vz);
	}
	for (let i = 0; i < 3; i++) {
		for (let j = i + 1; j < 3; j++) {
			const dx = b.pos[j][0] - b.pos[i][0];
			const dy = b.pos[j][1] - b.pos[i][1];
			const dz = b.pos[j][2] - b.pos[i][2];
			e -= 1 / Math.sqrt(dx * dx + dy * dy + dz * dz + SOFTENING_SQ);
		}
	}
	return e;
}

export function centerOfMass(b: Bodies): Vec3 {
	return [
		(b.pos[0][0] + b.pos[1][0] + b.pos[2][0]) / 3,
		(b.pos[0][1] + b.pos[1][1] + b.pos[2][1]) / 3,
		(b.pos[0][2] + b.pos[1][2] + b.pos[2][2]) / 3,
	];
}
