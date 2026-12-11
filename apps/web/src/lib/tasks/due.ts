/**
 * Due dates for tasks, in the words people type: "fri", "tomorrow 5pm",
 * "in 3 days", "jan 5". The add row reads a date off the END of what was
 * typed and shows it as a chip before saving, so a wrong guess is seen and
 * undone rather than saved. Nothing here is clever on purpose: a phrase it
 * does not know stays in the title.
 *
 * Days are the owner's local days. A day alone is a task's deadline,
 * `due_on`, a `YYYY-MM-DD` string; a time is when it is planned,
 * `planned_at`, an instant. Setting one never moves the other.
 */

/**
 * What a phrase set: a day alone is the deadline (`due_on`); a time, with or
 * without a day, is when the task is planned (`planned_at`). At most one is set.
 */
export interface ParsedDue {
	title: string;
	due_on: string | null;
	planned_at: string | null;
}

const WEEKDAYS = ['sunday', 'monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday'];

/** `YYYY-MM-DD` for a local date. */
export function isoDay(d: Date): string {
	const m = String(d.getMonth() + 1).padStart(2, '0');
	const day = String(d.getDate()).padStart(2, '0');
	return `${d.getFullYear()}-${m}-${day}`;
}

/** A `YYYY-MM-DD` string as a local midnight. */
export function fromIsoDay(s: string): Date {
	const [y, m, d] = s.split('-').map(Number);
	return new Date(y, m - 1, d);
}

function addDays(d: Date, n: number): Date {
	const out = new Date(d.getFullYear(), d.getMonth(), d.getDate());
	out.setDate(out.getDate() + n);
	return out;
}

const MONTH_NAMES = [
	'january', 'february', 'march', 'april', 'may', 'june',
	'july', 'august', 'september', 'october', 'november', 'december',
];

/** A full name or any prefix of it at least three letters long; "tues", "thurs" and "sept" too. */
function nameIndex(names: string[], word: string): number {
	const w = word.toLowerCase();
	if (w.length < 3) return -1;
	return names.findIndex((n) => n.startsWith(w));
}

/** The weekday a word names, 0 for Sunday, or -1: "fri", "tues", "thursday". The `@` menu's dates read words with it too. */
export const weekdayIndex = (word: string) => nameIndex(WEEKDAYS, word);
/** The month a word names, 0 for January, or -1: "jan", "sept", "december". */
export const monthIndex = (word: string) => nameIndex(MONTH_NAMES, word);

type DayMatch = { day: Date; rest: string };
type TimeMatch = { hours: number; minutes: number; rest: string };

/** A day phrase at the end of `text`, with an optional "on", "by" or "due" before it. */
function matchDay(text: string, today: Date): DayMatch | null {
	const lead = String.raw`(?:^|\s)(?:(?:on|by|due)\s+)?`;
	const tryRe = (re: RegExp, make: (m: RegExpMatchArray) => Date | null): DayMatch | null => {
		const m = text.match(re);
		if (!m || m.index === undefined) return null;
		const day = make(m);
		return day ? { day, rest: text.slice(0, m.index) } : null;
	};

	return (
		tryRe(new RegExp(`${lead}(today|tonight)$`, 'i'), () => today) ??
		tryRe(new RegExp(`${lead}(tomorrow|tmrw|tmr)$`, 'i'), () => addDays(today, 1)) ??
		// "next week" is the coming Monday, and "the weekend" the coming Saturday.
		tryRe(new RegExp(`${lead}next\\s+week$`, 'i'), () => addDays(today, (8 - today.getDay()) % 7 || 7)) ??
		tryRe(new RegExp(`${lead}next\\s+weekend$`, 'i'), () => addDays(today, ((6 - today.getDay() + 7) % 7) + 7)) ??
		tryRe(new RegExp(`${lead}(?:this\\s+|the\\s+)?weekend$`, 'i'), () => addDays(today, (6 - today.getDay() + 7) % 7)) ??
		tryRe(new RegExp(`${lead}in\\s+(\\d{1,3})\\s+(day|days|week|weeks)$`, 'i'), (m) =>
			addDays(today, Number(m[1]) * (m[2].toLowerCase().startsWith('week') ? 7 : 1)),
		) ??
		tryRe(new RegExp(`${lead}(next\\s+)?([a-z]+)$`, 'i'), (m) => {
			const i = weekdayIndex(m[2]);
			if (i < 0) return null;
			// "fri" is the coming Friday, today included; "next fri" is a week on.
			const ahead = (i - today.getDay() + 7) % 7;
			return addDays(today, m[1] ? ahead + 7 : ahead);
		}) ??
		tryRe(new RegExp(`${lead}([a-z]+)\\.?\\s+(\\d{1,2})(?:st|nd|rd|th)?$`, 'i'), (m) => monthDay(monthIndex(m[1]), Number(m[2]), today)) ??
		tryRe(new RegExp(`${lead}(\\d{1,2})(?:st|nd|rd|th)?\\s+([a-z]+)$`, 'i'), (m) => monthDay(monthIndex(m[2]), Number(m[1]), today)) ??
		tryRe(new RegExp(`${lead}(\\d{4})-(\\d{2})-(\\d{2})$`), (m) => {
			const d = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
			return isNaN(d.getTime()) || d.getDate() !== Number(m[3]) ? null : d;
		})
	);
}

