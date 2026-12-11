/**
 * The card beside an `@` list's highlighted row (`MentionList`): what your
 * server already knows about the thing, read from what it already serves.
 * A person: when you last and first messaged. A page: its opening words. A
 * day: its article's first sentence and its hours as a strip. Anything else
 * has no card, and neither does a row whose record holds none of that.
 *
 * Cached per row for the session, since the arrows pass the same rows
 * again and again. `cachedPeek` says synchronously what an earlier load
 * found, so a card already read shows with no wait.
 */

import { getPage, getSkyDay, type SkyDay } from '$lib/api/client';
import { getDayByDate, getPersonGloss, type PersonGlossApi, type WikiDayApi } from '$lib/wiki/api';
import { markdownWords } from '$lib/wiki/inlineMarkdown';
import { formatDate, getLocalDateSlug } from '$lib/utils/dateUtils';
import { fromIsoDay } from '$lib/tasks/due';
import { relativeDay, type MentionRow } from './menu';

/** A stretch of a day's hours, 0 to 24. */
export interface PeekSpan {
	from: number;
	to: number;
	tone: 'sleep' | 'stay' | 'move' | 'plan';
	/** A calendar item that has not started yet. */
	planned: boolean;
}

export interface Peek {
	/** Prose from the record, set in the serif: a page's opening, a day's first sentence. */
	text?: string;
	/** Short facts, one line each. */
	facts: string[];
	/** A day's hours. */
	spans?: PeekSpan[];
	/** Hours since midnight, when the day is today. */
	nowHour?: number | null;
}

const TEXT_MAX = 220;

const cache = new Map<string, Promise<Peek | null>>();
/** What each finished load found, by row key. */
const found = new Map<string, Peek | null>();

/** The last path segment of a route: a record's id. */
function idOf(url: string): string {
	return url.slice(url.lastIndexOf('/') + 1);
}

/** `text` cut to about `max` characters at a word, with an ellipsis when cut. */
function clip(text: string, max = TEXT_MAX): string {
	const t = text.replace(/\s+/g, ' ').trim();
	if (t.length <= max) return t;
	const cut = t.slice(0, max);
	return `${cut.slice(0, cut.lastIndexOf(' ') > max / 2 ? cut.lastIndexOf(' ') : max).replace(/[,;:]$/, '')}…`;
}

/** The first paragraph of prose in markdown, headings, lists, quotes and tables left out. */
export function firstParagraph(md: string): string {
	const para: string[] = [];
	for (const line of md.split('\n')) {
		const t = line.trim();
		if (!t) {
			if (para.length) break;
			continue;
		}
		if (/^(#{1,6}\s|[-*+]\s|\d+[.)]\s|>|\||!\[|```|<)/.test(t)) {
			if (para.length) break;
			continue;
		}
		para.push(t);
	}
	return markdownWords(para.join(' ')).trim();
}

/** Sentences shorter than this take the next one too, so a card is not one clipped line. */
const SHORT_SENTENCE = 60;

/** The opening sentence of `text`, and the next when the first is short; all of it when it has no sentence end. */
export function firstSentence(text: string): string {
	const sentences = text.match(/[^.!?]+[.!?]+(\s|$)/g);
	if (!sentences) return text;
	const first = sentences[0].trim();
	return first.length < SHORT_SENTENCE && sentences[1] ? `${first} ${sentences[1].trim()}` : first;
}

export function personPeek(g: PersonGlossApi, now: Date): Peek | null {
	const facts: string[] = [];
	if (g.last_message_before_on) facts.push(`Last message ${relativeDay(g.last_message_before_on, now)}`);
	if (g.first_message_on) facts.push(`First message ${formatDate(fromIsoDay(g.first_message_on), { month: 'long', year: 'numeric' })}`);
	return facts.length ? { facts } : null;
}

export function dayPeek(day: WikiDayApi | null, sky: SkyDay | null): Peek | null {
	const text = day?.article ? clip(firstSentence(firstParagraph(day.article))) : '';
	const spans: PeekSpan[] = (sky?.moments ?? []).map((m) => ({
		from: Math.max(0, m.start_hour),
		to: Math.min(24, m.end_hour),
		tone: m.kind === 'sleep' ? 'sleep' : m.kind === 'workout' ? 'move' : m.kind === 'event' ? 'plan' : 'stay',
		planned: m.planned,
	}));
	if (!text && !spans.length) return null;
	return { text: text || undefined, facts: [], spans, nowHour: sky?.now_hour ?? null };
}

async function fetchPeek(row: MentionRow, now: Date): Promise<Peek | null> {
	switch (row.kind) {
		case 'person': {
			// The gloss counts messages before its day, so ask as of tomorrow to include today's.
			const tomorrow = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
			return personPeek(await getPersonGloss(idOf(row.url), getLocalDateSlug(tomorrow)), now);
		}
		case 'page': {
			const page = await getPage(idOf(row.url));
			const text = clip(firstParagraph(page.content ?? ''));
			if (!text) return null;
			return { text, facts: page.updated_at ? [`Edited ${relativeDay(page.updated_at, now)}`] : [] };
		}
		case 'date': {
			if (!row.date) return null;
			// Either can be missing: a day with no article yet, or a server without the sky.
			const [day, sky] = await Promise.allSettled([getDayByDate(row.date), getSkyDay(row.date)]);
			return dayPeek(day.status === 'fulfilled' ? day.value : null, sky.status === 'fulfilled' ? sky.value : null);
		}
		default:
			return null;
	}
}

/** The card for `row`, or null when it has none. A failed fetch is no card: the menu works without one. */
export function loadPeek(row: MentionRow, now: Date = new Date()): Promise<Peek | null> {
	let hit = cache.get(row.key);
	if (!hit) {
		hit = fetchPeek(row, now)
			.catch(() => null)
			.then((peek) => {
				found.set(row.key, peek);
				return peek;
			});
		cache.set(row.key, hit);
	}
	return hit;
}

/** The card for `row` when a load has already finished: the card, null for none, or undefined when not loaded yet. */
export function cachedPeek(row: MentionRow): Peek | null | undefined {
	return found.get(row.key);
}
