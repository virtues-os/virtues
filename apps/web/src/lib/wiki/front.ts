/**
 * front.ts - what the wiki's front page reads, from endpoints that already
 * exist.
 *
 * The week's written days come from `/api/wiki/days`: only a day with an
 * article has a line, so the page never opens on an empty row. When each
 * person and place last came up comes from two chat-sky weeks
 * (`/api/sky/week`), whose moments link the people a calendar item names and
 * the place of each stay.
 */
import { getSkyWeek, type SkyDay } from '$lib/api/client';
import { listDays } from '$lib/wiki/api';
import { lede } from '$lib/wiki/lede';
import { getLocalDateSlug } from '$lib/utils/dateUtils';

export interface WeekDay {
	/** `YYYY-MM-DD`. */
	date: string;
	/** The day article's opening paragraph, as markdown (DayLede draws it). */
	lede: string;
	/** The zone the day was windowed in; null reads it in this device's zone. */
	timezone: string | null;
}

export interface FrontData {
	/** The last week's written days, newest first. */
	week: WeekDay[];
	/** `YYYY-MM-DD` each person or place last came up, by its wiki route. */
	lastSeen: Map<string, string>;
}

const WEEK_DAYS = 7;
/** How far back "last came up" looks: the two sky weeks. */
const SEEN_DAYS = 2 * WEEK_DAYS;

function addDays(slug: string, n: number): string {
	const d = new Date(`${slug}T12:00:00`);
	d.setDate(d.getDate() + n);
	return getLocalDateSlug(d);
}

export async function loadFront(today = getLocalDateSlug()): Promise<FrontData> {
	const [thisWeek, lastWeek, days] = await Promise.all([
		getSkyWeek(today).catch(() => null),
		getSkyWeek(addDays(today, -WEEK_DAYS)).catch(() => null),
		listDays(addDays(today, -(WEEK_DAYS - 1)), today).catch(() => []),
	]);

	const week: WeekDay[] = days
		.map((d) => ({ date: d.date, lede: lede(d.article), timezone: d.start_timezone }))
		.filter((d): d is WeekDay => !!d.lede)
		.sort((a, b) => b.date.localeCompare(a.date));

	const lastSeen = new Map<string, string>();
	const seen = (url: string, date: string) => {
		const at = lastSeen.get(url);
		if (!at || date > at) lastSeen.set(url, date);
	};
	const sky: SkyDay[] = [...(lastWeek?.days ?? []), ...(thisWeek?.days ?? [])];
	for (const day of sky) {
		if (day.date > today || day.date <= addDays(today, -SEEN_DAYS)) continue;
		for (const m of day.moments) {
			if (m.planned) continue;
			for (const l of m.links) if (l.kind === 'person' || l.kind === 'place') seen(l.url, day.date);
			if (m.kind === 'stay' && m.place_id) seen(`/place/${m.place_id}`, day.date);
		}
	}

	return { week, lastSeen };
}

/** "Today", "Yesterday", a weekday within the week, else "Nov 3". */
export function whenLabel(slug: string, today = getLocalDateSlug()): string {
	if (slug === today) return 'Today';
	if (slug === addDays(today, -1)) return 'Yesterday';
	const d = new Date(`${slug}T12:00:00`);
	if (slug > addDays(today, -WEEK_DAYS)) return d.toLocaleDateString('en-US', { weekday: 'long' });
	return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
}

/** One drawn stretch of the latest day's bar. */
export interface BarSegment {
	id: string;
	/** Where it starts and how wide it is, as parts of the day, 0 to 1. */
	at: number;
	width: number;
	label: string;
	travel: boolean;
	/** Its place in the key (0 is the longest), or -1 when the key leaves it out. */
	rank: number;
}

/** One line of the key under the bar: a label and the time it took in all. */
export interface BarKey {
	label: string;
	ms: number;
	travel: boolean;
	rank: number;
}

/** The most labels the key names. The rest are drawn in the bar's quietest tint. */
export const BAR_KEY_MAX = 4;

/**
 * The latest day as one bar: its recorded stretches placed on the day, and a
 * key of the labels that took the most time. Travel is one line of the key
 * whatever each trip was called. Hours with nothing recorded are left bare.
 */
export function dayBar(
	stretches: { id: string; start: number; end: number; label: string; travel: boolean; unknown: boolean }[],
	dayStart: number,
	dayEnd: number,
): { segments: BarSegment[]; key: BarKey[] } {
	const span = Math.max(1, dayEnd - dayStart);
	const recorded = stretches.filter((s) => !s.unknown);
	const name = (s: { label: string; travel: boolean }) => (s.travel ? 'Traveling' : s.label);

	const totals = new Map<string, { ms: number; travel: boolean }>();
	for (const s of recorded) {
		const t = totals.get(name(s)) ?? { ms: 0, travel: s.travel };
		t.ms += s.end - s.start;
		totals.set(name(s), t);
	}
	const key: BarKey[] = [...totals]
		.sort((a, b) => b[1].ms - a[1].ms || a[0].localeCompare(b[0]))
		.slice(0, BAR_KEY_MAX)
		.map(([label, t], rank) => ({ label, ms: t.ms, travel: t.travel, rank }));
	const rankOf = new Map(key.map((k) => [k.label, k.rank]));

	const segments = recorded.map((s) => ({
		id: s.id,
		at: (s.start - dayStart) / span,
		width: (s.end - s.start) / span,
		label: name(s),
		travel: s.travel,
		rank: rankOf.get(name(s)) ?? -1,
	}));
	return { segments, key };
}
