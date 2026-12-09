/**
 * The end date in the sentence you write for a new project: "in March",
 * "by the end of June", "before May 12, 2027". New project shows it as the
 * End chip and marks the words it came from; the sentence itself is kept
 * as written, since it is the project's goal.
 *
 * A month alone ends the project that month: the next March, or this one
 * while it is March. A month and day ends it that day, the next time the day
 * comes round. A year, when you write one, is used as written.
 *
 * A month alone needs a word before it (in, by, before, until, till, end
 * of), so "I may run more" is not May.
 */
import { isoDay, monthIndex } from '$lib/tasks/due';
import type { ProjectTarget } from './target';

export interface ReadEnd {
	target: ProjectTarget;
	/** Where the date's words are in the sentence, `[start, end)`. */
	mark: [number, number];
}

const MONTH = '(jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|sept?(?:ember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)';
const DAY = '(\\d{1,2})(?:st|nd|rd|th)?';
const YEAR = '(\\d{4})';

const WITH_DAY = new RegExp(`\\b${MONTH}\\.?\\s+${DAY}(?:,?\\s+${YEAR})?\\b`, 'i');
const MONTH_NAME = new RegExp(`\\b${MONTH}`, 'i');
const MONTH_ONLY = new RegExp(`\\b(?:in|by|before|until|till|(?:the\\s+)?end\\s+of)\\s+(?:the\\s+)?${MONTH}(?:\\s+${YEAR})?\\b`, 'i');

export function readEnd(sentence: string, now: Date = new Date()): ReadEnd | null {
	const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());

	const d = WITH_DAY.exec(sentence);
	if (d) {
		const month = monthIndex(d[1]);
		const day = Number(d[2]);
		const year = d[3] ? Number(d[3]) : null;
		let on = new Date(year ?? today.getFullYear(), month, day);
		if (month >= 0 && on.getMonth() === month) {
			if (year === null && on < today) on = new Date(today.getFullYear() + 1, month, day);
			return { target: { on: isoDay(on), span: 'day' }, mark: [d.index, d.index + d[0].length] };
		}
	}

	const m = MONTH_ONLY.exec(sentence);
	if (m) {
		const month = monthIndex(m[1]);
		if (month < 0) return null;
		const year = m[2] ? Number(m[2]) : month < today.getMonth() ? today.getFullYear() + 1 : today.getFullYear();
		// The mark starts at the month's name, after the word that led to it.
		const start = m.index + m[0].search(MONTH_NAME);
		return { target: { on: isoDay(new Date(year, month, 1)), span: 'month' }, mark: [start, m.index + m[0].length] };
	}
	return null;
}
