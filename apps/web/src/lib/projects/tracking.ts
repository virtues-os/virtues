/**
 * The numbers Virtues Tracking draws: what was done, when, set against a
 * goal's shape (`$lib/projects/shape`). Each thing done is one moment in
 * time. A total rising toward a line is `toward`; a count for each day,
 * week or month is `periodsDone`.
 *
 * Until your server counts anything else, the moments are a project's
 * finished tasks (`taskEvents`). A week starts on Monday, as a target's
 * week does (`spanStart`).
 */
import type { Task } from '$lib/api/client';

/**
 * Whether the app shows Virtues Tracking: the rail on a project's page and
 * the pane in the New project dialog. It is hidden until the setup that
 * reads a goal is built, because a count of tasks says little about most
 * goals. While it is hidden a new project is made with tracking off.
 * TODO(2026-12-04): show it again with the setup in
 * agents/plan/project-shaping-plan.md, then delete this flag.
 */
export const TRACKING_SHOWN = false;
import { spanStart } from '$lib/projects/target';
import type { Period } from '$lib/projects/shape';

/** What was done over time, against a total to reach by the end date. */
export interface Toward {
	start: Date;
	/** The end date's day. */
	end: Date;
	total: number;
	done: number;
	/** How many were done after each one, in order. */
	steps: { at: Date; done: number }[];
}

export function toward(events: Date[], start: Date, end: Date, total: number): Toward {
	const sorted = [...events].sort((a, b) => a.getTime() - b.getTime());
	return { start, end, total, done: sorted.length, steps: sorted.map((at, i) => ({ at, done: i + 1 })) };
}

/** What was done in one period. */
export interface PeriodDone {
	/** The period's first day. */
	start: Date;
	done: number;
	/** The period you are in, which is not over. */
	current: boolean;
}

function periodStart(d: Date, each: Period): Date {
	if (each === 'week') return spanStart(d, 'week');
	if (each === 'month') return new Date(d.getFullYear(), d.getMonth(), 1);
	return new Date(d.getFullYear(), d.getMonth(), d.getDate());
}

/** What was done in each of the last `count` periods, the current one last. */
export function periodsDone(events: Date[], each: Period, count = 8, now: Date = new Date()): PeriodDone[] {
	const here = periodStart(now, each);
	const back = (i: number) =>
		each === 'month'
			? new Date(here.getFullYear(), here.getMonth() - i, 1)
			: new Date(here.getFullYear(), here.getMonth(), here.getDate() - (each === 'week' ? 7 : 1) * i);
	const periods: PeriodDone[] = Array.from({ length: count }, (_, i) => ({ start: back(count - 1 - i), done: 0, current: i === count - 1 }));
	for (const at of events) {
		const start = periodStart(at, each).getTime();
		const period = periods.find((p) => p.start.getTime() === start);
		if (period) period.done += 1;
	}
	return periods;
}

/**
 * A project's tasks as moments: when each finished one was done, the
 * project's first day (when it or its first task was made, whichever came
 * first), and how many tasks are open or done. An archived task counts in
 * neither.
 */
export function taskEvents(open: Task[], closed: Task[], madeAt: string): { events: Date[]; start: Date; total: number } {
	const done = closed.filter((t) => t.status === 'done' && !!t.closed_at);
	const firsts = [madeAt, ...open.map((t) => t.created_at), ...done.map((t) => t.created_at)].map((s) => new Date(s).getTime());
	const first = new Date(Math.min(...firsts));
	return {
		events: done.map((t) => new Date(t.closed_at!)).sort((a, b) => a.getTime() - b.getTime()),
		start: new Date(first.getFullYear(), first.getMonth(), first.getDate()),
		total: open.length + done.length,
	};
}
