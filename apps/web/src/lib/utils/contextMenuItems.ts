/**
 * Context Menu Item Helpers
 *
 * Provides reusable menu item generators for common actions across the app.
 * Components can compose these with their own specific items.
 */

import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
import { projectMemberUrl, projectMenuItems } from '$lib/utils/projectActions';
import { pinMenuItem } from '$lib/pins/pinAction';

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

/**
 * The two things you can do with anything that has a url: file it, or keep it.
 *
 * "Add to project" is retrieval scope; "Pin" is navigation. They are
 * different verbs on the same object and they travel together, so every
 * surface that lists routable things can offer both with one call instead of
 * assembling the pair by hand — which is how the tab bar ended up with the
 * project submenu and no pin for months.
 */
export function getKeepMenuItems(target: {
	url: string;
	label?: string | null;
	icon?: string | null;
}): ContextMenuItem[] {
	return [
		...getProjectMenuItems(target.url, target.label),
		pinMenuItem(target),
	];
}
