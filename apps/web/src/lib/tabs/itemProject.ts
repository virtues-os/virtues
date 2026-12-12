/**
 * The project an item is filed in. The main header names it before the
 * item's name (ActionToolbar), and Recents sorts for it: the sidebar's
 * (HomePanel) and the phone menu's (MobileDrawer).
 *
 * It is the project in the item's path, which a chat's or a task's view
 * publishes (`paneActions.setCrumbs`), or else the first project holding
 * the item, once something has asked (`projectStore.loadHolders`, which a
 * page's project chips do). A project's own page is its own project.
 */
import { paneActions } from '$lib/stores/paneActions.svelte';
import { projectStore } from '$lib/stores/project.svelte';
import { untitled } from '$lib/refs/identity.svelte';
import { crumbsForRoute, type Crumb } from './crumbs';
import type { Tab } from './types';

export interface ItemProject {
	id: string;
	label: string;
	route: string;
}

const PROJECT_ROUTE = /^\/project\/([^/?#]+)$/;

/** The project for an item at `route` whose path is `crumbs`. */
export function projectOf(route: string, crumbs: readonly Crumb[]): ItemProject | null {
	const own = route.split('?')[0];
	const self = PROJECT_ROUTE.exec(own)?.[1];
	if (self) return { id: self, label: projectStore.byId(self)?.name || untitled('project'), route: own };
	const segment = crumbs.findLast((c) => c.route?.startsWith('/project/') && c.route !== own);
	const id = segment?.route ? PROJECT_ROUTE.exec(segment.route)?.[1] : undefined;
	if (segment?.route && id) return { id, label: segment.label, route: segment.route };
	const holder = projectStore.holding(own)[0];
	return holder ? { id: holder.id, label: holder.name || untitled('project'), route: `/project/${holder.id}` } : null;
}

/** The project for a tab, by the path its view published or else its route. */
export function projectOfTab(tab: Tab): ItemProject | null {
	const crumbs = paneActions.crumbsFor(tab.id)?.crumbs ?? crumbsForRoute(tab.route, tab.label).crumbs;
	return projectOf(tab.route, crumbs);
}
