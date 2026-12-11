/**
 * What an `@` list shows (`MentionList`, in the page's `@` menu, the chat
 * composer's and `RefPicker`): the records a search found, a web address,
 * or a day, sorted into groups that share one budget of rows. With nothing
 * typed each group keeps a fixed few; as the query narrows, the groups left
 * get more rows each, so the menu never needs a "Show all". A picker with
 * its own scrolling list asks for every row instead (`all`).
 *
 * Pure: the component fetches and draws, this decides what goes where.
 */

import type { RefSearchResult } from '$lib/api/client';
import { getLocalDateSlug } from '$lib/utils/dateUtils';
import { fromIsoDay, monthIndex, weekdayIndex } from '$lib/tasks/due';

/** One row of the menu. */
export interface MentionRow {
	/** Unique within the menu. */
	key: string;
	/** The search's entity type, `url` for a web address, or `date` for a day. */
	kind: string;
	/** What the row shows. */
	name: string;
	/** What the mention writes in the page: the name, or a day's full date. */
	label: string;
	/** Where the mention goes. */
	url: string;
	icon: string;
	/** The line under the name, or empty. */
	detail: string;
	/** A person's picture as stored. */
	picture?: string | null;
	mimeType?: string;
	/** A day's date, `YYYY-MM-DD`. */
	date?: string;
	/** A day's day of the month, for its tile. */
	day?: number;
	isToday?: boolean;
	/** The search's row this one was made from, for a picker that hands it back. */
	result?: RefSearchResult;
}

export interface MentionGroup {
	id: string;
	label: string;
	rows: MentionRow[];
}

/** A run of a name, marked where the query matched it. */
export interface NamePart {
	text: string;
	hit: boolean;
}

/** The groups in the order they show, and the search kinds each holds. */
const GROUPS: { id: string; label: string; kinds: string[] }[] = [
	{ id: 'people', label: 'People', kinds: ['person'] },
	{ id: 'work', label: 'Projects and pages', kinds: ['project', 'page', 'chat'] },
	{ id: 'places', label: 'Places', kinds: ['place'] },
	{ id: 'orgs', label: 'Organizations', kinds: ['org'] },
	{ id: 'files', label: 'Files', kinds: ['file'] },
];

/** With nothing typed: how many rows each group shows. A group not named here waits for a query. */
const RESTING: Record<string, number> = { people: 3, work: 2, places: 2, dates: 2 };

/** With a query: the rows the groups share, and the most one group takes. */
export const BUDGET = 9;
const MOST_IN_ONE = 5;

const DAY_MS = 24 * 60 * 60 * 1000;

/** A web address the query spells, as a link, or null. */
export function webAddress(query: string): string | null {
	const q = query.trim();
	if (!q) return null;
	if (/^https?:\/\//i.test(q)) return q;
	if (/^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9-]+)*\.[a-z]{2,}(\/\S*)?$/i.test(q)) return `https://${q}`;
	return null;
}

/**
 * Where `query` matches `name`: at the start of a word first, else
 * anywhere (the search matches inside words too). `rank` is 0 when the
 * name starts with it, 1 when a later word does, 2 inside a word; null
 * when it does not match at all.
 */
export function matchName(name: string, query: string): { rank: number; parts: NamePart[] } | null {
	const q = query.trim().toLowerCase();
	if (!q) return { rank: 0, parts: [{ text: name, hit: false }] };
	const lower = name.toLowerCase();
	let at = -1;
	for (let i = lower.indexOf(q); i >= 0; i = lower.indexOf(q, i + 1)) {
		if (i === 0 || !/[\p{L}\p{N}]/u.test(lower[i - 1])) {
			at = i;
			break;
		}
	}
	const rank = at === 0 ? 0 : at > 0 ? 1 : 2;
	if (at < 0) at = lower.indexOf(q);
	if (at < 0) return null;
	const parts: NamePart[] = [
		{ text: name.slice(0, at), hit: false },
		{ text: name.slice(at, at + q.length), hit: true },
		{ text: name.slice(at + q.length), hit: false },
	].filter((p) => p.text);
	return { rank, parts };
}

/** What Tab or Enter would add after the caret: the rest of the row's name, when the query is how it starts. */
export function completionFor(row: MentionRow | undefined, query: string): string {
	if (!row || !query || row.kind === 'url') return '';
	return row.name.toLowerCase().startsWith(query.toLowerCase()) ? row.name.slice(query.length) : '';
}

