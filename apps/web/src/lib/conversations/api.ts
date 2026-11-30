/**
 * Conversations (`virtues-core/src/api/conversations.rs`) as
 * `/conversation/<id>` shows them: one conversation-day of a message chat cut
 * into exchanges, one email thread email by email, or one chat imported from
 * another assistant, question by question.
 */

import { ApiError, apiGet, apiSend, request } from '$lib/api/client';

export interface ConversationPerson {
	/** A wiki person id, when your server knows who they are. */
	id: string | null;
	name: string;
}

export interface ConversationReaction {
	who: string;
	/** loved, liked, disliked, laughed at, emphasized or questioned. */
	kind: string;
}

export interface ConversationAttachment {
	index: number;
	mime_type: string | null;
	name: string | null;
}

export interface ConversationTurn {
	id: string;
	at: string;
	from_me: boolean;
	who: string;
	body: string | null;
	/** An email's quoted replies and signature, shown folded. */
	quoted: string | null;
	attachments: ConversationAttachment[];
	reactions: ConversationReaction[];
}

export interface ConversationExchange {
	id: string;
	ordinal: number;
	heading: string | null;
	started_at: string;
	turns: ConversationTurn[];
}

export interface ConversationNeighbor {
	id: string;
	label: string;
	started_at: string;
}

export interface ConversationLink extends ConversationNeighbor {
	reason: string | null;
	/** `continues`: this one picks that one up. `continued_by`: the other way. */
	direction: 'continues' | 'continued_by';
}

export interface Conversation {
	id: string;
	kind: 'messages' | 'email' | 'ai_chat';
	/** An email thread's subject. */
	subject: string | null;
	/** The title, or "Tuesday evening" while it has none. */
	label: string;
	title: string | null;
	is_title_yours: boolean;
	summary: string | null;
	summary_model: string | null;
	started_at: string;
	ended_at: string;
	timezone: string;
	/** The local date it started, YYYY-MM-DD. */
	day: string;
	is_open: boolean;
	is_group: boolean;
	group_title: string | null;
	how: string;
	with: ConversationPerson[];
	exchanges: ConversationExchange[];
	earlier: ConversationNeighbor | null;
	later: ConversationNeighbor | null;
	links: ConversationLink[];
	/** The threads it, or one of its exchanges, is filed in. */
	threads: { id: string; name: string; reason: string | null }[];
}

export interface ConversationRow {
	id: string;
	label: string;
	summary: string | null;
	started_at: string;
	ended_at: string;
	timezone: string;
	is_group: boolean;
}

/** Run a call and, when it fails, give the screen a sentence instead of a status. */
async function said<T>(call: Promise<T>, what: string, sentence: (status: number) => string): Promise<T> {
	try {
		return await call;
	} catch (e) {
		if (!(e instanceof ApiError)) throw e;
		console.warn(`conversations: ${e.status} on ${what}`, e.body);
		throw new ApiError(e.status, sentence(e.status), e.body, e.requestId);
	}
}

export function getConversation(id: string): Promise<Conversation> {
	const path = `/conversations/${encodeURIComponent(id)}`;
	return said(request<Conversation>(path, { cache: 'no-store' }), path, (status) =>
		status === 404
			? "That conversation isn't on your server. Its messages may have been deleted."
			: "Your server couldn't open this conversation. Try again in a moment.",
	);
}

/** Your title, or null to give it back to its label. */
export function renameConversation(id: string, title: string | null): Promise<Conversation> {
	const path = `/conversations/${encodeURIComponent(id)}`;
	return said(apiSend<Conversation>('PATCH', path, { title }), path, (status) =>
		status === 400
			? 'That title is too long. Keep it under 120 characters.'
			: "Your server couldn't rename this conversation. Try again.",
	);
}

/**
 * The conversation a message, an email or an AI chat turn is part of, or
 * null before it has been rolled into one.
 */
export function getConversationOf(memberId: string): Promise<{ id: string; label: string } | null> {
	return apiGet(`/conversations/of/${encodeURIComponent(memberId)}`);
}

/** The record ontologies whose rows belong to a conversation. */
export const CONVERSATION_MEMBERS = new Set([
	'communication_message',
	'communication_email',
	'content_conversation',
	'data_communication_message',
	'data_communication_email',
	'data_content_conversation',
]);

export function getPersonConversations(personId: string, before?: string): Promise<ConversationRow[]> {
	return apiGet(`/wiki/person/${encodeURIComponent(personId)}/conversations`, before ? { before } : undefined);
}

/** A page visited during a run of browsing. */
export interface BrowsingPage {
	id: string;
	at: string;
	url: string | null;
	site: string | null;
	title: string | null;
}

/** One run of browsing (`virtues-core/src/api/browsing.rs`). */
export interface Browsing {
	id: string;
	/** Your title, or "Browsing, Tuesday evening". */
	label: string;
	title: string | null;
	started_at: string;
	ended_at: string;
	timezone: string;
	day: string;
	is_open: boolean;
	/** The most visited sites, most first. */
	sites: string[];
	pages: BrowsingPage[];
	earlier: ConversationNeighbor | null;
	later: ConversationNeighbor | null;
	threads: { id: string; name: string; reason: string | null }[];
}

