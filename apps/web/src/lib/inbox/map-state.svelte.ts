/**
 * What the Inbox's Map view has read from your server, kept for the whole
 * session. Picking a thing swaps the map for the thing's page, and coming
 * back mounts the map again; with this it comes back on the same range and
 * draws at once from what it already has. The map still reads the day and
 * this week again every five minutes.
 */
import type { SkyDay } from '$lib/api/client';
import type { TimelineDay } from '$lib/timeline/day';
import type { MapRange } from './map-range';
import type { NamedPlace } from './route';

class MapState {
	/**
	 * The range each Inbox tab left its map on, by the tab's key. Two tabs
	 * keep their own; what was read from your server is shared.
	 */
	ranges = $state<Record<string, MapRange>>({});

	/** Today's record, and which read it came from (`date:turn:tries`). */
	day = $state.raw<TimelineDay | null>(null);
	dayRead: string | null = null;
	dayFailed = $state(false);
	/** Bumped by Try again. */
	tries = $state(0);

	/** Your places that an entry ahead names, looked up by name. Each name is asked about once. */
	lookedUp = $state.raw<NamedPlace[]>([]);
	namesAsked = new Set<string>();

	/** Your server's week reads, by the week's Monday, and the turn each was read on. */
	weeks = $state.raw<Record<string, SkyDay[]>>({});
	weeksAsked = new Map<string, number>();
	/** The Mondays whose last read failed. */
	weeksFailed = $state.raw<ReadonlySet<string>>(new Set());

	/** Places looked up by id. Null when your server has no location for one. */
	coords = $state.raw<Record<string, { lat: number; lng: number } | null>>({});
	coordsAsked = new Set<string>();
}

export const mapState = new MapState();
