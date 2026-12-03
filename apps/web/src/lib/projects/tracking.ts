/**
 * What Virtues Tracking draws for a project, from its tasks. Until your
 * server reads a goal into what it counts (agents/plan/project-shaping-plan.md),
 * every tracked project counts its tasks done: against all its tasks by the
 * end date when it has one, and week by week when it has none.
 *
 * A week starts on Monday, as a target's week does (`spanStart`).
 */
import type { Task } from '$lib/api/client';
import { spanEnd, spanStart, type ProjectTarget } from '$lib/projects/target';

/** Tasks done over time, against every task the project has, up to its end date. */
export interface Burnup {
	/** The project's first day: when it or its first task was made, whichever came first. */
	start: Date;
	/** The end date's last day. */
	end: Date;
	/** Every task that is open or done. A task put away counts in neither. */
	total: number;
	done: number;
	/** How many were done after each finish, in order. */
	steps: { at: Date; done: number }[];
}

function day(d: Date): Date {
	return new Date(d.getFullYear(), d.getMonth(), d.getDate());
}

function finished(closed: Task[]): Task[] {
	return closed
		.filter((t) => t.status === 'done' && !!t.closed_at)
		.sort((a, b) => a.closed_at!.localeCompare(b.closed_at!));
}

export function burnup(open: Task[], closed: Task[], target: ProjectTarget, madeAt: string): Burnup {
	const done = finished(closed);
	const firsts = [madeAt, ...open.map((t) => t.created_at), ...done.map((t) => t.created_at)].map((s) => new Date(s).getTime());
	const start = day(new Date(Math.min(...firsts)));
	return {
		start,
		end: spanEnd(target),
		total: open.length + done.length,
		done: done.length,
		steps: done.map((t, i) => ({ at: new Date(t.closed_at!), done: i + 1 })),
	};
}

/** The tasks done in one week. */
export interface WeekDone {
	/** The week's Monday. */
	start: Date;
	done: number;
	/** This week, which is not over. */
	current: boolean;
}

/** The tasks done in each of the last `count` weeks, this one last. */
export function weeksDone(closed: Task[], count = 8, now: Date = new Date()): WeekDone[] {
	const thisWeek = spanStart(now, 'week');
	const weeks: WeekDone[] = Array.from({ length: count }, (_, i) => ({
		start: new Date(thisWeek.getFullYear(), thisWeek.getMonth(), thisWeek.getDate() - 7 * (count - 1 - i)),
		done: 0,
		current: i === count - 1,
	}));
	for (const t of finished(closed)) {
		const monday = spanStart(new Date(t.closed_at!), 'week').getTime();
		const week = weeks.find((w) => w.start.getTime() === monday);
		if (week) week.done += 1;
	}
	return weeks;
}
