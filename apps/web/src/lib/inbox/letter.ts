/**
 * The Inbox written as a letter to you. Everything here is composed in the
 * browser from the Inbox's own items, so the letter changes the moment a
 * thing is done or added. No model writes it.
 *
 * A letter has a date stamp, a lede and parts. Each part is a few
 * paragraphs, and a paragraph is a run of pieces: plain words, and the
 * things themselves, which the view draws as links. A question from your
 * server ends its paragraph, so the view can put its answers after it.
 *
 * The range picks how far the letter looks:
 *   day     what is for today or earlier, what is ready for you, what your
 *           server noticed for today, and its questions
 *   week    adds tomorrow and the rest of the week through Sunday
 *   month   adds everything later and everything with no date
 * When your server needs a look to keep running, "Your server" closes the
 * letter.
 *
 * The letter never counts what is late and never says how long ago a day
 * was. A task whose day has passed is written as one you meant to do today.
 */
import { fromIsoDay, taskDay } from '$lib/tasks/due';
import type { InboxItem } from './items';

export const LETTER_RANGES = ['day', 'week', 'month'] as const;
export type LetterRange = (typeof LETTER_RANGES)[number];
export const RANGE_LABEL: Record<LetterRange, string> = { day: 'Day', week: 'Week', month: 'Month' };

/** Plain words, or a thing the view draws as a link. */
export type Piece = { text: string; item?: undefined } | { text: string; item: InboxItem };

export interface LetterPara {
	pieces: Piece[];
	/** A question from your server that ends the paragraph. The view puts its answers after it. */
	ask?: InboxItem;
}

export interface LetterPart {
	key: 'today' | 'week' | 'later' | 'server';
	name: string;
	paras: LetterPara[];
}

export interface Letter {
	stamp: string;
	lede: string;
	parts: LetterPart[];
}

/** The most things one sentence names before the next sentence takes over. */
const PER_SENTENCE = 4;

/** A title with its closing punctuation dropped, so the letter's own period ends the sentence. */
const bare = (title: string) => title.trim().replace(/[.!?]+$/, '');

/**
 * A title as it reads inside a sentence: its first letter lowered and its
 * closing punctuation dropped. A first word that looks like a name keeps
 * its capital: an acronym ("DMV"), a word with a capital inside ("iPhone"),
 * "I", a possessive ("Nick's"), and the start of a name the thing is tied
 * to (`names`: its thread, person or place).
 *
 * A title that is not a verb phrase ("Dentist appointment") still reads
 * after "you meant to". Telling the two apart would take a word list.
 */
