import { describe, expect, it } from "vitest";
import {
	ARRANGEMENTS,
	EULER_PERIOD,
	FIGURE_EIGHT_PERIOD,
	LAGRANGE_PERIOD,
	PAIR_PERIOD,
	advance,
	centerOfMass,
	energy,
	eulerLine,
	figureEight,
	lagrangeTriangle,
	pairAndThird,
	type Bodies,
} from "./threeBody";

describe("three-body figure-eight", () => {
	it("closes on itself after one period", () => {
		const start = figureEight();
		const b = figureEight();
		advance(b, FIGURE_EIGHT_PERIOD);
		for (let i = 0; i < 3; i++) {
			for (let k = 0; k < 3; k++) {
				expect(Math.abs(b.pos[i][k] - start.pos[i][k])).toBeLessThan(5e-3);
			}
		}
	});

	it("holds its energy over ten orbits", () => {
		const b = figureEight();
		const e0 = energy(b);
		advance(b, FIGURE_EIGHT_PERIOD * 10);
		expect(Math.abs((energy(b) - e0) / e0)).toBeLessThan(1e-4);
	});
});

describe("the other arrangements", () => {
	const far = (b: Bodies) => Math.max(...b.pos.map((p) => Math.hypot(p[0], p[1], p[2])));

	it("start at rest as a whole, around their own middle", () => {
		for (const a of ARRANGEMENTS) {
			const b = a.start();
			for (let k = 0; k < 3; k++) {
				expect(Math.abs(b.vel[0][k] + b.vel[1][k] + b.vel[2][k])).toBeLessThan(1e-9);
				expect(Math.abs(centerOfMass(b)[k])).toBeLessThan(1e-9);
			}
		}
	});

	it("keeps Lagrange's triangle and Euler's line on their circles for one turn", () => {
		for (const [start, period, reach] of [
			[lagrangeTriangle, LAGRANGE_PERIOD, 1],
			[eulerLine, EULER_PERIOD, 1.1],
		] as const) {
			const b = start();
			advance(b, period);
			const first = start();
			for (let i = 0; i < 3; i++) {
				expect(Math.hypot(b.pos[i][0] - first.pos[i][0], b.pos[i][1] - first.pos[i][1])).toBeLessThan(0.05);
			}
			expect(far(b)).toBeCloseTo(reach, 1);
		}
	});

	it("keeps the pair and the third body together over ten outer turns, out of the plane", () => {
		const b = pairAndThird();
		let reach = 0;
		let lift = 0;
		for (let s = 0; s < 200; s++) {
			advance(b, (PAIR_PERIOD * 10) / 200);
			reach = Math.max(reach, far(b));
			lift = Math.max(lift, Math.abs(b.pos[2][2]));
			expect(Math.hypot(b.pos[0][0] - b.pos[1][0], b.pos[0][1] - b.pos[1][1], b.pos[0][2] - b.pos[1][2])).toBeLessThan(0.8);
		}
		expect(reach).toBeLessThan(2.4);
		expect(lift).toBeGreaterThan(0.4);
	});
});