/** The next time this month and day come round, today included. */
function monthDay(month: number, day: number, today: Date): Date | null {
	if (month < 0 || day < 1 || day > 31) return null;
	let d = new Date(today.getFullYear(), month, day);
	if (d.getMonth() !== month) return null;
	if (d < today) d = new Date(today.getFullYear() + 1, month, day);
	return d;
}

/**
 * A clock time at the end of `text`: "5pm", "5:30 pm", "7:00p", "9 a.m.",
 * "at 17:00". A lone "a" or "p" counts when the time has minutes or follows
 * "at" ("7:00p", "at 7p"). A bare "7p" counts only when `alone`, in a field
 * that holds nothing but a date: at the end of a task's title, "unit 4a" is
 * more often a name than four in the morning.
 */
function matchTime(text: string, alone: boolean): TimeMatch | null {
	const twelve = text.match(/(?:^|\s)(at\s+)?(\d{1,2})(?::(\d{2}))?\s*(a\.m\.|p\.m\.|am|pm|a|p)$/i);
	if (twelve && twelve.index !== undefined) {
		const h = Number(twelve[2]);
		const min = Number(twelve[3] ?? 0);
		const half = twelve[4].toLowerCase();
		const sure = half.length > 1 || twelve[3] !== undefined || twelve[1] !== undefined || alone;
		if (!sure || h < 1 || h > 12 || min > 59) return null;
		return { hours: (h % 12) + (half.startsWith('p') ? 12 : 0), minutes: min, rest: text.slice(0, twelve.index) };
	}
	const day24 = text.match(/(?:^|\s)(?:at\s+)?([01]?\d|2[0-3]):([0-5]\d)$/);
	if (day24 && day24.index !== undefined) {
		return { hours: Number(day24[1]), minutes: Number(day24[2]), rest: text.slice(0, day24.index) };
	}
	return null;
}

/**
 * Read a day or a time off the end of `input`. A day alone is the deadline;
 * a time is when the task is planned. The day and the time may come in
 * either order ("tomorrow 5pm", "5pm tomorrow"). A time with no day is today
 * if it is still ahead, else tomorrow. When nothing would be left of the
 * title, nothing is read. `alone` says the input is a date and nothing
 * else, which lets a bare "7p" be a time (`matchTime`).
 */
export function parseDue(input: string, now: Date = new Date(), alone = false): ParsedDue {
	const original = input.trim();
	const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
	let text = original;
	let day: Date | null = null;
	let time: { hours: number; minutes: number } | null = null;

	for (let pass = 0; pass < 2; pass++) {
		if (!time) {
			const t = matchTime(text, alone);
			if (t && t.rest.trim()) {
				time = { hours: t.hours, minutes: t.minutes };
				text = t.rest.trimEnd();
				continue;
			}
		}
		if (!day) {
			const d = matchDay(text, today);
			if (d && d.rest.trim()) {
				day = d.day;
				text = d.rest.trimEnd();
				continue;
			}
		}
		break;
	}

	if (!day && !time) return { title: original, due_on: null, planned_at: null };
	if (!time) return { title: text.trim(), due_on: isoDay(day!), planned_at: null };

	if (!day) {
		const at = new Date(today.getFullYear(), today.getMonth(), today.getDate(), time.hours, time.minutes);
		day = at > now ? today : addDays(today, 1);
	}
	const planned_at = new Date(day.getFullYear(), day.getMonth(), day.getDate(), time.hours, time.minutes).toISOString();
	return { title: text.trim(), due_on: null, planned_at };
}

