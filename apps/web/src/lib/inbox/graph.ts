/**
 * The Graph's points, as plain functions so they can be tested without a
 * page. Every moment your server read into the sky weeks (a stay, a
 * calendar entry, a workout, a night's sleep) and every conversation is a
 * point, and every thing in the Inbox is one more. `life.ts` lays them out.
 */
import type { SkyConversation, SkyMoment, SkyWeek, TaskLink } from '$lib/api/client';
import { subjectOf } from './graph-links';
import type { InboxItem } from './items';

/** What a moment is, as the card's kicker names it. */
export const MOMENT_KIND: Record<SkyMoment['kind'], string> = { stay: 'Place', event: 'Calendar entry', workout: 'Workout', sleep: 'Sleep' };
/** What a conversation is, as the card's kicker names it. */
export const CONVERSATION_KIND: Record<SkyConversation['kind'], string> = { message: 'Messages', email: 'Email', voice: 'Voice conversation' };

/** A person or a place a point names. */
export interface Subject {
	key: string;
	name: string | null;
}

/** One point before it is laid out. */
export interface FieldPoint {
	/** `m:<date>|<id>` for a moment, `item:<key>` for an Inbox thing. */
	key: string;
	label: string;
	/** What it is, for the card's kicker. */
	kind: string;
	/** Its local day, `YYYY-MM-DD`, or null for now. */
	day: string | null;
	hour: number;
	project: string | null;
	person: Subject | null;
	place: Subject | null;
	/** Where it opens, for a moment that has one record. */
	url: string | null;
	/** The Inbox thing it draws. */
	item?: string;
	/** A question waiting on you. */
	ready?: boolean;
}

export interface FieldProject {
	id: string;
	name: string;
}


const routeId = (url: string, kind: string) => url.match(new RegExp(`^/${kind}/([^/?#]+)`))?.[1] ?? null;

/**
 * The moments and conversations in sky weeks as points. A moment's project
 * is the first project the week files it under, and a conversation carries
 * its own. The person and place are the first links of each kind, or for a
 * moment's place its `place_id`.
 */
export function skyPoints(weeks: Iterable<SkyWeek>): FieldPoint[] {
	const out: FieldPoint[] = [];
	const seen = new Set<string>();
	for (const w of weeks) {
		const projectOf = new Map<string, string>();
		for (const th of w.threads) {
			const id = th.kind === 'project' ? routeId(th.url, 'project') : null;
			if (!id) continue;
			for (const m of th.moments) if (!projectOf.has(m)) projectOf.set(m, id);
		}
		for (const d of w.days) {
			for (const m of d.moments) {
				const id = `${d.date}|${m.id}`;
				if (seen.has(id)) continue;
				seen.add(id);
				const pl = m.links.find((l) => l.kind === 'person');
				const ql = m.links.find((l) => l.kind === 'place');
				const placeId = (ql && routeId(ql.url, 'place')) ?? m.place_id;
				out.push({
					key: `m:${id}`,
					label: m.label || MOMENT_KIND[m.kind],
					kind: MOMENT_KIND[m.kind],
					day: d.date,
					hour: m.start_hour,
					project: projectOf.get(id) ?? null,
					person: pl ? { key: `person:${routeId(pl.url, 'person') ?? pl.url}`, name: pl.label || null } : null,
					place: placeId ? { key: `place:${placeId}`, name: ql?.label || (m.kind === 'stay' ? m.label : null) || null } : null,
					url: m.url,
				});
			}
			for (const c of d.conversations ?? []) {
				const id = `${d.date}|conversation:${c.id}`;
				if (seen.has(id)) continue;
				seen.add(id);
				const pl = c.links.find((l) => l.kind === 'person');
				const ql = c.links.find((l) => l.kind === 'place');
				const placeId = ql ? routeId(ql.url, 'place') : null;
				out.push({
					key: `m:${id}`,
					label: c.label || CONVERSATION_KIND[c.kind],
					kind: CONVERSATION_KIND[c.kind],
					day: d.date,
					hour: c.start_hour,
					project: c.project?.id ?? null,
					person: pl ? { key: `person:${routeId(pl.url, 'person') ?? pl.url}`, name: pl.label || null } : null,
					place: placeId ? { key: `place:${placeId}`, name: ql?.label || null } : null,
					url: c.url,
				});
			}
		}
	}
	return out;
}

/** The projects the sky weeks file moments and conversations under, by the name each week gives them. */
export function skyProjects(weeks: Iterable<SkyWeek>): FieldProject[] {
	const out = new Map<string, FieldProject>();
	for (const w of weeks) {
		for (const th of w.threads) {
			const id = th.kind === 'project' ? routeId(th.url, 'project') : null;
			if (id && !out.has(id)) out.set(id, { id, name: th.label || 'Untitled project' });
		}
		for (const d of w.days) {
			for (const c of d.conversations ?? []) {
				if (c.project && !out.has(c.project.id)) out.set(c.project.id, { id: c.project.id, name: c.project.name || 'Untitled project' });
			}
		}
	}
	return [...out.values()];
}

/** A question for you. The view gives it the accent ripple. */
export function isReady(it: InboxItem): boolean {
	return it.kind === 'needs' && !!it.question;
}

/** The Inbox as points: each thing's project, and the first person and place it is about. */
export function inboxPoints(items: InboxItem[], projectIdOf: (it: InboxItem) => string | null, nameOf: (link: TaskLink) => string): FieldPoint[] {
	const subject = (it: InboxItem, kind: 'person' | 'place'): Subject | null => {
		const link = subjectOf(it, kind, items);
		return link ? { key: `${kind}:${link.id}`, name: nameOf(link) } : null;
	};
	return items.map((it) => ({
		key: `item:${it.key}`,
		label: it.title,
		kind: it.kind,
		day: null,
		hour: 0,
		project: projectIdOf(it),
		person: subject(it, 'person'),
		place: subject(it, 'place'),
		url: null,
		item: it.key,
		ready: isReady(it),
	}));
}