export function inSentence(title: string, names: readonly string[] = []): string {
	const t = bare(title);
	const first = t.split(/\s+/)[0] ?? '';
	const letters = first.replace(/[^A-Za-z]/g, '');
	if (!letters) return t;
	if (letters.length > 1 && letters === letters.toUpperCase()) return t;
	if (/[A-Z]/.test(letters.slice(1))) return t;
	if (first === 'I' || /^I['’]/.test(first)) return t;
	// A possessive is a name's ("Nick's"), but a short contraction is a common
	// word ("What's", "It's") and is lowered like any other.
	const contraction = /^(?:let|what|it|that|here|there|who|where|how|he|she)['’]s$/i.test(first);
	if (!contraction && /['’]s$/.test(first)) return t;
	const word = first.replace(/[^\p{L}\p{N}]+$/u, '');
	if (names.some((n) => n.split(/\s+/)[0]?.replace(/['’]s$/, '') === word)) return t;
	return t.charAt(0).toLowerCase() + t.slice(1);
}

const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** Pieces that name things as a list: "a", "a and b", "a, b and c". */
function listOf(things: InboxItem[], text: (it: InboxItem) => string): Piece[] {
	const out: Piece[] = [];
	things.forEach((it, i) => {
		if (i > 0) out.push({ text: i === things.length - 1 ? ' and ' : ', ' });
		out.push({ text: text(it), item: it });
	});
	return out;
}

/** Split into runs of at most `n`. */
function chunks<T>(all: T[], n: number): T[][] {
	const out: T[][] = [];
	for (let i = 0; i < all.length; i += n) out.push(all.slice(i, i + n));
	return out;
}

/**
 * Sentences that name tasks after an opening: the first run of tasks after
 * `first`, the next runs after `more`. "Today you meant to call the dentist
 * and measure the hallway trim. You also meant to …"
 */
function taskSentences(tasks: InboxItem[], first: string, more: string, names: (it: InboxItem) => string[]): Piece[] {
	const out: Piece[] = [];
	chunks(tasks, PER_SENTENCE).forEach((run, i) => {
		if (i > 0) out.push({ text: ' ' });
		out.push({ text: i === 0 ? first : more }, ...listOf(run, (it) => inSentence(it.title, names(it))), { text: '.' });
	});
	return out;
}

/** Tasks grouped by thread, in the threads' order, with the tasks in no thread last. */
function byThread(tasks: InboxItem[], threadOrder: string[]): InboxItem[][] {
	const groups = new Map<string, InboxItem[]>();
	for (const it of tasks) {
		const k = it.threadId ?? '';
		groups.set(k, [...(groups.get(k) ?? []), it]);
	}
	const rank = (k: string) => (k === '' ? Infinity : threadOrder.indexOf(k) < 0 ? threadOrder.length : threadOrder.indexOf(k));
	return [...groups].sort((a, b) => rank(a[0]) - rank(b[0])).map(([, rows]) => rows);
}

/**
 * The paragraph of today's tasks. A short day is one sentence. A longer day
 * gets a sentence per thread, so each thread reads as its own thought.
 */
function todayTasks(tasks: InboxItem[], src: ComposeSource): LetterPara[] {
	if (!tasks.length) return [];
	const groups = byThread(tasks, src.threadOrder);
	if (tasks.length <= 3 || groups.length === 1) {
		return [{ pieces: taskSentences(tasks, 'Today you meant to ', 'You also meant to ', src.names) }];
	}
	// The tasks in no thread sort last, so the first group always has a thread.
	return groups.map((rows, i) => {
		const id = rows[0].threadId;
		const name = id ? threadLabel(id, src) : '';
		const first = !id ? 'Apart from those, you meant to ' : i === 0 ? `Today, for ${name}, you meant to ` : `For ${name}, you meant to `;
		return { pieces: taskSentences(rows, first, 'You also meant to ', src.names) };
	});
}

/** A thread's name as the letter writes it. A thread with no name still reads as a thread. */
function threadLabel(id: string, src: ComposeSource): string {
	return src.threadName(id)?.trim() || 'Untitled thread';
}

/** A result of one of the assistant's repeating tasks, ready for you to read. */
function readyPara(ready: InboxItem[], src: ComposeSource): LetterPara[] {
	if (!ready.length) return [];
	const lead = ready.length === 1 ? 'There is a new result for ' : 'There are new results for ';
	return [{ pieces: [{ text: lead }, ...listOf(ready, (it) => inSentence(it.title, src.names(it))), { text: '.' }] }];
}

/** What your server noticed, each in its own sentence, as it wrote it. */
function noticedPara(notes: InboxItem[], src: ComposeSource): LetterPara[] {
	if (!notes.length) return [];
	const pieces: Piece[] = [];
	notes.forEach((it, i) => {
		if (i > 0) pieces.push({ text: ' ' });
		pieces.push({ text: i === 0 ? 'Your server noticed that ' : 'It also noticed that ' }, { text: inSentence(it.note?.text || it.title, src.names(it)), item: it }, { text: '.' });
	});
	return [{ pieces }];
}

/** A thread your server suggests you start. */
function suggestionPara(suggestions: InboxItem[]): LetterPara[] {
	if (!suggestions.length) return [];
	const lead = suggestions.length === 1 ? 'Your server suggests a new thread, ' : 'Your server suggests new threads: ';
	return [{ pieces: [{ text: lead }, ...listOf(suggestions, (it) => bare(it.title)), { text: '.' }] }];
}

/** Each question your server asks, in a paragraph of its own so its answers can follow it. */
function questionParas(questions: InboxItem[]): LetterPara[] {
	return questions.map((it) => {
		const about = it.question?.about || it.meta;
		const lead = about ? `Your server has a question about a place in ${about}. ` : 'Your server has a question. ';
		return { pieces: [{ text: lead }, { text: it.question?.text ?? it.title, item: it }], ask: it };
	});
}

const WEEKDAY = (d: string) => fromIsoDay(d).toLocaleDateString('en-US', { weekday: 'long' });
const addDays = (d: Date, n: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);
const iso = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;

/** The rest of the week's tasks, a sentence per day: "On Thursday you plan to …". */
function weekTasks(tasks: InboxItem[], src: ComposeSource): LetterPara[] {
	if (!tasks.length) return [];
	const tomorrow = iso(addDays(src.now, 1));
	const days = new Map<string, InboxItem[]>();
	for (const it of tasks) {
		const d = (it.task && taskDay(it.task)) ?? '';
		days.set(d, [...(days.get(d) ?? []), it]);
	}
	const pieces: Piece[] = [];
	[...days].sort((a, b) => a[0].localeCompare(b[0])).forEach(([day, rows], i) => {
		if (i > 0) pieces.push({ text: ' ' });
		const when = !day ? 'This week' : day === tomorrow ? 'Tomorrow' : `On ${WEEKDAY(day)}`;
		pieces.push(...taskSentences(rows, `${when} you plan to `, 'You also plan to ', src.names));
	});
	return [{ pieces }];
}

/** Later tasks: the dated ones first, then the ones with no date. */
function laterTasks(tasks: InboxItem[], src: ComposeSource): LetterPara[] {
	const dated = tasks.filter((it) => it.task && taskDay(it.task));
	const undated = tasks.filter((it) => !(it.task && taskDay(it.task)));
	const out: LetterPara[] = [];
	if (dated.length) out.push({ pieces: taskSentences(dated, 'Further out, you plan to ', 'You also plan to ', src.names) });
	if (undated.length) {
		out.push({ pieces: chunks(undated, PER_SENTENCE).flatMap((run, i) => [
			...(i > 0 ? [{ text: ' ' }] : []),
			{ text: i === 0 ? 'With no date yet, you want to ' : 'You also want to ' },
			...listOf(run, (it) => inSentence(it.title, src.names(it))),
			{ text: '.' },
		]) });
	}
	return out;
}

/**
 * What your server needs to keep running. One thing is named as it is.
 * Several are one quiet sentence that opens the first, since a list of
 * failures would take over a letter about your day.
 */
function serverPara(needs: InboxItem[]): LetterPara[] {
	if (!needs.length) return [];
	if (needs.length === 1) {
		const it = needs[0];
		return [{ pieces: [{ text: capital(bare(it.title)), item: it }, { text: '.' }] }];
	}
	return [{ pieces: [{ text: 'A few things on your server ' }, { text: 'need a look', item: needs[0] }, { text: '.' }] }];
}

/**
 * The days the letter covers, in words. Week runs from today through
 * Sunday, and on a Sunday through tomorrow, since tomorrow is always in it.
 * Month has no end, since it holds everything later and everything with no
 * date.
 */
export function letterStamp(range: LetterRange, now: Date): string {
	const day = (d: Date) => d.toLocaleDateString('en-US', { weekday: 'long', month: 'long', day: 'numeric' });
	if (range === 'day') return day(now);
	if (range === 'week') return `${day(now)} to ${day(addDays(now, (7 - now.getDay()) % 7 || 1))}`;
	return `From ${day(now)} on`;
}

const SPAN: Record<LetterRange, { about: string; holds: string; none: string }> = {
	day: { about: 'Today is mostly about', holds: 'Here is what today holds.', none: 'Nothing is set for today.' },
	week: { about: 'This week is mostly about', holds: 'Here is what this week holds.', none: 'Nothing is set for this week.' },
	month: { about: 'What is ahead is mostly about', holds: 'Here is everything ahead.', none: 'Nothing is set from today on.' },
};

/**
 * The lede: the one or two threads the range is mostly about, in the
 * owner's thread order when two tie. They are named only when they hold
 * more than half of what the range shows. Otherwise it says what the range
 * holds, and with nothing for the range, it says so.
 */
function lede(range: LetterRange, inRange: InboxItem[], src: ComposeSource): string {
	const span = SPAN[range];
	if (!inRange.length) return span.none;
	const tally = new Map<string, number>();
	for (const it of inRange) if (it.threadId) tally.set(it.threadId, (tally.get(it.threadId) ?? 0) + 1);
	const order = (id: string) => (src.threadOrder.indexOf(id) < 0 ? Infinity : src.threadOrder.indexOf(id));
	const top = [...tally].sort((a, b) => b[1] - a[1] || order(a[0]) - order(b[0])).slice(0, 2);
	const covered = top.reduce((n, [, c]) => n + c, 0);
	if (!top.length || covered * 2 <= inRange.length) return span.holds;
	return `${span.about} ${top.map(([id]) => threadLabel(id, src)).join(' and ')}.`;
}

export interface ComposeSource {
	items: InboxItem[];
	range: LetterRange;
	now: Date;
	/** An active thread's name, or null. */
	threadName: (id: string) => string | null;
	/** Active thread ids in the owner's order. */
	threadOrder: string[];
	/** The names a thing is tied to (its thread, person, place), which keep their capital in a sentence. */
	names: (it: InboxItem) => string[];
}

/**
 * The letter for a range. A thing you asked to be reminded of later stays
 * out until its reminder. Questions and suggested threads are written into
 * Today whatever their ring, since they wait on you now.
 */
export function composeLetter(src: ComposeSource): Letter {
	const { range, now } = src;
	const items = src.items.filter((it) => !it.reminded);
	const asks = items.filter((it) => it.question);
	const suggestions = items.filter((it) => it.suggestion);
	const needs = items.filter((it) => it.attention);
	const rest = items.filter((it) => !it.question && !it.suggestion && !it.attention);
	const ready = rest.filter((it) => it.kind === 'needs' && it.task);
	const tasks = rest.filter((it) => it.kind === 'task');
	const notes = rest.filter((it) => it.kind === 'insight');
	const at = (ring: (r: number) => boolean) => ({ tasks: tasks.filter((it) => ring(it.ring)), notes: notes.filter((it) => ring(it.ring)) });

	const today = at((r) => r <= 1);
	const parts: LetterPart[] = [];
	const todayParas = [
		...readyPara(ready, src),
		...todayTasks(today.tasks, src),
		...noticedPara(today.notes, src),
		...suggestionPara(suggestions),
		...questionParas(asks),
	];
	if (todayParas.length) parts.push({ key: 'today', name: 'Today', paras: todayParas });

	const week = at((r) => r === 2);
	if (range !== 'day') {
		const paras = [...weekTasks(week.tasks, src), ...noticedPara(week.notes, src)];
		if (paras.length) parts.push({ key: 'week', name: 'This week', paras });
	}
	const later = at((r) => r === 3);
	if (range === 'month') {
		const paras = [...laterTasks(later.tasks, src), ...noticedPara(later.notes, src)];
		if (paras.length) parts.push({ key: 'later', name: 'Later', paras });
	}
	const server = serverPara(needs);
	if (server.length) parts.push({ key: 'server', name: 'Your server', paras: server });

	const shown = [...ready, ...today.tasks, ...today.notes, ...suggestions, ...asks];
	if (range !== 'day') shown.push(...week.tasks, ...week.notes);
	if (range === 'month') shown.push(...later.tasks, ...later.notes);
	return { stamp: letterStamp(range, now), lede: lede(range, shown, src), parts };
}

/**
 * Whether the range leaves things out that a wider range would show, so a
 * quiet day can point to the week.
 */
export function moreBeyond(items: InboxItem[], range: LetterRange): boolean {
	if (range === 'month') return false;
	const limit = range === 'day' ? 1 : 2;
	return items.some((it) => !it.reminded && !it.attention && !it.question && !it.suggestion && (it.kind === 'task' || it.kind === 'insight') && it.ring > limit);
}
