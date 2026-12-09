/**
 * Wiki subjects (people, places, organizations and objects), for search to
 * find by name. The wiki's own lists are
 * the source; search loads them when it opens, at most once a minute, and
 * matches them on the device like chats and pages, so a name is found
 * without a round trip per keystroke.
 */
import { ApiError } from '$lib/api/client';
import { listOrganizations, listPeople, listPlaces, listThings } from '$lib/wiki/api';
import { matchRank } from '$lib/search/match';
import { visits } from '$lib/stores/visits.svelte';

export type EntityKind = 'person' | 'place' | 'org' | 'object';

/** The noun search draws at a subject row's right edge. Its icon comes from
 *  `entityTypeIcon`, as a pill's does. */
export const ENTITY_NOUN: Record<EntityKind, string> = {
	person: 'Person',
	place: 'Place',
	org: 'Organization',
	object: 'Object',
};

export interface EntityRow {
	kind: EntityKind;
	id: string;
	name: string;
	url: string;
	/** Records that mention it, the tie-break between equal matches. Objects
	 *  carry no count, so they rank as zero. */
	refs: number;
}

let rows = $state<EntityRow[]>([]);
let loadedAt = 0;
let loading: Promise<void> | null = null;

export const entities = {
	get rows(): EntityRow[] {
		return rows;
	},
	/** Fetch the lists, unless they were fetched in the last minute. */
	load(): Promise<void> {
		if (loading) return loading;
		if (Date.now() - loadedAt < 60_000) return Promise.resolve();
		// A server from before objects answers 404 for them; search still finds the rest.
		const things = listThings().catch((e) => {
			if (e instanceof ApiError && e.status === 404) return [];
			throw e;
		});
		loading = Promise.all([listPeople(), listPlaces(), listOrganizations(), things])
			.then(([people, places, orgs, objects]) => {
				rows = [
					...people.map((p) => ({ kind: 'person' as const, id: p.id, name: p.name, url: `/person/${p.id}`, refs: p.ref_count })),
					...places.map((p) => ({ kind: 'place' as const, id: p.id, name: p.name, url: `/place/${p.id}`, refs: p.ref_count })),
					...orgs.map((o) => ({ kind: 'org' as const, id: o.id, name: o.name, url: `/org/${o.id}`, refs: o.ref_count })),
					...objects.map((t) => ({ kind: 'object' as const, id: t.id, name: t.title, url: `/object/${t.id}`, refs: 0 })),
				];
				loadedAt = Date.now();
			})
			.finally(() => (loading = null));
		return loading;
	},
};

/** Subjects whose names match `text` with their `matchRank`: the ones you
 *  chose before for this text first, then best match, then the ones you open
 *  most and latest, then the most mentioned. */
export function matchEntities(text: string, limit: number): { row: EntityRow; rank: number }[] {
	if (text.length < 2) return [];
	return rows
		.filter((row) => row.name.trim())
		.map((row) => ({ row, rank: matchRank(row.name, text) }))
		.filter((x) => x.rank >= 2)
		.map((x) => ({ ...x, f: visits.score(x.row.kind, x.row.id), p: visits.pickScore(text, x.row.kind, x.row.id) }))
		.sort((a, b) => b.p - a.p || b.rank - a.rank || b.f - a.f || b.row.refs - a.row.refs)
		.slice(0, limit)
		.map(({ row, rank }) => ({ row, rank }));
}
