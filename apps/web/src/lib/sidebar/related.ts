/**
 * What is related to the main item, for Recents: related rows sort first and
 * never fold into Earlier (`sidebar/earlier`).
 *
 * Related means filed in the same project: the project's own page, its
 * chats, and the things in it (its detail, once `projectStore.get` has
 * loaded it). The plan's related sort (agents/plan/shell-plan.md, Recents)
 * adds links either way and people both name, from one server read; those
 * routes join this set here.
 */
import { chatSessions } from '$lib/stores/chatSessions.svelte';
import { projectStore } from '$lib/stores/project.svelte';

export function relatedRoutes(projectId: string | null): Set<string> {
	const related = new Set<string>();
	if (!projectId) return related;
	related.add(`/project/${projectId}`);
	for (const s of chatSessions.sessions) {
		if (s.project_id === projectId) related.add(`/chat/${s.conversation_id}`);
	}
	for (const item of projectStore.getCached(projectId)?.items ?? []) related.add(item.url);
	return related;
}
