/**
 * Recents and Earlier: which rows the sidebar's Recents shows, in what
 * order, and which fold into Earlier once they go quiet.
 *
 * A row is placed when the main item changes. Its time is fixed then, and so
 * is whether it is related to the main item and whether it is quiet. It keeps
 * that place until the main item changes again, so a reply landing in another
 * chat does not move the list under the pointer. A row the list has not seen
 * before is placed when it first appears, and a new one is placed at the top.
 *
 * A row is quiet when nobody opened or changed it for a day. A row related to
 * the main item is never quiet, and neither is one on screen: the main item,
 * and a page open beside it, count as opened while they show. Recents keeps
 * at least five rows, pins included, so a quiet morning still has some.
 *
 * Pure, so the rules can be tested without the stores. HomePanel feeds it the
 * rows (`sidebar/recents`), what is related (`sidebar/related`) and what is on
 * screen.
 */

import { whenLabel } from '$lib/settings/changes';

/** How long a row goes unopened and unchanged before it folds into Earlier. */
export const QUIET_MS = 24 * 60 * 60 * 1000;

/** The fewest rows Recents shows, pins included, while Earlier has rows to give. */
export const RECENTS_FLOOR = 5;

/** What a row needs here: its route, and when it was last opened or changed. */
export interface TimedRow {
	url: string;
	ts: number;
}

/** A row's place, fixed when it was placed. */
export interface Placement {
	/** When it was last opened or changed. A row on screen counts as opened at the placing. */
	at: number;
	/** Related to the main item: it sorts first and never goes quiet. */
	related: boolean;
	/** Folded into Earlier. */
	quiet: boolean;
}

export interface PlaceContext {
	now: number;
	/** Routes related to the main item (`sidebar/related`). */
	related: ReadonlySet<string>;
	/** Routes on screen: the main item, and the side pane's tab while it shows. */
	onScreen: ReadonlySet<string>;
}

export function placeRow(row: TimedRow, ctx: PlaceContext): Placement {
	const shown = ctx.onScreen.has(row.url);
	const at = shown ? Math.max(row.ts, ctx.now) : row.ts;
	const related = ctx.related.has(row.url);
	return { at, related, quiet: !related && !shown && ctx.now - at >= QUIET_MS };
}

/** Place every row again, as when the main item changes. */
export function placeAll(rows: readonly TimedRow[], ctx: PlaceContext): Map<string, Placement> {
	return new Map(rows.map((r) => [r.url, placeRow(r, ctx)]));
}

/** Place the rows that have no place yet and keep the others. The same map comes back when every row has one. */
export function placeNew(
	rows: readonly TimedRow[],
	placed: ReadonlyMap<string, Placement>,
	ctx: PlaceContext,
): ReadonlyMap<string, Placement> {
	let next: Map<string, Placement> | null = null;
	for (const row of rows) {
		if (placed.has(row.url)) continue;
		next ??= new Map(placed);
		next.set(row.url, placeRow(row, ctx));
	}
	return next ?? placed;
}

/** A row with no place yet is new: it joins at its own time and is not quiet. */
function placementOf(row: TimedRow, placed: ReadonlyMap<string, Placement>): Placement {
	return placed.get(row.url) ?? { at: row.ts, related: false, quiet: false };
}

/**
 * Recents' rows in order, and Earlier's. Related rows come first, then the
 * rest, each newest first by their placed time. Quiet rows go to Earlier,
 * except that Recents keeps the newest of them while it would show fewer
 * than `floor` rows with the `pins` above it.
 */
export function arrange<T extends TimedRow>(
	rows: readonly T[],
	placed: ReadonlyMap<string, Placement>,
	{ pins = 0, floor = RECENTS_FLOOR }: { pins?: number; floor?: number } = {},
): { recent: T[]; earlier: T[] } {
	const sorted = rows
		.map((row) => ({ row, place: placementOf(row, placed) }))
		.sort((a, b) => (a.place.related === b.place.related ? b.place.at - a.place.at : a.place.related ? -1 : 1));
	const recent = sorted.filter((s) => !s.place.quiet).map((s) => s.row);
	const earlier = sorted.filter((s) => s.place.quiet).map((s) => s.row);
	while (pins + recent.length < floor && earlier.length > 0) recent.push(earlier.shift()!);
	return { recent, earlier };
}

/** One day under Earlier: its label ("Yesterday", "Tuesday", "December 1") and its rows. */
export interface EarlierDay<T> {
	label: string;
	rows: { row: T; at: number }[];
}

/**
 * Earlier's rows by the day each was last opened or changed, newest first,
 * as many as `room` rows allow. A day's label takes the room of a row.
 */
export function earlierDays<T extends TimedRow>(
	rows: readonly T[],
	placed: ReadonlyMap<string, Placement>,
	room: number,
	now: number,
): EarlierDay<T>[] {
	const days: EarlierDay<T>[] = [];
	let used = 0;
	const timed = rows.map((row) => ({ row, at: placementOf(row, placed).at })).sort((a, b) => b.at - a.at);
	for (const entry of timed) {
		const label = whenLabel(new Date(entry.at).toISOString(), new Date(now));
		const day = days.at(-1);
		const cost = day?.label === label ? 1 : 2;
		if (used + cost > room) break;
		if (day && day.label === label) day.rows.push(entry);
		else days.push({ label, rows: [entry] });
		used += cost;
	}
	return days;
}