/**
 * A date phrase on its own ("fri", "tomorrow 5pm"), as the date picker
 * reads it. `null` when the whole phrase is not a date.
 */
export function readDue(input: string, now: Date = new Date()): { due_on: string | null; planned_at: string | null } | null {
	const phrase = input.trim();
	if (!phrase) return null;
	// The parser keeps a title back, so a placeholder stands in for one.
	const parsed = parseDue(`x ${phrase}`, now, true);
	if (parsed.title !== 'x' || (!parsed.due_on && !parsed.planned_at)) return null;
	return { due_on: parsed.due_on, planned_at: parsed.planned_at };
}

/** The local day a planned time falls on, `YYYY-MM-DD`. */
export function plannedDay(planned_at: string): string {
	return isoDay(new Date(planned_at));
}

/** The day a task is filed under: the day it is planned for, else the day it is due. */
export function taskDay(t: { due_on: string | null; planned_at?: string | null }): string | null {
	return t.planned_at ? plannedDay(t.planned_at) : t.due_on;
}

/**
 * How a task's time reads on a row: its planned time, then "due" and its
 * deadline when that is another day ("Tuesday 3:00 PM, due Fri"); else its
 * due day; else nothing.
 */
export function taskWhen(t: { due_on: string | null; planned_at?: string | null }, now: Date = new Date(), short = false): string {
	if (!t.planned_at) return t.due_on ? dueLabel(t.due_on, null, now, short) : '';
	const planned = dueLabel(plannedDay(t.planned_at), t.planned_at, now, short);
	if (!t.due_on || t.due_on === plannedDay(t.planned_at)) return planned;
	return `${planned}, due ${dueLabel(t.due_on, null, now, short)}`;
}

/**
 * How a day reads on a row: "Today", "Tomorrow", a weekday inside the
 * coming week, else a short date (a day gone by included), with the time
 * of `at` when one is given. `short` leaves the weekday and the time off
 * that date ("Nov 17"), for a list whose other rows are dated that way.
 */
export function dueLabel(due_on: string, at: string | null, now: Date = new Date(), short = false): string {
	const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
	const day = fromIsoDay(due_on);
	const diff = Math.round((day.getTime() - today.getTime()) / 86_400_000);
	let label: string;
	const far = diff < 0 || diff >= 7;
	// A day gone by reads as its date, never as a count of days since: a
	// count reads as an alarm, and someone in recovery reads these pages too.
	if (diff === 0) label = 'Today';
	else if (diff === 1) label = 'Tomorrow';
	else if (diff > 1 && diff < 7) label = day.toLocaleDateString('en-US', { weekday: 'long' });
	else
		label = day.toLocaleDateString('en-US', {
			weekday: short ? undefined : 'short',
			month: 'short',
			day: 'numeric',
			year: day.getFullYear() !== today.getFullYear() ? 'numeric' : undefined,
		});
	if (at && !(short && far)) {
		label += ` ${new Date(at).toLocaleTimeString('en-US', { hour: 'numeric', minute: '2-digit' })}`;
	}
	return label;
}

/** A day as the end of a phrase: "today", "tomorrow", "Saturday", "Fri, Dec 4". */
export function dayWords(day: string, at: string | null, now: Date = new Date()): string {
	return dueLabel(day, at, now).replace(/^(Today|Tomorrow)/, (w) => w.toLowerCase());
}

export type DueGroup = 'today' | 'tomorrow' | 'week' | 'later' | 'none';

/**
 * Which group an open task sits in. A task whose day has passed is still
 * Today: it is still to do, and the list never marks it late. "Later this
 * week" runs to Sunday.
 */
export function dueGroup(due_on: string | null, now: Date = new Date()): DueGroup {
	if (!due_on) return 'none';
	const today = isoDay(now);
	if (due_on <= today) return 'today';
	const day = (offset: number) => isoDay(new Date(now.getFullYear(), now.getMonth(), now.getDate() + offset));
	if (due_on === day(1)) return 'tomorrow';
	const toSunday = (7 - now.getDay()) % 7;
	if (due_on <= day(toSunday)) return 'week';
	return 'later';
}
