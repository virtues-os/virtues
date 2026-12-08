/**
 * Visits — what you keep coming back to.
 *
 * The window shell reports every activation of a tab through `note(route)`
 * (its URL sync is the one place all activations pass, and it already skips
 * restores on reload and deep links). This store decides what counts as a
 * visit and posts it to the box, which keeps the log (migration 0031) and
 * serves the frecency read that ⌘K ranks by.
 *
 * What counts:
 *   - a route to something ⌘K finds: a chat, page, project, skill, person,
 *     place, organization, object, day, bookmark, photo or record;
 *   - reached by a gesture of theirs — the shell marks opens the assistant
 *     made on their behalf, and those are dropped;
 *   - held for a few seconds. Flicking through tabs is not visiting them.
 * A second activation of the same route inside a minute is the same visit.
 *
 * Settings and commands have no route of their own, so ⌘K reports choosing
 * one through `pick`, and that counts at once.
 *
 * Nothing here is shown. No screen carries the count; the number only
 * orders. "Viewed 14 times" is the register this app refuses.
 *
 * It also keeps each record's last visit, which the sidebar's Recent blends
 * with when the thing itself last changed. A visit updates it here at once,
 * so Recent moves without waiting for the box.
 */
import { getFrecency, getRecentVisits, recordVisit, type VisitKind } from '$lib/api/client';
import { parseRef } from '$lib/utils/refRoutes';
import { decoded } from '$lib/utils/urlUtils';
import { readAddress } from '$lib/skills/routes';

/** How long a route has to stay active before it is a visit. */
const DWELL_MS = 3000;
/** Repeats of one route inside this window are one visit. */
const DEDUPE_MS = 60_000;
/** The frecency read is cached this long; ⌘K opens refresh it past this. */
const FRECENCY_TTL_MS = 60_000;

/** Run `fn` when the browser is idle, or within a second regardless. */
function whenIdle(fn: () => void): void {
	if (typeof requestIdleCallback === 'function') requestIdleCallback(fn, { timeout: 1000 });
	else setTimeout(fn, 0);
}

/** The `parseRef` kinds a visit is kept for. */
const REF_KINDS = new Set<string>(['chat', 'page', 'project', 'person', 'place', 'org', 'object', 'day', 'record']);

/** Bookmarks and photos open on routes `parseRef` does not read. */
const OWN_ROUTE = /^\/(bookmark|photo)\/([^/?#]+)/;

/** What a route is a visit to, or null for a route that is not kept (a list, Settings, a year). */
export function visitOf(route: string): { kind: VisitKind; id: string } | null {
	const address = readAddress(route);
	if (address) {
		return { kind: 'skill', id: address.id };
	}
	const own = OWN_ROUTE.exec(route);
	if (own) return { kind: own[1] as VisitKind, id: decoded(own[2]) };
	const ref = parseRef(route);
	if (ref && REF_KINDS.has(ref.kind)) {
		return { kind: ref.kind as VisitKind, id: ref.id };
	}
	return null;
}

class VisitsStore {
	/** `kind:id` → frecency score, from the box. */
	private scores = $state<Map<string, number>>(new Map());
	/** `kind:id` → when it was last visited, ms since the epoch. */
	private lastAt = $state<Map<string, number>>(new Map());
	private recentLoad: Promise<void> | null = null;
	private fetchedAt = 0;
	private inflight: Promise<void> | null = null;

	private dwellTimer: ReturnType<typeof setTimeout> | null = null;
	private lastNoted = new Map<string, number>();

	/** The shell calls this on every activation. */
	note(route: string | null | undefined, programmatic = false) {
		if (this.dwellTimer) {
			clearTimeout(this.dwellTimer);
			this.dwellTimer = null;
		}
		if (!route || programmatic) return;
		const visit = visitOf(route);
		if (!visit) return;
		this.dwellTimer = setTimeout(() => {
			this.dwellTimer = null;
			this.record(visit.kind, visit.id);
		}, DWELL_MS);
	}

	/** ⌘K calls this when you choose a setting or command, which have no route to dwell on. */
	pick(kind: 'setting' | 'command', id: string) {
		this.record(kind, id);
	}

	private record(kind: VisitKind, id: string) {
		const key = `${kind}:${id}`;
		const now = Date.now();
		const last = this.lastNoted.get(key) ?? 0;
		if (now - last < DEDUPE_MS) return;
		this.lastNoted.set(key, now);
		// Recent re-sorts and its rows animate to their places. Done when
		// the window is idle, so it does not land inside the next click,
		// key or scroll.
		whenIdle(() => (this.lastAt = new Map(this.lastAt).set(key, now)));
		// Fire and forget: a lost visit is a lost visit. Logged, never surfaced.
		recordVisit(kind, id).catch((e) => {
			console.warn('[visits] not recorded:', e);
		});
	}

	/** When a record was last visited, ms since the epoch; 0 when never. */
	lastVisit(kind: VisitKind, id: string): number {
		return this.lastAt.get(`${kind}:${id}`) ?? 0;
	}

	/** Load the last visits once. Later visits are added locally as they happen. */
	loadRecent(): Promise<void> {
		this.recentLoad ??= getRecentVisits()
			.then((rows) => {
				const next = new Map(this.lastAt);
				for (const r of rows) {
					const key = `${r.kind}:${r.record_id}`;
					next.set(key, Math.max(next.get(key) ?? 0, Date.parse(r.last_visited_at) || 0));
				}
				this.lastAt = next;
			})
			.catch((e) => {
				// An older box has no endpoint; Recent then orders by activity alone.
				console.warn('[visits] recent visits unavailable:', e);
			});
		return this.recentLoad;
	}

	/** Frecency for one record; 0 when never visited. */
	score(kind: VisitKind, id: string): number {
		return this.scores.get(`${kind}:${id}`) ?? 0;
	}

	/** Frecency for whatever `route` opens; 0 for a route no visit is kept for. */
	scoreOf(route: string): number {
		const visit = visitOf(route);
		return visit ? this.score(visit.kind, visit.id) : 0;
	}

	/** Refresh the scores if they are stale. Safe to call on every ⌘K open. */
	refresh(): Promise<void> {
		if (this.inflight) return this.inflight;
		if (Date.now() - this.fetchedAt < FRECENCY_TTL_MS) return Promise.resolve();
		this.inflight = (async () => {
			try {
				const rows = await getFrecency();
				const next = new Map<string, number>();
				for (const r of rows) next.set(`${r.kind}:${r.record_id}`, r.score);
				this.scores = next;
				this.fetchedAt = Date.now();
			} catch (e) {
				// An older box has no endpoint; ⌘K then ranks by store order, as before.
				console.warn('[visits] frecency unavailable:', e);
				this.fetchedAt = Date.now();
			} finally {
				this.inflight = null;
			}
		})();
		return this.inflight;
	}
}

export const visits = new VisitsStore();
