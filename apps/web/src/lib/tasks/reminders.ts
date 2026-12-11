/**
 * Reminders on a task, as plain functions so they can be tested without a
 * page. A task takes any number of them (`Task.reminders`). A reminder
 * still to come keeps the task out of the Inbox until its time, and the
 * task comes back at each one.
 *
 * Nothing is sent when a reminder's time comes: the task only returns to
 * the Inbox. So the app calls this "Later", and "reminder" stays the word
 * in code and in the API.
 */
import type { Task, TaskReminder } from '$lib/api/client';
import { fromIsoDay, readDue } from './due';

export interface ReminderState {
	/** When it comes back, while it is out of the Inbox. Null: it is in the Inbox. */
	hiddenUntil: Date | null;
	/** When a reminder last brought it back, if one has and it is in the Inbox now. */
	cameBackAt: Date | null;
	/** When you put it off before that reminder brought it back. */
	cameBackFrom: Date | null;
	/** The reminders still to come, earliest first. */
	upcoming: TaskReminder[];
}

/** The hour a reminder for a day with no time comes back, and when "this evening" is. */
const MORNING_HOUR = 8;
const EVENING_HOUR = 18;

const ms = (iso: string) => new Date(iso).getTime();

/** The first moment a task asks for you: its planned time or the start of its due day, whichever is sooner. */
function dueMoment(task: Pick<Task, 'due_on' | 'planned_at'>): number | null {
	const moments = [task.planned_at ? ms(task.planned_at) : null, task.due_on ? fromIsoDay(task.due_on).getTime() : null].filter((m): m is number => m !== null);
	return moments.length ? Math.min(...moments) : null;
}

/**
 * Where a task's reminders leave it at `now`.
 *
 * A reminder still to come keeps the task out when you asked for it after
 * the last reminder that already passed. So two reminders asked for
 * together bring the task back twice, and asking again after it came back
 * puts it off again.
 *
 * A deadline wins: a task that was not yet due when you asked, and is due
 * before the reminder, comes back when it is due.
 */
export function reminderState(task: Pick<Task, 'reminders' | 'due_on' | 'planned_at'>, now: Date): ReminderState {
	const at = now.getTime();
	const all = [...(task.reminders ?? [])].sort((a, b) => ms(a.remind_at) - ms(b.remind_at));
	const past = all.filter((r) => ms(r.remind_at) <= at);
	const upcoming = all.filter((r) => ms(r.remind_at) > at);
	const lastPast = past.length > 0 ? past[past.length - 1] : null;
	const lastBack = lastPast ? ms(lastPast.remind_at) : null;
	const due = dueMoment(task);
	const until = upcoming
		.filter((r) => lastBack === null || ms(r.created_at) > lastBack)
		.map((r) => (due !== null && ms(r.created_at) < due && due < ms(r.remind_at) ? due : ms(r.remind_at)));
	const soonest = until.length > 0 ? Math.min(...until) : null;
	const hiddenUntil = soonest !== null && soonest > at ? new Date(soonest) : null;
	const back = !hiddenUntil && lastPast !== null;
	return {
		hiddenUntil,
		cameBackAt: back ? new Date(lastBack!) : null,
		cameBackFrom: back ? new Date(lastPast!.created_at) : null,
		upcoming,
	};
}

const clock = (d: Date) => d.toLocaleTimeString('en-US', { hour: 'numeric', minute: '2-digit' });
const dayStart = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate());
const daysApart = (a: Date, b: Date) => Math.round((dayStart(a).getTime() - dayStart(b).getTime()) / 86_400_000);

/** When a reminder is for, as the end of a sentence: "at 10:30 AM", "tomorrow at 8:00 AM", "Friday at 9:00 AM". */
export function remindPhrase(when: Date, now: Date): string {
	const days = daysApart(when, now);
	if (days === 0) return `at ${clock(when)}`;
	if (days === 1) return `tomorrow at ${clock(when)}`;
	const day =
		days < 7
			? when.toLocaleDateString('en-US', { weekday: 'long' })
			: when.toLocaleDateString('en-US', { weekday: 'short', month: 'short', day: 'numeric' });
	return `${day} at ${clock(when)}`;
}

