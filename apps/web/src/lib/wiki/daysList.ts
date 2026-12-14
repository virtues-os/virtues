/**
 * The days list beside a day page: each day's date and nothing else, newest
 * first. A day with a page reads in full ink, a day with records and no page
 * reads quieter, and a run of days with nothing recorded folds into one
 * small row ("1–3 December 2026"). A little air separates the weeks.
 *
 * Everything here is pure, so the list's shape is tested without a page.
 */
import { parseDayArticle, veilMarks } from './dayArticle';
import { plainText } from './inlineMarkdown';
import { getLocalDateSlug, parseDateSlug } from '$lib/utils/dateUtils';

export const MONTHS = [
	'January', 'February', 'March', 'April', 'May', 'June',
	'July', 'August', 'September', 'October', 'November', 'December',
];

/** What the list needs to know of a day your server has. */
export interface ListedDay {
	date: string;
	/** The page's prose, or nothing when the day has no page. */
	article?: string | null;
}

/**
 * A row's title, in three parts so the day numbers line up in a slot of
 * their own: "13", "December", "2026".
 */
export interface DayTitle {
	n: string;
	month: string;
	year: string;
}

export type DayRow =
	| { kind: 'day'; date: string; title: DayTitle; page: boolean; today: boolean }
	| { kind: 'gap'; from: string; to: string; title: DayTitle }
	| { kind: 'week' };

export function dayTitle(slug: string): DayTitle {
	const d = parseDateSlug(slug);
	return { n: String(d.getDate()), month: MONTHS[d.getMonth()], year: String(d.getFullYear()) };
}

/** "1–3 December 2026", or "30 November – 2 December 2026" across a month. */
export function gapTitle(from: string, to: string): DayTitle {
	const a = parseDateSlug(from);
	const b = parseDateSlug(to);
	if (from === to) return dayTitle(from);
	if (a.getMonth() === b.getMonth() && a.getFullYear() === b.getFullYear()) {
		return { n: `${a.getDate()}–${b.getDate()}`, month: MONTHS[b.getMonth()], year: String(b.getFullYear()) };
	}
	const aYear = a.getFullYear() === b.getFullYear() ? '' : ` ${a.getFullYear()}`;
	return {
		n: String(a.getDate()),
		month: `${MONTHS[a.getMonth()]}${aYear} – ${b.getDate()} ${MONTHS[b.getMonth()]}`,
		year: String(b.getFullYear()),
	};
}

function addDays(slug: string, n: number): string {
	const d = parseDateSlug(slug);
	return getLocalDateSlug(new Date(d.getFullYear(), d.getMonth(), d.getDate() + n));
}

/** The Monday a day's week starts on. */
function weekOf(slug: string): string {
	const d = parseDateSlug(slug);
	return addDays(slug, -((d.getDay() + 6) % 7));
}

/**
 * The rows from `today` back to `until`, newest first. Today is always a
 * row, so the list opens on it even before your server has the day. A day
 * your server has is a row; the days between that it does not have fold
 * into gap rows.
 */
export function dayRows(days: readonly ListedDay[], today: string, until: string): DayRow[] {
	const byDate = new Map(days.map((d) => [d.date, d]));
	const rows: DayRow[] = [];
	/** The oldest day of the last row, to tell when a week ends. */
	let last: string | null = null;
	const push = (row: DayRow, newest: string, oldest: string) => {
		if (last && weekOf(last) !== weekOf(newest)) rows.push({ kind: 'week' });
		rows.push(row);
		last = oldest;
	};

	let gapTo: string | null = null;
	let gapFrom: string | null = null;
	const closeGap = () => {
		if (gapTo && gapFrom) push({ kind: 'gap', from: gapFrom, to: gapTo, title: gapTitle(gapFrom, gapTo) }, gapTo, gapFrom);
		gapTo = gapFrom = null;
	};

	for (let date = today; date >= until; date = addDays(date, -1)) {
		const day = byDate.get(date);
		if (!day && date !== today) {
			gapTo ??= date;
			gapFrom = date;
			continue;
		}
		closeGap();
		const page = !!day?.article?.trim();
		push({ kind: 'day', date, title: dayTitle(date), page, today: date === today }, date, date);
	}
	closeGap();
	return rows;
}

/** The sentence a search found, cut to show the words it matched. */
export interface MatchLine {
	before: string;
	match: string;
	after: string;
	/** What the veil hides in the line. */
	phrases: string[];
}

const LINE_CHARS = 140;

/**
 * The first sentence of a page that has `query` in it, as plain words, with
 * the match marked. Null when the words are only in markup (a link's
 * address, a picture's file name).
 */
export function matchLine(article: string, query: string): MatchLine | null {
	const q = query.trim().toLowerCase();
	if (!q) return null;
	const parsed = parseDayArticle(article);
	const sentences = [
		...(parsed.abstract ? [parsed.abstract] : []),
		...parsed.blocks.flatMap((b) => (b.kind === 'paragraph' ? b.sentences.map((s) => s.markdown) : b.kind === 'heading' ? [b.markdown.replace(/^#+\s*/, '')] : [])),
	];
	for (const md of sentences) {
		const marked = veilMarks(md);
		const text = plainText(marked.markdown).replace(/\s+/g, ' ').trim();
		const at = text.toLowerCase().indexOf(q);
		if (at < 0) continue;
		let before = text.slice(0, at);
		let after = text.slice(at + q.length);
		// Keep the match in view: cut the words before it first, then after.
		const room = Math.max(0, LINE_CHARS - q.length);
		if (before.length > room / 2) {
			const cut = before.slice(before.length - Math.floor(room / 2));
			before = `…${cut.slice(cut.indexOf(' ') + 1)}`;
		}
		if (after.length > room - before.length) {
			const cut = after.slice(0, Math.max(0, room - before.length));
			after = `${cut.slice(0, cut.lastIndexOf(' ') > 0 ? cut.lastIndexOf(' ') : cut.length)}…`;
		}
		return { before, match: text.slice(at, at + q.length), after, phrases: marked.phrases };
	}
	return null;
}
