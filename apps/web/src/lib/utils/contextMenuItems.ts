/**
 * Context Menu Item Helpers
 *
 * Provides reusable menu item generators for common actions across the app.
 * Components can compose these with their own specific items.
 */

import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
import { projectMemberUrl, projectMenuItems } from '$lib/utils/projectActions';

/**
 * "Add to project" for a thing with a url. Empty for anything that cannot be
 * filed: a list route, a project (you can't put a project in a project), a
 * new chat's bare `/`. The menu itself is `projectMenuItems`, shared with the
 * surfaces that file unsent chats.
 */
export function getProjectMenuItems(url: string, _name?: string | null): ContextMenuItem[] {
	const member = projectMemberUrl(url);
	return projectMenuItems(member ? { url: member } : null);
}