/**
 * The day of a reminder alone, for a choice whose time stands beside it:
 * "Today", "Tomorrow", "Friday", "Mar 30".
 */
export function remindDay(when: Date, now: Date): string {
	const days = daysApart(when, now);
	if (days === 0) return 'Today';
	if (days === 1) return 'Tomorrow';
	return days < 7 ? when.toLocaleDateString('en-US', { weekday: 'long' }) : when.toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
}

/** The time of day alone: "8:00 AM". */
export const remindClock = clock;

/**
 * What a row says on the day a task came back, about when you put it off:
 * "Back from earlier", "Back from yesterday", "Back from Tuesday",
 * "Back from Mar 2". It never says how many times.
 */
export function backLabel(from: Date, now: Date): string {
	const days = daysApart(now, from);
	if (days <= 0) return 'Back from earlier';
	if (days === 1) return 'Back from yesterday';
	return `Back from ${days < 7 ? from.toLocaleDateString('en-US', { weekday: 'long' }) : from.toLocaleDateString('en-US', { month: 'short', day: 'numeric' })}`;
}

/** Whether two moments fall on the same day. */
export const sameDay = (a: Date, b: Date) => daysApart(a, b) === 0;

/** When a reminder is for, in a few words for a row: "10:30 AM", "Tomorrow 8:00 AM", "Fri 9:00 AM". */
export function remindLabel(when: Date, now: Date): string {
	const days = daysApart(when, now);
	if (days === 0) return clock(when);
	if (days === 1) return `Tomorrow ${clock(when)}`;
	const day =
		days < 7 ? when.toLocaleDateString('en-US', { weekday: 'short' }) : when.toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
	return `${day} ${clock(when)}`;
}

export interface RemindChoice {
	name: string;
	when: Date;
	/** The time it means, beside its name: "6:00 PM", "Mon 8:00 AM". */
	at: string;
}

/**
 * The times the Later menu offers. "This evening" is left out once the
 * evening is near, and "Next week" is the coming Monday morning. A day's
 * own name replaces a relative one where it is clearer: "Monday" when
 * Monday is three days off or less, and "Sunday" for tomorrow on a Saturday.
 */
export function remindChoices(now: Date): RemindChoice[] {
	const today = dayStart(now);
	const on = (days: number, hour: number) => new Date(today.getFullYear(), today.getMonth(), today.getDate() + days, hour);
	const soon = new Date(now.getTime() + 3_600_000);
	const out: RemindChoice[] = [{ name: 'In an hour', when: soon, at: clock(soon) }];
	const evening = on(0, EVENING_HOUR);
	if (evening.getTime() - now.getTime() > 3_600_000) out.push({ name: 'This evening', when: evening, at: clock(evening) });
	// A name that already says the day is followed by the time alone.
	const tomorrow = on(1, MORNING_HOUR);
	out.push({ name: today.getDay() === 6 ? 'Sunday' : 'Tomorrow', when: tomorrow, at: clock(tomorrow) });
	const toMonday = (8 - today.getDay()) % 7 || 7;
	const monday = on(toMonday, MORNING_HOUR);
	if (toMonday <= 3) out.push({ name: 'Monday', when: monday, at: clock(monday) });
	else out.push({ name: 'Next week', when: monday, at: `${monday.toLocaleDateString('en-US', { weekday: 'short' })} ${clock(monday)}` });
	return out;
}

/**
 * A typed time ("fri 9am", "tomorrow", "5pm") as a moment still to come, or
 * null when it is not a time or has passed. A day with no time means that
 * morning.
 */
export function readReminder(input: string, now: Date): Date | null {
	const read = readDue(input, now);
	return read ? reminderFor(read, now) : null;
}

/** The moment a day, or a day and time, means for a reminder: still to come, or null. */
export function reminderFor(read: { due_on: string | null; planned_at: string | null }, now: Date): Date | null {
	let when: Date;
	if (read.planned_at) when = new Date(read.planned_at);
	else if (read.due_on) {
		const day = fromIsoDay(read.due_on);
		when = new Date(day.getFullYear(), day.getMonth(), day.getDate(), MORNING_HOUR);
	} else return null;
	return when.getTime() > now.getTime() ? when : null;
}
