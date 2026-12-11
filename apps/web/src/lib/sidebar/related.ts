/**
 * What is related to the main item, for Recents: related rows sort first and
 * never fold into Earlier (`sidebar/earlier`).
 *
 * Related means filed in the same project: the project's own page, its
 * chats, and the things in it (its detail, once `projectStore.get` has
 * loaded it). It also means linked either way, or naming a person the main
 * item names, which the server reads for the main item's route
 * (`getRelated`, `virtues-core/src/api/related.rs`) and HomePanel passes in
 * as `linked`.
 */
import { chatSessions } from '$lib/stores/chatSessions.svelte';
import { projectStore } from '$lib/stores/project.svelte';

/**
 * The most of the server's routes that join the set beyond what the project
 * already gives. A person named in many chats makes every one of them
 * related, and related rows never fold into Earlier, so without a cap they
 * would push everything else you did recently out of Recents. Five is half
 * of Recents' ten rows.
 */
export const LINKED_MAX = 5;

/** A route the server can read related items for: `/kind/id`. A new chat at `/`, the Inbox and the like have none. */
export function hasRelated(route: string): boolean {
	return /^\/[a-z]+\/[^/?#]+/.test(route);
}

/**
 * The routes related to the main item. `linked` is the server's answer for
 * it, strongest first: links, then its projects, then a shared person.
 */
export function relatedRoutes(projectId: string | null, linked: readonly string[] = []): Set<string> {
	const related = new Set<string>();
	if (projectId) {
		related.add(`/project/${projectId}`);
		for (const s of chatSessions.sessions) {
			if (s.project_id === projectId) related.add(`/chat/${s.conversation_id}`);
		}
		for (const item of projectStore.getCached(projectId)?.items ?? []) related.add(item.url);
	}
	let added = 0;
	for (const route of linked) {
		if (added === LINKED_MAX) break;
		if (related.has(route)) continue;
		related.add(route);
		added++;
	}
	return related;
}
