/**
 * Making a new thing, and the tab strip's + menu that offers all of them.
 *
 * Each maker takes where its result opens. The sidebar's doors and shortcuts
 * open it in the tab you are on, the phone's drawer opens it and closes
 * itself, and the + menu opens it in a new tab beside the one you are on.
 */
import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
import { windowShellStore } from '$lib/stores/window-shell.svelte';
import { shortcuts } from '$lib/shortcuts/registry.svelte';
import { newProject } from '$lib/utils/projectActions';
import { newTaskDialog } from '$lib/stores/newTask.svelte';
import { getLocalDateSlug } from '$lib/utils/dateUtils';

/** Where a new thing opens: its route, and the label its tab starts with. */
export type Opener = (route: string, label: string) => void;

export async function newPage(open: Opener): Promise<void> {
	const { pagesStore } = await import('$lib/stores/pages.svelte');
	const page = await pagesStore.createNewPage();
	open(`/page/${page.id}`, page.title);
}

/** The New task dialog. */
export function newTask(): void {
	newTaskDialog.open();
}

/**
 * A new tab beside the active one in `paneId`. A route already open in a tab
 * (Threads, the wiki) brings that tab to the front instead of doubling it.
 */
export function inNewTab(paneId?: 'left' | 'right'): Opener {
	return (route, label) => {
		const open = windowShellStore.findTab((t) => t.route === route);
		if (open) {
			windowShellStore.setActiveTabInPane(open.tab.id, open.paneId as 'left' | 'right');
			return;
		}
		windowShellStore.openTabFromRoute(route, { label, paneId, forceNew: true, adjacent: true });
	};
}

/** The places the menu's Go to lists. Tasks, Pages and Bookmarks have no door in the sidebar. */
const GO_TO: { id: string; label: string; glyph: string; route: string }[] = [
	{ id: 'inbox', label: 'Inbox', glyph: 'inbox', route: '/inbox' },
	{ id: 'tasks', label: 'Tasks', glyph: 'tasks', route: '/tasks' },
	{ id: 'pages', label: 'Pages', glyph: 'pages', route: '/page' },
	{ id: 'wiki', label: 'Wiki', glyph: 'wiki', route: '/wiki' },
	{ id: 'bookmarks', label: 'Bookmarks', glyph: 'bookmarks', route: '/bookmarks' },
];

/**
 * A day's page, `daysAgo` before today. Dated, as an open day tab's route
 * is, so a day already open in a tab comes to the front (`inNewTab`).
 */
function dayPageRoute(daysAgo: number): string {
	const d = new Date();
	d.setDate(d.getDate() - daysAgo);
	return `/day/day_${getLocalDateSlug(d)}`;
}

/**
 * Everything you can make, each with its shortcut. The sidebar's New menu
 * shows the four kinds by their nouns alone, since New is the row above
 * them. The tab strip's + menu and search say "New chat" and so on, and
 * also hold the temporary chat. `paneId` is where a new chat opens; `open`
 * is where everything else does.
 */
export function createMenuItems(open: Opener, paneId?: 'left' | 'right', opts: { nouns?: boolean } = {}): ContextMenuItem[] {
	const label = (noun: string) => (opts.nouns ? noun : `New ${noun.toLowerCase()}`);
	const items: ContextMenuItem[] = [
		{
			id: 'new-chat',
			label: label('Chat'),
			icon: opts.nouns ? 'atlas:chats' : 'atlas:new-chat',
			shortcut: shortcuts.format('mod+n'),
			action: () => void windowShellStore.newChat(paneId),
		},
		{
			id: 'new-page',
			label: label('Page'),
			icon: 'atlas:pages',
			shortcut: shortcuts.format('mod+shift+n'),
			action: () => newPage(open),
		},
		{
			id: 'new-task',
			label: label('Task'),
			icon: 'atlas:tasks',
			shortcut: shortcuts.format('mod+shift+e'),
			action: () => newTask(),
		},
		{
			id: 'new-thread',
			label: label('Project'),
			icon: 'atlas:projects',
			shortcut: shortcuts.format('mod+shift+h'),
			action: () => newProject(open),
		},
	];
	if (opts.nouns) return items;
	// TODO(2026-12-02): the temporary chat moves to the composer's + menu
	// (agents/plan/sidebar-new-chat-plan.md, step 4) and leaves this one.
	items.splice(1, 0, {
		id: 'new-temporary-chat',
		label: 'New temporary chat',
		icon: 'mynaui:incognito',
		shortcut: shortcuts.format('mod+shift+i'),
		action: () => open('/?temporary=1', 'Temporary chat'),
		dividerAfter: true,
	});
	return items;
}

/**
 * The + menu. The Create menu's rows first, then today's and yesterday's
 * pages, then the ways to reach something that exists: the in-app browser
 * (Mac only, so the caller says whether it is there) and the sidebar's
 * doors. Search has its own button in the window's corner, so it is not
 * offered here.
 */
export function newTabMenuItems(paneId: 'left' | 'right' | undefined, opts: { browser: boolean }): ContextMenuItem[] {
	const open = inNewTab(paneId);
	const made = createMenuItems(open, paneId);
	made[made.length - 1].dividerAfter = true;
	const items: ContextMenuItem[] = [
		...made,
		{
			id: 'today',
			label: 'Today',
			icon: 'atlas:day',
			action: () => open(dayPageRoute(0), 'Today'),
		},
		{
			id: 'yesterday',
			label: 'Yesterday',
			icon: 'atlas:calendar',
			action: () => open(dayPageRoute(1), 'Yesterday'),
			dividerAfter: true,
		},
	];

	if (opts.browser) {
		items.push({
			id: 'browser',
			label: 'Browser',
			icon: 'mynaui:globe',
			// One browser, shared with the assistant: an open one comes to the front.
			action: () => {
				const browser = windowShellStore.findTab((t) => t.type === 'browser');
				if (browser) windowShellStore.setActiveTabInPane(browser.tab.id, browser.paneId as 'left' | 'right');
				else open('/browser', 'Browser');
			},
		});
	}

	items.push(
		{
			id: 'go-to',
			label: 'Go to',
			icon: 'mynaui:compass',
			submenu: GO_TO.map((p) => ({ id: `go-${p.id}`, label: p.label, icon: `atlas:${p.glyph}`, action: () => open(p.route, p.label) })),
		},
	);

	return items;
}