function startOfDay(d: Date): Date {
	return new Date(d.getFullYear(), d.getMonth(), d.getDate());
}

function addDays(d: Date, n: number): Date {
	const out = startOfDay(d);
	out.setDate(out.getDate() + n);
	return out;
}

/** "Friday, December 4". */
export function longDate(d: Date): string {
	return d.toLocaleDateString('en-US', { weekday: 'long', month: 'long', day: 'numeric' });
}

/** "December 4". */
function monthDay(d: Date): string {
	return d.toLocaleDateString('en-US', { month: 'long', day: 'numeric' });
}

/** "today", "yesterday", "Saturday", "Nov 22", "Nov 22, 2025". A bare `YYYY-MM-DD` is a local day. */
export function relativeDay(iso: string | null | undefined, now: Date): string {
	if (!iso) return '';
	const d = /^\d{4}-\d{2}-\d{2}$/.test(iso) ? fromIsoDay(iso) : new Date(iso);
	if (Number.isNaN(d.getTime())) return '';
	const days = Math.round((startOfDay(now).getTime() - startOfDay(d).getTime()) / DAY_MS);
	if (days === 0) return 'today';
	if (days === 1) return 'yesterday';
	if (days > 1 && days < 7) return d.toLocaleDateString('en-US', { weekday: 'long' });
	return d.toLocaleDateString('en-US', {
		month: 'short',
		day: 'numeric',
		year: d.getFullYear() === now.getFullYear() ? undefined : 'numeric',
	});
}

/**
 * The days a query names, each a row whose mention links to that day's
 * page. Nothing typed offers today and yesterday. A weekday offers the
 * coming one and the one before it, since a page about your life looks
 * back as often as ahead; a month and a day ("dec24") offer that date.
 */
export function dateRows(query: string, now: Date = new Date()): MentionRow[] {
	const s = query.trim().toLowerCase();
	const today = startOfDay(now);
	const out: MentionRow[] = [];
	const add = (name: string, d: Date, detail?: string) => {
		const date = getLocalDateSlug(d);
		if (out.some((r) => r.date === date)) return;
		out.push({
			key: `date:${date}`,
			kind: 'date',
			name,
			label: longDate(d),
			url: `/day/day_${date}`,
			icon: 'mynaui:calendar',
			detail: detail ?? longDate(d),
			date,
			day: d.getDate(),
			isToday: d.getTime() === today.getTime(),
		});
	};
	if (!s) {
		add('Today', today);
		add('Yesterday', addDays(today, -1));
		return out;
	}
	if (s.length >= 2) {
		if ('today'.startsWith(s)) add('Today', today);
		if ('tomorrow'.startsWith(s)) add('Tomorrow', addDays(today, 1));
		if ('yesterday'.startsWith(s)) add('Yesterday', addDays(today, -1));
	}
	const wd = weekdayIndex(s);
	if (wd >= 0) {
		const name = longDate(addDays(today, (wd - today.getDay() + 7) % 7)).split(',')[0];
		if (wd === today.getDay()) {
			add('Today', today);
			add(`Next ${name}`, addDays(today, 7), monthDay(addDays(today, 7)));
			add(`Last ${name}`, addDays(today, -7), monthDay(addDays(today, -7)));
		} else {
			const next = addDays(today, (wd - today.getDay() + 7) % 7);
			add(name, next, monthDay(next));
			add(`Last ${name}`, addDays(next, -7), monthDay(addDays(next, -7)));
		}
	}
	const m = s.match(/^([a-z]{3,})(\d{1,2})$/);
	if (m) {
		const month = monthIndex(m[1]);
		const day = Number(m[2]);
		const d = new Date(today.getFullYear(), month, day);
		if (month >= 0 && d.getMonth() === month) {
			add(monthDay(d), d, d.toLocaleDateString('en-US', { weekday: 'long', year: 'numeric' }));
		}
	}
	return out;
}

/** The line under a found record's name. */
function detailOf(r: RefSearchResult, now: Date): string {
	const detail = r.detail?.trim() ?? '';
	switch (r.entity_type) {
		case 'person':
		case 'place':
		case 'org':
			return detail;
		case 'page':
			if (detail) return `In ${detail}`;
			return r.updated_at ? `Edited ${relativeDay(r.updated_at, now)}` : '';
		case 'chat':
			if (detail) return `In ${detail}`;
			return r.updated_at ? `Chat, ${relativeDay(r.updated_at, now)}` : '';
		case 'project':
			return r.updated_at ? `Updated ${relativeDay(r.updated_at, now)}` : '';
		case 'file':
			return r.created_at ? `Added ${relativeDay(r.created_at, now)}` : '';
		default:
			return detail;
	}
}

