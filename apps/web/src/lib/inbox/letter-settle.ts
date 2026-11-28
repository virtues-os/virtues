/**
 * What the Letter does with a thing you settle in it: the day "Later" moves
 * a task to, and the evening close that sums up the day in prose.
 */
import { fromIsoDay, isoDay } from '$lib/tasks/due';

export type Settled = 'done' | 'later';

/** What the strip under a settled thing says it became. */
export const SETTLED_SAID: Record<Settled, (day: string, now: Date) => string> = {
	done: () => 'Done',
	later: (day, now) => (day === isoDay(new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1)) ? 'Moved to tomorrow' : 'Moved to next week'),
};

/**
 * The day "Later" moves a task to: tomorrow for a task due today or before,
 * and a week on for one due later than today.
 */
export function laterDay(dueOn: string | null, now: Date): string {
	const today = isoDay(now);
	if (!dueOn || dueOn <= today) return isoDay(new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1));
	const d = fromIsoDay(dueOn);
	return isoDay(new Date(d.getFullYear(), d.getMonth(), d.getDate() + 7));
}

/** The hour the Letter starts writing its evening close. */
export const EVENING_HOUR = 18;

const list = (a: string[]) => (a.length <= 1 ? (a[0] ?? '') : `${a.slice(0, -1).join(', ')} and ${a[a.length - 1]}`);
/** At most three names, then "the rest". */
const brief = (a: string[], rest: string) => (a.length > 4 ? `${a.slice(0, 3).join(', ')} and ${rest}` : list(a));

/**
 * The evening close: what you settled in this letter, and what is still open
 * from today, which tomorrow's letter starts with. Both are given as they
 * read inside a sentence (`inSentence`).
 */
export function eveningClose(settled: string[], open: string[]): string {
	const out: string[] = [];
	if (settled.length) out.push(`Settled here today: ${brief(settled, 'more')}.`);
	if (open.length) out.push(`Still open from today: ${brief(open, 'the rest of today’s list')}. Tomorrow’s letter starts with ${open.length === 1 ? 'it' : 'them'}.`);
	else out.push('Nothing from today carries into tomorrow’s letter.');
	return out.join(' ');
}
