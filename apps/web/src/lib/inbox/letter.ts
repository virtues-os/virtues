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
 * It is a letter about today. The Inbox hands it only what waits on you
 * now: your tasks for today, the people waiting on your reply, what your
 * server noticed, asks and suggests. When your server needs a look to keep
 * running, "Your server" closes the letter.
 *
 * The letter never counts what is late and never says how long ago a day
 * was. A task whose day has passed is written as one you meant to do today.
 */
import type { InboxItem } from './items';

/** Plain words, or a thing the view draws as a link. */
export type Piece = { text: string; item?: undefined } | { text: string; item: InboxItem };

export interface LetterPara {
	pieces: Piece[];
	/** A question from your server that ends the paragraph. The view puts its answers after it. */
	ask?: InboxItem;
}

export interface LetterPart {
	key: 'today' | 'people' | 'server';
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

/**
 * The changes your server suggests, each its own sentence as it wrote it:
 * "Your server has a suggestion. Add a task to answer Nick's invite."
 */
function changePara(changes: InboxItem[]): LetterPara[] {
	if (!changes.length) return [];
	const pieces: Piece[] = [{ text: changes.length === 1 ? 'Your server has a suggestion. ' : 'Your server has suggestions. ' }];
	changes.forEach((it, i) => {
		if (i > 0) pieces.push({ text: ' ' });
		pieces.push({ text: capital(bare(it.change?.sentence || it.title)), item: it }, { text: '.' });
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

/**
 * An invite's day as the letter says it: "today", "tomorrow", "on Friday"
 * within the week, and the date beyond it.
 */
function inviteDay(at: Date, now: Date): string {
	const day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
	const ahead = Math.round((day(at) - day(now)) / 86_400_000);
	if (ahead <= 0) return 'today';
	if (ahead === 1) return 'tomorrow';
	if (ahead < 7) return `on ${at.toLocaleDateString('en-US', { weekday: 'long' })}`;
	return `on ${at.toLocaleDateString('en-US', { weekday: 'long', month: 'long', day: 'numeric' })}`;
}

/** Their words in quotes, ending the sentence: a request with no mark of its own gets a period. */
const quoted = (words: string) => {
	const t = words.trim();
	return `“${/[.!?…]$/.test(t) ? t : `${t}.`}”`;
};

/**
 * The people waiting on your reply, each in a sentence of their own, with
 * their words as they wrote them. "Maya wrote “Does Sunday still work?”"
 */
function peoplePara(waiting: InboxItem[], now: Date): LetterPara[] {
	if (!waiting.length) return [];
	const pieces: Piece[] = [];
	waiting.forEach((it, i) => {
		const w = it.waiting!;
		if (i > 0) pieces.push({ text: ' ' });
		if (w.kind === 'invite') {
			pieces.push({ text: `${w.who} invited you to ` }, { text: inSentence(w.title, [w.who]), item: it }, { text: ` ${inviteDay(new Date(w.occurred_at), now)}.` });
		} else if (w.kind === 'email') {
			const subject = w.title.replace(/^(?:(?:re|fwd?|aw)\s*:\s*)+/i, '');
			pieces.push({ text: `${w.who} wrote back about ` }, { text: inSentence(subject, [w.who]), item: it }, { text: '.' });
		} else {
			pieces.push({ text: `${w.who} wrote ` }, { text: quoted(w.title), item: it });
		}
	});
	return [{ pieces }];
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

/** The day the letter is for, in words: "Tuesday, November 24". */
export function letterStamp(now: Date): string {
	return now.toLocaleDateString('en-US', { weekday: 'long', month: 'long', day: 'numeric' });
}

/**
 * The lede: the one or two threads today is mostly about, in the owner's
 * thread order when two tie. They are named only when they hold more than
 * half of what the letter shows. Otherwise it says what today holds, and
 * with nothing, it says so.
 */
function lede(inRange: InboxItem[], src: ComposeSource): string {
	if (!inRange.length) return 'Nothing is set for today.';
	const tally = new Map<string, number>();
	for (const it of inRange) if (it.threadId) tally.set(it.threadId, (tally.get(it.threadId) ?? 0) + 1);
	const order = (id: string) => (src.threadOrder.indexOf(id) < 0 ? Infinity : src.threadOrder.indexOf(id));
	const top = [...tally].sort((a, b) => b[1] - a[1] || order(a[0]) - order(b[0])).slice(0, 2);
	const covered = top.reduce((n, [, c]) => n + c, 0);
	if (!top.length || covered * 2 <= inRange.length) return 'Here is what today holds.';
	return `Today is mostly about ${top.map(([id]) => threadLabel(id, src)).join(' and ')}.`;
}

export interface ComposeSource {
	items: InboxItem[];
	now: Date;
	/** An active thread's name, or null. */
	threadName: (id: string) => string | null;
	/** Active thread ids in the owner's order. */
	threadOrder: string[];
	/** The names a thing is tied to (its thread, person, place), which keep their capital in a sentence. */
	names: (it: InboxItem) => string[];
}

/**
 * The letter for today. A thing you asked to be reminded of later stays out
 * until its reminder. Today holds your tasks, what your server noticed and
 * suggests, and its questions; the people waiting on you have a part of
 * their own.
 */
export function composeLetter(src: ComposeSource): Letter {
	const items = src.items.filter((it) => !it.reminded);
	const asks = items.filter((it) => it.question);
	const suggestions = items.filter((it) => it.suggestion);
	const needs = items.filter((it) => it.attention);
	const waiting = items.filter((it) => it.waiting);
	const rest = items.filter((it) => !it.question && !it.suggestion && !it.attention && !it.waiting);
	const tasks = rest.filter((it) => it.kind === 'task');
	const changes = rest.filter((it) => it.change);
	const notes = rest.filter((it) => it.kind === 'insight' && !it.change);

	const parts: LetterPart[] = [];
	const todayParas = [...todayTasks(tasks, src), ...noticedPara(notes, src), ...changePara(changes), ...suggestionPara(suggestions), ...questionParas(asks)];
	if (todayParas.length) parts.push({ key: 'today', name: 'Today', paras: todayParas });
	const people = peoplePara(waiting, src.now);
	if (people.length) parts.push({ key: 'people', name: 'Waiting on you', paras: people });
	const server = serverPara(needs);
	if (server.length) parts.push({ key: 'server', name: 'Your server', paras: server });

	return { stamp: letterStamp(src.now), lede: lede([...tasks, ...notes, ...changes, ...suggestions, ...asks, ...waiting], src), parts };
}
