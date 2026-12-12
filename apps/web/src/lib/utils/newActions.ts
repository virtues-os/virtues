/**
 * Making a new thing, and the menu that offers all of them: the side
 * strip's + on a right-click, and the commands in search.
 *
 * Each maker takes where its result opens. The sidebar's New menu and
 * search opened with ⌘K open it in the main view, the phone's drawer opens
 * it and closes itself, and the side strip opens it as a tab in the side
 * pane.
 */
import { contextMenu, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
import { windowShellStore, type Surface } from '$lib/stores/window-shell.svelte';
import { shortcuts } from '$lib/shortcuts/registry.svelte';
import { newProject } from '$lib/utils/projectActions';
import { newTaskDialog } from '$lib/stores/newTask.svelte';
import { getLocalDateSlug } from '$lib/utils/dateUtils';
import { webPages } from '$lib/stores/webPages.svelte';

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
 * Open on a surface: in the main view as its new item, or as a tab in the
 * side pane. A route already on screen (Projects, the wiki) comes to the
 * front instead of opening twice.
 */
export function openerOn(surface: Surface): Opener {
	return (route, label) => {
		const shown = windowShellStore.findOnScreen((t) => t.route === route);
		if (shown) windowShellStore.showTab(shown.id);
		else if (surface === 'side') windowShellStore.openBeside(route, { label });
		else windowShellStore.open(route, { label, surface: 'main' });
	};
}

/** The places the menu's Go to lists. Pages and Bookmarks have no door in the sidebar. */
const GO_TO: { id: string; label: string; glyph: string; route: string }[] = [
	{ id: 'inbox', label: 'Inbox', glyph: 'inbox', route: '/inbox' },
	{ id: 'pages', label: 'Pages', glyph: 'pages', route: '/page' },
	{ id: 'wiki', label: 'Wiki', glyph: 'wiki', route: '/wiki' },
	{ id: 'bookmarks', label: 'Bookmarks', glyph: 'bookmarks', route: '/bookmarks' },
];

/**
 * A day's page, `daysAgo` before today. Dated, as an open day's route is,
 * so a day already on screen comes to the front (`openerOn`).
 */
export function dayPageRoute(daysAgo: number): string {
	const d = new Date();
	d.setDate(d.getDate() - daysAgo);
	return `/day/day_${getLocalDateSlug(d)}`;
}

/**
 * Everything you can make, each with its shortcut, and in the Mac app a web
 * page. The New menu shows the kinds by their nouns alone, since New is the icon that opened it.
 * The side strip's menu and search say "New chat" and so on. `surface` is
 * where a new chat opens; `open` is where everything else does.
 */
export function createMenuItems(open: Opener, surface: Surface, opts: { nouns?: boolean } = {}): ContextMenuItem[] {
	const label = (noun: string) => (opts.nouns ? noun : `New ${noun.toLowerCase()}`);
	const items: ContextMenuItem[] = [
		{
			id: 'new-chat',
			label: label('Chat'),
			icon: opts.nouns ? 'atlas:chats' : 'atlas:new-chat',
			shortcut: shortcuts.format('mod+n'),
			action: () => void windowShellStore.newChat(surface),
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
			id: 'new-project',
			label: label('Project'),
			icon: 'atlas:projects',
			shortcut: shortcuts.format('mod+shift+h'),
			action: () => newProject(open),
		},
	];
	if (webPages.available) {
		items.push({
			id: 'new-web-page',
			label: label('Web page'),
			icon: 'mynaui:globe',
			shortcut: shortcuts.format('mod+t'),
			action: () => void webPages.openNew(),
		});
	}
	return items;
}

/**
 * The New menu: Chat, Page, Task and Project, and Web page in the Mac app,
 * each opening in the main view
 * as its shortcut does, with Chat focused so Enter makes one. It opens
 * under `anchor`, the New icon or the row it stands in. `fit` makes it as
 * wide as the anchor: the sidebar's rows, when New is in the sidebar's top
 * row. New is in the main header instead while the sidebar is hidden.
 */
export function showNewMenu(anchor: { x: number; y: number; width: number; height: number }, fit = false): void {
	contextMenu.show({ x: anchor.x, y: anchor.y + anchor.height }, createMenuItems(openerOn('main'), 'main', { nouns: true }), {
		anchor,
		placement: 'bottom-start',
		fitAnchor: fit,
		focusFirst: true,
	});
}

/**
 * The menu of new things, opening on `surface`: the four things you can
 * make first, then today's and yesterday's pages, then the ways to reach
 * something that exists: the in-app browser (Mac only, so the caller says
 * whether it is there) and the sidebar's doors. The browser always opens
 * in the side pane, where the window's one browser lives.
 *
 * A temporary chat is a switch in a new chat's composer, so the menu does
 * not list it. Search does (`temporary`), so typing its name still finds it.
 */
export function newTabMenuItems(surface: Surface, opts: { browser: boolean; temporary?: boolean }): ContextMenuItem[] {
	const open = openerOn(surface);
	const made = createMenuItems(open, surface);
	if (opts.temporary) {
		made.splice(1, 0, {
			id: 'new-temporary-chat',
			label: 'New temporary chat',
			icon: 'mynaui:incognito',
			shortcut: shortcuts.format('mod+shift+i'),
			action: () => open('/?temporary=1', 'Temporary chat'),
		});
	}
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
				const browser = windowShellStore.findOnScreen((t) => t.type === 'browser');
				if (browser) windowShellStore.showTab(browser.id);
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
