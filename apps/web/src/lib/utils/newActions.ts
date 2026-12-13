/**
 * Making a new thing, and the menu that offers all of them: the side
 * strip's + on a right-click, and the commands in search.
 *
 * Each maker takes where its result opens. The sidebar's Create row, the
 * main header's New and search opened with ⌘K open it in the main view, the phone's drawer opens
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
import { projectStore } from '$lib/stores/project.svelte';
import { WIKI_MODE } from '$lib/sidebar/modes';
import { SKILLS_ROUTE } from '$lib/skills/routes';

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
		// In tabs on top a new thing, or a place, opens as a tab of its own.
		else if (windowShellStore.tabsOn) windowShellStore.openTab(route, { label });
		else windowShellStore.open(route, { label, surface: 'main' });
	};
}

type Place = { id: string; label: string; glyph: string; route: string };

const PLACES = {
	inbox: { id: 'inbox', label: 'Inbox', glyph: 'inbox', route: '/inbox' },
	pages: { id: 'pages', label: 'Pages', glyph: 'pages', route: '/page' },
	wiki: { id: 'wiki', label: 'Wiki', glyph: 'wiki', route: '/wiki' },
	bookmarks: { id: 'bookmarks', label: 'Bookmarks', glyph: 'bookmarks', route: '/bookmarks' },
	skills: { id: 'skills', label: 'Skills', glyph: 'skills', route: SKILLS_ROUTE },
	projects: { id: 'projects', label: 'Projects', glyph: 'projects', route: '/projects' },
} satisfies Record<string, Place>;

/** The places the tab strip's Go to lists. Pages and Bookmarks have no door in the sidebar. */
const GO_TO: Place[] = [PLACES.inbox, PLACES.pages, PLACES.wiki, PLACES.bookmarks];

const placeItem = (p: Place, open: Opener): ContextMenuItem => ({
	id: `go-${p.id}`,
	label: p.label,
	icon: `atlas:${p.glyph}`,
	action: () => open(p.route, p.label),
});

/** The most projects Go to lists. The Projects row itself opens the page with all of them. */
const GO_TO_PROJECTS = 12;

/**
 * A day's page, `daysAgo` before today. Dated, as an open day's route is,
 * so a day already on screen comes to the front (`openerOn`).
 */
export function dayPageRoute(daysAgo: number): string {
	const d = new Date();
	d.setDate(d.getDate() - daysAgo);
	return `/day/day_${getLocalDateSlug(d)}`;
}

/** Today's and yesterday's pages. */
function dayItems(open: Opener): ContextMenuItem[] {
	return [
		{ id: 'today', label: 'Today', icon: 'atlas:day', action: () => open(dayPageRoute(0), 'Today') },
		{ id: 'yesterday', label: 'Yesterday', icon: 'atlas:calendar', action: () => open(dayPageRoute(1), 'Yesterday') },
	];
}

/**
 * The sidebar's Go to: every place that has no row of its own. Wiki and
 * Projects are places with places in them: the row opens the place, and its
 * submenu lists the wiki's sections (`WIKI_MODE`, less Today, which is
 * below) or your projects in your order. Menus go two deep and no further.
 * The Inbox is listed only when its door is hidden (`inbox`), so it can
 * always be reached from the sidebar.
 */
export function goToMenuItems(open: Opener, opts: { inbox?: boolean } = {}): ContextMenuItem[] {
	const sections = WIKI_MODE.rows.filter((r) => r.id !== 'today');
	const wiki: ContextMenuItem = {
		...placeItem(PLACES.wiki, open),
		submenu: sections.map((r, i) => ({
			id: `go-wiki-${r.id}`,
			label: r.label,
			icon: r.glyph ? `atlas:${r.glyph}` : undefined,
			dividerBefore: i > 0 && r.group !== sections[i - 1].group,
			action: () => open(r.href, r.label),
		})),
	};
	const active = projectStore.projects.filter((p) => !p.archived_at).slice(0, GO_TO_PROJECTS);
	const projects: ContextMenuItem = {
		...placeItem(PLACES.projects, open),
		submenu: active.length
			? active.map((p) => ({
					id: `go-project-${p.id}`,
					label: p.name,
					icon: 'atlas:projects',
					action: () => open(`/project/${p.id}`, p.name),
				}))
			: undefined,
	};
	const days = dayItems(open);
	days[0].dividerBefore = true;
	return [
		...(opts.inbox ? [placeItem(PLACES.inbox, open)] : []),
		wiki,
		placeItem(PLACES.skills, open),
		projects,
		{ ...placeItem(PLACES.pages, open), dividerBefore: true },
		placeItem(PLACES.bookmarks, open),
		...days,
	];
}

/** The box of the row or icon a menu opens from. */
type RowBox = { x: number; y: number; width: number; height: number };

/**
 * The menu of the sidebar's Create or Go to row, beside the row, or under
 * the icon with `below` (the tab strip's + and Go to). `hover` opens it as
 * the pointer rests there: it then closes when the pointer leaves and takes
 * no keys (`contextMenu.hoverOwned`). Pressed, it stays until a choice or a
 * press elsewhere, with its first row reached so Create then Enter is a chat.
 */
export function showSidebarMenu(
	which: 'create' | 'go-to',
	row: RowBox,
	opts: { hover?: boolean; inbox?: boolean; below?: boolean } = {},
): void {
	const open = openerOn('main');
	const items = which === 'create' ? createMenuItems(open, 'main', { nouns: true }) : goToMenuItems(open, { inbox: opts.inbox });
	const at = opts.below ? { x: row.x, y: row.y + row.height } : { x: row.x + row.width, y: row.y };
	contextMenu.show(at, items, {
		anchor: row,
		placement: opts.below ? 'bottom-start' : 'right-start',
		hover: opts.hover,
		focusFirst: !opts.hover,
	});
}

/**
 * Everything you can make, each with its shortcut, and in the Mac app a web
 * page. The New menu and the Create row show the kinds by their nouns
 * alone, since New or Create is what opened them.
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
 * under `anchor`, the New icon in the main header, which is there while
 * the sidebar is hidden. With the sidebar shown, its Create row opens the
 * same items (`showSidebarMenu`).
 */
export function showNewMenu(anchor: RowBox): void {
	contextMenu.show({ x: anchor.x, y: anchor.y + anchor.height }, createMenuItems(openerOn('main'), 'main', { nouns: true }), {
		anchor,
		placement: 'bottom-start',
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
	const days = dayItems(open);
	days[days.length - 1].dividerAfter = true;
	const items: ContextMenuItem[] = [...made, ...days];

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
			submenu: GO_TO.map((p) => placeItem(p, open)),
		},
	);

	return items;
}