function rowOf(r: RefSearchResult, now: Date): MentionRow {
	return {
		key: `${r.entity_type}:${r.id}`,
		kind: r.entity_type,
		name: r.name,
		label: r.name,
		url: r.url,
		icon: r.icon,
		detail: detailOf(r, now),
		picture: r.picture ?? null,
		mimeType: r.mime_type,
		result: r,
	};
}

/**
 * How many rows each group shows. Nothing typed: the resting few. A query:
 * every group with a match gets one, then they take turns, in order, until
 * the budget is spent or they run out.
 */
export function shareRows(groups: { id: string; size: number }[], typed: boolean): number[] {
	if (!typed) return groups.map((g) => Math.min(g.size, RESTING[g.id] ?? 0));
	const caps = groups.map((g) => Math.min(g.size, 1));
	let left = BUDGET - caps.reduce((a, b) => a + b, 0);
	let grew = true;
	while (left > 0 && grew) {
		grew = false;
		for (let i = 0; i < groups.length && left > 0; i++) {
			if (caps[i] < groups[i].size && caps[i] < MOST_IN_ONE) {
				caps[i]++;
				left--;
				grew = true;
			}
		}
	}
	return caps;
}

export interface MenuOptions {
	now?: Date;
	/** Routes the page already mentions: they come first in their group. */
	inPage?: Set<string>;
	/** The page being written, which is never offered: a page does not mention itself. */
	self?: string;
	/** Whether the days the query names are offered. Default true. */
	dates?: boolean;
	/** Whether a query that spells a web address offers it as a link. Default true. */
	link?: boolean;
	/** Every row of every group, for a list that scrolls, in place of the shared budget. */
	all?: boolean;
	/** A group that always comes first, outside the budget: the chat's moments from today. */
	lead?: MentionGroup | null;
}

/**
 * The menu for `query`: the lead group when there is one, a link when the
 * query spells a web address, then the search's records by group, then the
 * days it names. With a query, the
 * group holding the best match goes first, so the top row (what Enter
 * picks) is always the strongest: `@to` puts Today above a page called
 * "How to pack". Within a group, a name that starts with the query comes
 * before one that only holds it, then what this page already mentions,
 * then the search's own order.
 */
export function buildMenu(results: RefSearchResult[], query: string, opts: MenuOptions = {}): MentionGroup[] {
	const now = opts.now ?? new Date();
	const typed = query.trim().length > 0;
	const all: MentionGroup[] = [];

	const address = opts.link === false ? null : webAddress(query);
	if (address) {
		all.push({
			id: 'link',
			label: 'Link',
			rows: [{ key: `url:${address}`, kind: 'url', name: query.trim(), label: query.trim(), url: address, icon: 'mynaui:link', detail: 'Web address' }],
		});
	}

	for (const g of GROUPS) {
		const rows = results
			.filter((r) => g.kinds.includes(r.entity_type) && r.url !== opts.self)
			.map((r, i) => ({ row: rowOf(r, now), i, rank: matchName(r.name, query)?.rank ?? 2, here: opts.inPage?.has(r.url) ? 0 : 1 }))
			.sort((a, b) => a.rank - b.rank || a.here - b.here || a.i - b.i)
			.map((x) => x.row);
		if (rows.length) all.push({ id: g.id, label: g.label, rows });
	}

	const days = opts.dates === false ? [] : dateRows(query, now);
	if (days.length) all.push({ id: 'dates', label: 'Dates', rows: days });

	if (typed) {
		const best = (g: MentionGroup) =>
			g.id === 'link' ? -1 : Math.min(...g.rows.map((r) => matchName(r.name, query)?.rank ?? 2));
		const order = new Map(all.map((g) => [g.id, best(g)]));
		all.sort((a, b) => (order.get(a.id) ?? 2) - (order.get(b.id) ?? 2));
	}

	// A web address is one row and always shows; the rest share the budget.
	const caps = shareRows(
		all.map((g) => ({ id: g.id, size: g.rows.length })),
		typed,
	);
	const shown = opts.all ? all : all.map((g, i) => ({ ...g, rows: g.id === 'link' ? g.rows : g.rows.slice(0, caps[i]) }));
	const lead = opts.lead?.rows.length ? [opts.lead] : [];
	return [...lead, ...shown].filter((g) => g.rows.length > 0);
}