/** A run's pages on one site, in the order you opened them. */
export interface SiteGroup {
	/** The site, or null for pages with none. */
	site: string | null;
	pages: BrowsingPage[];
}

/**
 * A run's pages grouped by site, sites in the order you first opened them.
 * Going back to a site adds to its group, so reading, a game and reading
 * again show as two groups with the reading together.
 */
export function bySite(pages: BrowsingPage[]): SiteGroup[] {
	const groups: SiteGroup[] = [];
	for (const page of pages) {
		const group = groups.find((g) => g.site === page.site);
		if (group) group.pages.push(page);
		else groups.push({ site: page.site, pages: [page] });
	}
	return groups.map((g) => ({ site: g.site, pages: withoutRepeats(g.pages) }));
}

/**
 * The pages without one opened again right after itself. A reload or a
 * redirect records the same page several times in a row, and a map records a
 * new address each time you move it, under one title. The list reads better
 * with the page once, at its first time. Two pages are the same when they
 * share an address, or a site and a title.
 */
export function withoutRepeats(pages: BrowsingPage[]): BrowsingPage[] {
	const same = (a: BrowsingPage, b: BrowsingPage) =>
		(a.url !== null && a.url === b.url) || (a.title !== null && a.title === b.title && a.site === b.site);
	return pages.filter((page, i) => i === 0 || !same(pages[i - 1], page));
}

/** "9:10 to 11:20 am", or one time when both read the same. */
export function clockSpan(from: string, to: string, timezone: string): string {
	const a = clock(from, timezone);
	const b = clock(to, timezone);
	if (a === b) return a;
	return `${a.slice(-2) === b.slice(-2) ? a.slice(0, -3) : a} to ${b}`;
}

export function getBrowsing(id: string): Promise<Browsing> {
	const path = `/browsing/${encodeURIComponent(id)}`;
	return said(request<Browsing>(path, { cache: 'no-store' }), path, (status) =>
		status === 404
			? "That browsing isn't on your server. Its pages may have been deleted."
			: "Your server couldn't open this browsing. Try again in a moment.",
	);
}

/** Your title, or null to give it back to its label. */
export function renameBrowsing(id: string, title: string | null): Promise<Browsing> {
	const path = `/browsing/${encodeURIComponent(id)}`;
	return said(apiSend<Browsing>('PATCH', path, { title }), path, (status) =>
		status === 400 ? 'That title is too long. Keep it under 120 characters.' : "Your server couldn't rename this. Try again.",
	);
}

/** In-app route for a run of browsing. */
export function browsingRoute(id: string): string {
	return `/browsing/${encodeURIComponent(id)}`;
}

/** In-app route for a conversation, arriving at one message when `at` is set. */
export function conversationRoute(id: string, at?: string): string {
	return `/conversation/${encodeURIComponent(id)}${at ? `?at=${encodeURIComponent(at)}` : ''}`;
}

/** "7:40 pm" in the conversation's own zone. */
export function clock(iso: string, timezone: string): string {
	return new Date(iso)
		.toLocaleTimeString('en-US', { hour: 'numeric', minute: '2-digit', timeZone: timezone })
		.replace(' AM', ' am')
		.replace(' PM', ' pm');
}

/** "Tuesday, March 3, 7:40 to 10:15 pm" in the conversation's own zone. */
export function whenInWords(c: Pick<Conversation, 'started_at' | 'ended_at' | 'timezone'>): string {
	const start = new Date(c.started_at);
	const end = new Date(c.ended_at);
	const day = start.toLocaleDateString('en-US', {
		weekday: 'long',
		month: 'long',
		day: 'numeric',
		year: start.getFullYear() === new Date().getFullYear() ? undefined : 'numeric',
		timeZone: c.timezone,
	});
	const endDay = end.toLocaleDateString('en-US', { month: 'long', day: 'numeric', timeZone: c.timezone });
	const startDay = start.toLocaleDateString('en-US', { month: 'long', day: 'numeric', timeZone: c.timezone });
	// An email thread can run for weeks: then it is its first and last day.
	if (endDay !== startDay) return `${shortDay(c.started_at, c.timezone)} to ${shortDay(c.ended_at, c.timezone)}`;
	const from = clock(c.started_at, c.timezone);
	const to = clock(c.ended_at, c.timezone);
	if (from === to) return `${day}, ${from}`;
	// "7:40 to 10:15 pm" when both are in the same half of the day.
	const sameHalf = from.slice(-2) === to.slice(-2);
	return `${day}, ${sameHalf ? from.slice(0, -3) : from} to ${to}`;
}

/** "March 3" (with the year when it isn't this one), for lists. */
export function shortDay(iso: string, timezone: string): string {
	const d = new Date(iso);
	return d.toLocaleDateString('en-US', {
		month: 'long',
		day: 'numeric',
		year: d.getFullYear() === new Date().getFullYear() ? undefined : 'numeric',
		timeZone: timezone,
	});
}
