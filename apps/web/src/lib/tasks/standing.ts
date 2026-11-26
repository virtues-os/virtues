/**
 * Where a task stands, as the words the task page's Status row uses. The
 * words a row shows are in `requests.ts`.
 */
import type { Task } from '$lib/api/client';
import { dueLabel, fromIsoDay, isoDay } from '$lib/tasks/due';
import { isRepeating } from '$lib/tasks/requests';

/** A start this far past its time has not happened, rather than being about to. */
const LATE_MS = 5 * 60_000;

/**
 * Where a task stands in a word or two ("ready", "in progress"), or null
 * when there is nothing to say: your own open task, or one that repeats,
 * whose site says when it runs.
 */
export function stateWord(t: Task, now: number = Date.now()): string | null {
	if (t.status === 'done') return 'done';
	if (t.status === 'dismissed') return 'put away';
	if (t.assignee !== 'assistant') return null;
	if (t.status === 'ready') return isRepeating(t) ? 'new result' : 'ready';
	if (t.status === 'active') return 'in progress';
	if (isRepeating(t)) return null;
	if (t.next_run_at) {
		const at = new Date(t.next_run_at);
		const ahead = at.getTime() - now;
		if (ahead > 60_000) return `starts ${lowerFirst(dueLabel(isoDay(at), at.toISOString(), new Date(now)))}`;
		if (ahead < -LATE_MS) return 'not started yet';
		return 'starting';
	}
	return 'not started yet';
}

/** A label that leads its own line ("Due Friday"), for the middle of a sentence ("due Friday"). */
export function lowerFirst(text: string): string {
	return text.charAt(0).toLowerCase() + text.slice(1);
}
