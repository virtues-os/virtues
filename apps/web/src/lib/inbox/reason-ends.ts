/**
 * When a thing's reason to be in Now ends, and what happens then. Every row
 * in Now has a reason to be there today. These are the rules for a reason
 * that runs out with no answer from you:
 *
 *   - A task from a day gone by asks for `QUIET_DAYS` days and then goes to
 *     Later, where it says so. The days count from the last day it asked:
 *     its own day, the day a Later time brought it back, or the day it last
 *     changed. So anything you do to it, bringing it back included, starts
 *     the count again.
 *   - A task that repeats never leaves this way. It asks again each time.
 *   - A suggestion you did not take leaves `SUGGESTION_DAYS` days after it
 *     was made, or when its own date passes. A question is not a
 *     suggestion: it stays until you answer it.
 *   - A task that has come back `SET_ASIDES` times asks what to do with it.
 *
 * Each rule reads only what your server already stores, so every screen
 * agrees and nothing has to run overnight.
 */
import type { Suggestion, Task } from '$lib/api/client';
import { fromIsoDay, isoDay, taskDay } from '$lib/tasks/due';
import { recurrenceOf } from '$lib/tasks/recur';

/** A task that asks and gets no answer leaves Now this many days after the day it last asked. */
export const QUIET_DAYS = 7;
/** A suggestion you did not take leaves after this many days. */
export const SUGGESTION_DAYS = 3;
/** A task that has come back this many times asks what to do with it. */
export const SET_ASIDES = 3;

const DAY_MS = 86_400_000;

function addDays(day: string, n: number): string {
	const d = fromIsoDay(day);
	return isoDay(new Date(d.getFullYear(), d.getMonth(), d.getDate() + n));
}

/**
 * The day a task in Now left it on its own, or null while it still asks.
 * `cameBackAt` is when a Later time last brought it back, if one did. Call
 * it only for a task that is in Now: one set for later, or for a day to
 * come, has not started asking.
 */
export function leftOn(task: Pick<Task, 'due_on' | 'planned_at' | 'updated_at' | 'recur_every' | 'recur_unit'>, cameBackAt: Date | null, now: Date): string | null {
	if (recurrenceOf(task)) return null;
	const asked = [taskDay(task), cameBackAt ? isoDay(cameBackAt) : null, isoDay(new Date(task.updated_at))].filter((d): d is string => !!d).sort();
	const left = addDays(asked[asked.length - 1], QUIET_DAYS);
	return left <= isoDay(now) ? left : null;
}

/** How many times a Later time has brought a task back. */
export function timesBack(task: Pick<Task, 'reminders'>, now: Date): number {
	return (task.reminders ?? []).filter((r) => new Date(r.remind_at).getTime() <= now.getTime()).length;
}

/** Whether a suggestion you did not take has run out: its date has passed, or it is `SUGGESTION_DAYS` days old. */
export function suggestionEnded(s: Pick<Suggestion, 'kind' | 'until' | 'created_at'>, now: Date): boolean {
	if (s.kind === 'who') return false;
	if (s.until && new Date(s.until).getTime() <= now.getTime()) return true;
	return now.getTime() - new Date(s.created_at).getTime() >= SUGGESTION_DAYS * DAY_MS;
}
