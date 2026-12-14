/**
 * Why a row is where it is, in a few words under its title: "Due today",
 * "Planned 4:00 PM", "Waiting on your reply since 11:40 AM", "Back tomorrow
 * at 8:00 AM". Every row in the Inbox has one, and it is the same fact
 * that put the row in Now, Later or Done.
 *
 * A day gone by is named by its date and never by a count of days: a count
 * reads as an alarm, and someone in recovery reads these rows too.
 */
import type { Suggestion, Waiting } from '$lib/api/client';
import { dayWords, isoDay, plannedDay } from '$lib/tasks/due';
import { backLabel, remindClock, remindPhrase, sameDay } from '$lib/tasks/reminders';
import { startsFresh, type InboxItem } from './items';

/** A moment gone by, as the end of "since …": a time today, else its date. */
function since(at: Date, now: Date): string {
	if (sameDay(at, now)) return remindClock(at);
	return dayWords(isoDay(at), null, now);
}

/** A moment with its day and its time: "tomorrow 8:00 AM", "Sat, Dec 19 6:00 PM". */
function dated(at: Date, now: Date): string {
	return dayWords(isoDay(at), at.toISOString(), now);
}

function waitingReason(w: Waiting, now: Date): string {
	const at = new Date(w.occurred_at);
	if (w.kind === 'invite') {
		const when = w.all_day ? dayWords(isoDay(at), null, now) : dated(at, now);
		return `${when.replace(/^./, (c) => c.toUpperCase())}, no answer yet`;
	}
	if (w.brought) return 'You asked your Inbox to bring this';
	// A message is here because they asked and you have not replied. Mail is
	// here because they wrote back in a conversation of yours.
	return w.kind === 'message' ? `Waiting on your reply since ${since(at, now)}` : `Wrote back ${sameDay(at, now) ? `at ${remindClock(at)}` : since(at, now)}`;
}

const CHANGE_REASON: Record<Suggestion['kind'], string> = {
	task: 'Suggested task',
	who: 'Needs your answer',
	description: 'Suggested change',
};

/**
 * The reason for a task: the day or the time that puts it in Now or in
 * Later. How it repeats is not part of the reason; the row says it beside
 * this, with its own mark.
 */
function taskReason(it: InboxItem, now: Date): string {
	const t = it.task!;
	const today = isoDay(now);
	const planned = t.planned_at ? plannedDay(t.planned_at) : null;
	if (t.planned_at && planned === today) {
		const time = remindClock(new Date(t.planned_at));
		return `${new Date(t.planned_at).getTime() < now.getTime() ? 'Was planned' : 'Planned'} ${time}`;
	}
	// A task that repeats every day is due on whatever day it is still open.
	if (t.due_on && (t.due_on === today || (t.due_on < today && startsFresh(t)))) return 'Due today';
	if (t.due_on && t.due_on < today) return `Was due ${dayWords(t.due_on, null, now)}`;
	if (t.planned_at && planned) return `${planned < today ? 'Was planned' : 'Planned'} ${dayWords(planned, t.planned_at, now)}`;
	if (t.due_on) return `Due ${dayWords(t.due_on, null, now)}`;
	if (it.cameBackAt) return `Came back ${dayWords(isoDay(it.cameBackAt), null, now)}`;
	if (it.triage) return `Added ${dayWords(isoDay(new Date(t.created_at)), null, now)}`;
	return 'No day';
}

export function reasonOf(it: InboxItem, now: Date = new Date()): string {
	if (it.done) {
		const at = it.task?.closed_at ? new Date(it.task.closed_at) : null;
		return at ? `Done ${dayWords(isoDay(at), null, now)}` : 'Done';
	}
	if (it.reminded) return `Back ${remindPhrase(it.reminded.until, now)}`;
	if (it.setAside) return it.gone ? 'Set aside after a week, now in Later' : 'Set aside after a week';
	// A question, never a count of the times it waited.
	if (it.asking) return 'Keep it in your list?';
	if (it.task && it.cameBackAt && it.cameBackFrom && sameDay(it.cameBackAt, now)) return backLabel(it.cameBackFrom, now);
	if (it.waiting) return waitingReason(it.waiting, now);
	if (it.task) return taskReason(it, now);
	if (it.change) return CHANGE_REASON[it.change.kind];
	// What your server noticed says when it is for, a question says what it
	// is about, and what your server needs says what it is.
	return it.meta;
}
