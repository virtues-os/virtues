/**
 * Where a tab's page is: the room it sits in, then the page. The action
 * toolbar shows only the last segment, the page's name; a segment with
 * `choices` (the Inbox's views) makes that name a menu.
 *
 * Derived from the route and the sidebar's own lists (`sidebar/modes.ts`),
 * so a page is placed where the sidebar puts it. A view that knows more,
 * such as the project a chat is filed in, publishes its own path with
 * `paneActions.setCrumbs`.
 *
 * The parents show only when asked for: clicking the page's name opens
 * `pathMenuItems`, the parents top down and the page last, and the line
 * above a page's heading (`PageParent`) names the nearest parent and opens
 * the same menu.
 */

import { SETTINGS_MODE, STORAGE_MODE, WIKI_MODE, rowForRoute, type ModeRow } from '$lib/sidebar/modes';
import { SKILLS_ROUTE } from '$lib/skills/routes';
import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';

export interface Crumb {
	label: string;
	/** The segment's own page. The last one has none. */
	route?: string;
	/** Choices a view gives its page segment, such as the Inbox's views. */
	menu?: CrumbMenu;
}

export type CrumbMenu = { kind: 'choices'; items: () => ContextMenuItem[] };

export const projectsCrumb = (): Crumb => ({ label: 'Projects', route: '/projects' });

export const projectCrumb = (id: string, name: string): Crumb => ({ label: name, route: `/project/${id}` });

export const wikiCrumb = (): Crumb => ({ label: 'Wiki', route: '/wiki' });

export interface CrumbPath {
	/** AtlasIcon glyph drawn before the first segment. */
	glyph: string;
	crumbs: Crumb[];
	/** The path stops where the page is filed and leaves the page out, so
	 *  the page's name is the tab's (a chat's). */
	withoutPage?: boolean;
	/** The page opens on a picture drawn edge to edge from the pane's top
	 *  (a day's cover). The action toolbar lies over the picture, and names
	 *  the page all the time, because the heading sits below the picture. */
	overCover?: boolean;
}

/** A door in the sidebar and the routes that sit under it. */
const DOORS: { prefixes: string[]; root: Crumb; glyph: string }[] = [
	{ prefixes: ['/page'], root: { label: 'Pages', route: '/page' }, glyph: 'pages' },
	// A task's page sits under the Inbox.
	{ prefixes: ['/task/'], root: { label: 'Inbox', route: '/inbox' }, glyph: 'tasks' },
	{ prefixes: ['/projects', '/project', '/insight'], root: projectsCrumb(), glyph: 'projects' },
	// A site's and a skill's page sit under Skills. A server task's sits under Settings.
	{ prefixes: [SKILLS_ROUTE, '/site', '/skill'], root: { label: 'Skills', route: SKILLS_ROUTE }, glyph: 'skills' },
];

/** Wiki entity routes that are not under their row's href. */
const WIKI_ENTITY_ROWS: Record<string, string> = {
	person: '/wiki/people',
	place: '/wiki/places',
	org: '/wiki/orgs',
	object: '/wiki/things',
	day: '/wiki/days',
	year: '/wiki/years',
};

function under(path: string, prefix: string): boolean {
	return path === prefix || path.startsWith(prefix + '/');
}

/** The root, the row the page sits in (unless the page is the row), then the page. */
function inRow(root: Crumb, row: ModeRow, path: string, title: string): Crumb[] {
	const crumbs: Crumb[] = [root];
	if (path === row.href) {
		crumbs.push({ label: row.label });
		return crumbs;
	}
	crumbs.push({ label: row.label, route: row.href });
	if (title && title !== row.label) crumbs.push({ label: title });
	return crumbs;
}

export function crumbsForRoute(route: string, title: string, fallbackGlyph = 'chats'): CrumbPath {
	const path = route.split('?')[0];

	for (const door of DOORS) {
		if (!door.prefixes.some((p) => under(path, p))) continue;
		const crumbs: Crumb[] = [door.root];
		if (path !== door.root.route && title && title !== door.root.label) crumbs.push({ label: title });
		// On the door itself the segment is the page.
		else crumbs[0] = { label: door.root.label };
		return { glyph: door.glyph, crumbs };
	}

	// Settings' landing page, where every Settings page is linked.
	if (path === '/virtues') return { glyph: 'settings', crumbs: [{ label: 'Settings' }] };
	const settingsRow = rowForRoute(SETTINGS_MODE, path);
	if (settingsRow) {
		const root: Crumb = { label: 'Settings', route: '/virtues' };
		// A Settings tab is labelled "Settings · Billing", or just "Settings"
		// when opened from its address; only the part after the dot names the
		// page, and a page a row opens (Billing / What AI has cost) has no
		// crumb of its own without it.
		const page = title.replace(/^Settings(?: · )?/, '');
		const crumbs = inRow(root, settingsRow, path, page);
		// The landing page's heading sits between Settings and the page
		// (Settings / Server / Devices). It links to the landing page, where
		// that heading's links are.
		const group = settingsRow.group;
		if (group && group !== settingsRow.label) crumbs.splice(1, 0, { label: group, route: '/virtues' });
		return { glyph: 'settings', crumbs };
	}

	if (path === '/storage') return { glyph: 'drive', crumbs: [{ label: 'Storage' }] };
	const storageRow = rowForRoute(STORAGE_MODE, path);
	if (storageRow) {
		const root: Crumb = { label: 'Storage', route: '/storage' };
		return { glyph: 'drive', crumbs: inRow(root, storageRow, path, title) };
	}

	const entity = path.match(/^\/(\w+)\//)?.[1];
	const wikiRow =
		rowForRoute(WIKI_MODE, path) ??
		(entity && WIKI_ENTITY_ROWS[entity] ? rowForRoute(WIKI_MODE, WIKI_ENTITY_ROWS[entity]) : null);
	if (wikiRow) {
		return { glyph: 'wiki', crumbs: inRow(wikiCrumb(), wikiRow, path, title) };
	}
	if (under(path, '/wiki')) return { glyph: 'wiki', crumbs: [{ label: path === '/wiki' ? 'Wiki' : title }] };
	if (path.startsWith('/chat/')) return { glyph: fallbackGlyph, crumbs: [], withoutPage: true };

	return { glyph: fallbackGlyph, crumbs: [{ label: title }] };
}

/** The segments above the page: all of the path when it leaves the page out. */
export function parentsOf(path: CrumbPath): Crumb[] {
	return path.withoutPage ? path.crumbs : path.crumbs.slice(0, -1);
}

/** Whether any segment above the page is a page you can open. */
export function hasParentPages(path: CrumbPath): boolean {
	return parentsOf(path).some((c) => !!c.route);
}

/**
 * Where a page lives, as a menu: the parents you can open, top down, then
 * the page itself, checked. `rename` adds the page's Rename after it.
 */
export function pathMenuItems(
	path: CrumbPath,
	page: string,
	open: (route: string) => void,
	rename?: () => void,
): ContextMenuItem[] {
	const items: ContextMenuItem[] = parentsOf(path).flatMap((c, i) =>
		c.route ? [{ id: `path-${i}`, label: c.label, action: () => open(c.route!) }] : [],
	);
	items.push({ id: 'path-page', label: page, checked: true, dividerAfter: !!rename });
	if (rename) items.push({ id: 'rename', label: 'Rename', icon: 'mynaui:edit', action: rename });
	return items;
}
