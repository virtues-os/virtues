/**
 * A day on its own clock: the window from local midnight to the next local
 * midnight in the day's zone, a clock label, and how unlike the owner's usual
 * an event was.
 *
 * A DST day is 23 or 25 hours long, and so is its window.
 */
import { zoneOffset } from "$lib/timeline/scale";
import type { DayEvent } from "./types";

/** A day's window, `[startMs, endMs)`, and the zone that cut it. */
export interface DayWindow {
	startMs: number;
	endMs: number;
	zone: string | null;
}

/** A zone the browser can format in, else null (the browser's own zone). */
export function usableZone(zone: string | null): string | null {
	if (!zone) return null;
	try {
		new Intl.DateTimeFormat("en-US", { timeZone: zone });
		return zone;
	} catch {
		return null;
	}
}

/**
 * The instant a wall-clock hour on `slug` falls at in `zone`; hour 24 is the
 * next day's midnight. Two passes settle the zone's offset across a DST change.
 */
export function localInstant(slug: string, hour: number, zone: string | null): number {
	const [y, m, d] = slug.split("-").map(Number);
	const z = usableZone(zone);
	if (!z) return new Date(y, m - 1, d, hour).getTime();
	const wall = Date.UTC(y, m - 1, d, hour);
	const first = wall - zoneOffset(wall, z);
	return wall - zoneOffset(first, z);
}

/** The day `slug` names, local midnight to local midnight in `zone`. */
export function dayWindow(slug: string, zone: string | null): DayWindow {
	return { startMs: localInstant(slug, 0, zone), endMs: localInstant(slug, 24, zone), zone: usableZone(zone) };
}

/** "9:44 PM" on the day's clock. */
export function clockLabel(ms: number, zone: string | null): string {
	return new Date(ms).toLocaleTimeString("en-US", {
		hour: "numeric",
		minute: "2-digit",
		timeZone: usableZone(zone) ?? undefined,
	});
}

// ── how unlike your usual ─────────────────────────────────────────────────

/** The z past which an event reads as unlike the owner's usual. */
export const UNLIKE_USUAL_Z = 1;

/**
 * How unlike the owner's usual an event was: the local score (off-pattern for
 * its kind) when there is one, else the global one. One number, so the day
 * line and the event list never disagree about which event stood out.
 */
export function usualScore(e: DayEvent): number | null {
	return e.localNoveltyZ ?? e.noveltyZ ?? null;
}

/** The event furthest from the owner's usual, when one is far enough to say so. */
export function mostUnlikeUsual(events: DayEvent[]): string | null {
	let best: { id: string; z: number } | null = null;
	for (const e of events) {
		if (e.userHidden || e.isUnknown) continue;
		const z = usualScore(e);
		if (z !== null && z >= UNLIKE_USUAL_Z && (!best || z > best.z)) best = { id: e.id, z };
	}
	return best?.id ?? null;
}
