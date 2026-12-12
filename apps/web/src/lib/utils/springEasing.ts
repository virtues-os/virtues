/**
 * A spring as a CSS easing, for the Web Animations API and CSS, which take a
 * duration and a curve rather than physics.
 *
 * The spring is simulated once, from rest at 0 to rest at 1, and written as
 * a `linear()` curve through its samples; the duration is how long it takes
 * to settle. The curve can pass 1 before it settles, which is the overshoot
 * that makes a spring read as one. An engine without `linear()` gets a
 * plain ease-out of the same length.
 */
export interface SpringEasing {
	/** Milliseconds until the spring settles. */
	duration: number;
	easing: string;
}

const EASE_OUT = 'cubic-bezier(0.16, 1, 0.3, 1)';

/** The spring's position every 1/120 s until it settles, and how long that took. */
function settle(stiffness: number, damping: number, mass: number): { samples: number[]; duration: number } {
	const dt = 1 / 120;
	const samples: number[] = [];
	let x = 0;
	let v = 0;
	let time = 0;
	while (time < 3) {
		const a = (-stiffness * (x - 1) - damping * v) / mass;
		v += a * dt;
		x += v * dt;
		time += dt;
		samples.push(x);
		if (time > 0.1 && Math.abs(x - 1) < 0.001 && Math.abs(v) < 0.01) break;
	}
	return { samples, duration: Math.round(time * 1000) };
}

export function springEasing(stiffness: number, damping: number, mass = 1): SpringEasing {
	const { samples, duration } = settle(stiffness, damping, mass);
	const supported = typeof CSS !== 'undefined' && CSS.supports('animation-timing-function', 'linear(0, 1)');
	if (!supported) return { duration, easing: EASE_OUT };
	const step = Math.max(1, Math.floor(samples.length / 60));
	const points = samples.filter((_, i) => i % step === 0).map((p) => +p.toFixed(4));
	points[points.length - 1] = 1;
	return { duration, easing: `linear(0, ${points.join(', ')})` };
}

/**
 * The same spring as a function of progress, for a Svelte transition or
 * `animate:`, which ease in script rather than in CSS.
 */
export interface SpringCurve {
	/** Milliseconds until the spring settles. */
	duration: number;
	/** Progress 0 to 1 in, position out. It can pass 1 before it settles. */
	ease: (t: number) => number;
}

export function springCurve(stiffness: number, damping: number, mass = 1): SpringCurve {
	const { samples, duration } = settle(stiffness, damping, mass);
	const points = [0, ...samples.slice(0, -1), 1];
	const last = points.length - 1;
	return {
		duration,
		ease: (t) => {
			if (t <= 0) return 0;
			if (t >= 1) return 1;
			const at = t * last;
			const i = Math.floor(at);
			return points[i] + (points[i + 1] - points[i]) * (at - i);
		},
	};
}

/**
 * A control answering a press: a selector's fill, a list's highlight. It
 * gets there quickly and passes its mark by a hair before it settles.
 * Settles in about 425 ms.
 */
export const SNAPPY = springEasing(450, 32);

/** `SNAPPY` for a Svelte transition or animation: the sidebar's rows re-sorting. */
export const SNAPPY_CURVE = springCurve(450, 32);

/** `SNAPPY` as custom properties, for a rule's `transition`: `var(--spring-ms) var(--spring)`. */
export const SNAPPY_STYLE = `--spring: ${SNAPPY.easing}; --spring-ms: ${SNAPPY.duration}ms`;
