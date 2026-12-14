import { describe, it, expect, vi, beforeEach } from 'vitest';

// The real registry loads every view (the chat among them); the shell only
// needs a route's type and label from it.
vi.mock('$lib/tabs/registry', () => ({
	tabRegistry: { chat: {}, page: {}, day: {}, skill: {}, skills: {}, browser: {} },
	parseRoute: (route: string) => ({
		type: route.startsWith('/page')
			? 'page'
			: route.startsWith('/day')
				? 'day'
				: route.startsWith('/browser')
					? 'browser'
					: 'chat',
		label: route,
		normalizedRoute: route,
		entityId: route.split('?')[0].split('/')[2],
	}),
}));

import { windowShellStore as shell } from './window-shell.svelte';

const internals = shell as unknown as {
	restoreTabState(): void;
	getTabStorageKey(): string;
	flushTabState(): void;
};

/** The routes on the window's Back and Forward, oldest first. */
function items(): string[] {
	return shell.stack.map((t) => t.route);
}

function main(): string | undefined {
	return shell.main?.route;
}

/** The routes of the main item's side set, in strip order. */
function side(): string[] {
	return shell.sideSet.tabs.map((t) => t.route);
}

/** What the side pane shows, or null while it is closed. */
function beside(): string | null {
	return shell.sideOpen ? (shell.sideTab?.route ?? null) : null;
}

beforeEach(() => {
	localStorage.clear();
	shell.stack = [];
	shell.index = 0;
	shell.sides = {};
	shell.browser = null;
	shell.focus = 'main';
	shell.closed = [];
	shell.tabs = [];
	shell.selectedTabId = null;
	shell.tabsOn = false;
	shell.homes = [];
	shell.open('/chat/chat_a');
});

describe('the main view', () => {
	it('shows a link as a new item, and Back returns', () => {
		shell.open('/page/page_1');
		expect(main()).toBe('/page/page_1');
		expect(items()).toEqual(['/chat/chat_a', '/page/page_1']);
		shell.goBack();
		expect(main()).toBe('/chat/chat_a');
		shell.goForward();
		expect(main()).toBe('/page/page_1');
	});

	it('drops Forward when something new is opened, as a browser does', () => {
		shell.open('/page/page_1');
		shell.goBack();
		shell.open('/page/page_2');
		expect(items()).toEqual(['/chat/chat_a', '/page/page_2']);
	});

	it('starts a new chat as a new item, and reuses an empty one in front', () => {
		const first = shell.newChat();
		expect(main()).toBe('/');
		expect(shell.newChat()).toBe(first);
		expect(items()).toEqual(['/chat/chat_a', '/']);
	});

	it('gives every item its own tab id', () => {
		shell.open('/page/page_1');
		shell.open('/chat/chat_a');
		const ids = new Set(shell.stack.map((t) => t.id));
		expect(ids.size).toBe(3);
	});
});

describe('opening in place', () => {
	it('keeps one item and walks back through its own history', () => {
		shell.open('/day/day_2026-12-01');
		const id = shell.main?.id;
		shell.openInPlace('/day/day_2026-12-02');
		shell.openInPlace('/day/day_2026-12-03');
		expect(items()).toEqual(['/chat/chat_a', '/day/day_2026-12-03']);
		expect(shell.main?.id).toBe(id);
		shell.goBack();
		expect(main()).toBe('/day/day_2026-12-02');
		expect(shell.main?.id).toBe(id);
	});

	it('with replace, takes the place of the entry it is on', () => {
		shell.open('/day/day_2026-12-01');
		shell.openInPlace('/day/day_2026-12-02');
		shell.openInPlace('/day/day_2026-12-03', { replace: true });
		shell.openInPlace('/day/day_2026-12-04', { replace: true });
		expect(main()).toBe('/day/day_2026-12-04');
		shell.goBack();
		expect(main()).toBe('/day/day_2026-12-01');
	});
});

describe('the side pane', () => {
	it('opens beside as a tab in the main item\'s set, without replacing one', () => {
		shell.openBeside('/page/page_1');
		shell.openBeside('/page/page_2');
		expect(main()).toBe('/chat/chat_a');
		expect(side()).toEqual(['/page/page_1', '/page/page_2']);
		shell.openBeside('/page/page_1');
		expect(side()).toEqual(['/page/page_1', '/page/page_2']);
		expect(beside()).toBe('/page/page_1');
	});

	it('brings the main item to the front rather than opening it beside too', () => {
		shell.openBeside('/page/page_1');
		shell.setFocus('side');
		shell.openBeside('/chat/chat_a');
		expect(side()).toEqual(['/page/page_1']);
		expect(shell.focus).toBe('main');
	});

	it('keeps each item\'s set, and brings it back with the item', () => {
		shell.openBeside('/page/page_1');
		shell.open('/chat/chat_b');
		expect(beside()).toBeNull();
		expect(side()).toEqual([]);
		shell.openBeside('/page/page_2');
		shell.goBack();
		expect(main()).toBe('/chat/chat_a');
		expect(beside()).toBe('/page/page_1');
		shell.goForward();
		expect(beside()).toBe('/page/page_2');
	});

	it('closes and keeps its tabs', () => {
		shell.openBeside('/page/page_1');
		shell.closeSidePane();
		expect(beside()).toBeNull();
		expect(side()).toEqual(['/page/page_1']);
		shell.openSidePane();
		expect(beside()).toBe('/page/page_1');
	});

	it('toggles closed and open again with its tabs, from the header or ⌘\\', () => {
		shell.openBeside('/page/page_1');
		shell.openBeside('/page/page_2');
		shell.showTab(shell.sideSet.tabs[0].id);
		shell.toggleSidePane();
		expect(beside()).toBeNull();
		expect(side()).toEqual(['/page/page_1', '/page/page_2']);
		shell.toggleSidePane();
		expect(beside()).toBe('/page/page_1');
		expect(side()).toEqual(['/page/page_1', '/page/page_2']);
	});

	it('opens on a new chat when the item has nothing beside it', () => {
		shell.toggleSidePane();
		expect(beside()).toBe('/');
		expect(main()).toBe('/chat/chat_a');
		shell.toggleSidePane();
		shell.toggleSidePane();
		expect(side()).toEqual(['/']);
	});

	it('closes when its last tab closes', () => {
		const id = shell.openBeside('/page/page_1');
		shell.closeTab(id);
		expect(shell.sideOpen).toBe(false);
	});

	it('makes a side tab the main item with Open here', () => {
		const id = shell.openBeside('/page/page_1');
		shell.moveToMain(id);
		expect(main()).toBe('/page/page_1');
		expect(shell.main?.id).toBe(id);
		shell.goBack();
		expect(main()).toBe('/chat/chat_a');
		expect(side()).toEqual([]);
	});

	it('finds a thing only on screen, so one open under another item opens again', () => {
		shell.openBeside('/page/page_1');
		shell.open('/chat/chat_b');
		expect(shell.findOnScreen((t) => t.route === '/page/page_1')).toBeUndefined();
		shell.openBeside('/page/page_1');
		expect(side()).toEqual(['/page/page_1']);
		expect(shell.getAllTabs().filter((t) => t.route === '/page/page_1')).toHaveLength(2);
	});

	it('brings the thing to the front when it is already beside', () => {
		shell.openBeside('/page/page_1');
		shell.open('/page/page_1', { focusExisting: true });
		expect(main()).toBe('/chat/chat_a');
		expect(beside()).toBe('/page/page_1');
		expect(shell.focus).toBe('side');
	});

	it('reopens the side tab closed last under this item, with its history', () => {
		const id = shell.openBeside('/page/page_1');
		shell.setFocus('side');
		shell.open('/page/page_2');
		shell.closeTab(id);
		shell.open('/chat/chat_b');
		expect(shell.reopenClosedTab()).toBeNull();
		shell.goBack();
		shell.reopenClosedTab();
		expect(beside()).toBe('/page/page_2');
		shell.goBack('side');
		expect(beside()).toBe('/page/page_1');
	});

	it('keeps the browser beside whatever the main item is', () => {
		shell.openBeside('/browser?url=a', { label: 'A' });
		expect(beside()).toBe('/browser?url=a');
		shell.open('/chat/chat_b');
		expect(beside()).toBe('/browser?url=a');
		expect(shell.sideTabs).toHaveLength(1);
	});
});

describe('calls from the side pane', () => {
	beforeEach(() => {
		shell.openBeside('/day/day_2026-03-01');
		shell.setFocus('side');
	});

	it('move the side tab in place and leave the main item', () => {
		shell.open('/page/page_1');
		expect(main()).toBe('/chat/chat_a');
		expect(beside()).toBe('/page/page_1');
		expect(side()).toEqual(['/page/page_1']);
		shell.goBack();
		expect(beside()).toBe('/day/day_2026-03-01');
	});

	it('step a day page to the next day there', () => {
		shell.open('/day/day_2026-03-02');
		expect(main()).toBe('/chat/chat_a');
		expect(beside()).toBe('/day/day_2026-03-02');
		expect(items()).toEqual(['/chat/chat_a']);
	});

	it('open beside into the same strip', () => {
		shell.openBeside('/page/page_1');
		expect(side()).toEqual(['/day/day_2026-03-01', '/page/page_1']);
	});

	it('act on the main item again once it is clicked in', () => {
		shell.setFocus('main');
		shell.open('/page/page_1');
		expect(main()).toBe('/page/page_1');
		expect(items()).toEqual(['/chat/chat_a', '/page/page_1']);
	});

	it('name a surface outright', () => {
		shell.open('/page/page_1', { surface: 'main' });
		expect(main()).toBe('/page/page_1');
	});
});

describe('a new chat', () => {
	it('carries its side set to its id when its first turn is saved', () => {
		const chat = shell.newChat();
		shell.openBeside('/page/page_1');
		expect(Object.keys(shell.sides)).toEqual([chat]);
		shell.updateTab(chat, { route: '/chat/chat_new' });
		expect(Object.keys(shell.sides)).toEqual(['/chat/chat_new']);
		expect(beside()).toBe('/page/page_1');
	});

	it('never shares a set with another new chat', () => {
		shell.newChat();
		shell.openBeside('/page/page_1');
		shell.open('/page/page_2');
		shell.newChat();
		expect(main()).toBe('/');
		expect(beside()).toBeNull();
		expect(side()).toEqual([]);
	});

	it('gets the pages the assistant makes in its own set, even from behind', () => {
		const chat = shell.newChat();
		shell.updateTab(chat, { route: '/chat/chat_new' });
		shell.open('/page/page_2');
		shell.openBesideChat('/page/page_made', { chat });
		expect(beside()).toBeNull();
		shell.goBack();
		expect(beside()).toBe('/page/page_made');
	});
});

describe("the browser's Back and Forward", () => {
	it('move across items, each with its set as it is now', () => {
		shell.openBeside('/page/page_1');
		shell.open('/chat/chat_b');
		shell.handleDeepLink('/chat/chat_a', '/page/page_1', true);
		expect(main()).toBe('/chat/chat_a');
		expect(beside()).toBe('/page/page_1');
		shell.handleDeepLink('/chat/chat_b', null, true);
		expect(main()).toBe('/chat/chat_b');
		expect(beside()).toBeNull();
	});

	it('leave the side pane open on an address without ?right=', () => {
		shell.open('/page/page_1');
		shell.openBeside('/page/page_2');
		shell.goBack();
		shell.handleDeepLink('/page/page_1', null, true);
		expect(beside()).toBe('/page/page_2');
	});

	it('go back to the new chat a place was opened from', () => {
		shell.newChat();
		shell.open('/inbox');
		shell.handleDeepLink('/', null, true);
		expect(main()).toBe('/');
		expect(shell.canGoForward()).toBe(true);
	});

	it('find an item further back than one step', () => {
		shell.open('/page/page_1');
		shell.open('/page/page_2');
		shell.handleDeepLink('/chat/chat_a', null, true);
		expect(main()).toBe('/chat/chat_a');
		expect(items()).toEqual(['/chat/chat_a', '/page/page_1', '/page/page_2']);
	});

	it('leave the saved shell alone when the app loads at /', () => {
		shell.handleDeepLink('/', null);
		expect(main()).toBe('/chat/chat_a');
	});

	it('close the side pane for a typed address without ?right=', () => {
		shell.openBeside('/page/page_1');
		shell.handleDeepLink('/chat/chat_a', null);
		expect(beside()).toBeNull();
		expect(side()).toEqual(['/page/page_1']);
	});

	it('open a typed ?right= beside', () => {
		shell.handleDeepLink('/chat/chat_a', '/page/page_1');
		expect(beside()).toBe('/page/page_1');
	});
});

describe('a temporary chat', () => {
	it('stays when you switch to another item', () => {
		shell.open('/chat?temporary=1');
		const ghost = shell.main!.id;
		shell.open('/page/page_1');
		expect(shell.getAllTabs().some((t) => t.id === ghost)).toBe(true);
	});

	it('is not dropped with Forward when something new opens', () => {
		shell.open('/chat?temporary=1');
		const ghost = shell.main!.id;
		shell.goBack();
		shell.open('/page/page_1');
		expect(shell.stack.some((t) => t.id === ghost)).toBe(true);
		expect(main()).toBe('/page/page_1');
	});
});

describe('deleting a thing', () => {
	it('takes it off the window and goes back one step', () => {
		shell.openBeside('/page/page_2');
		shell.open('/page/page_1');
		shell.openBeside('/page/page_3');
		shell.closeTabsByRoute('/page/page_1');
		expect(items()).toEqual(['/chat/chat_a']);
		expect(beside()).toBe('/page/page_2');
		expect(shell.sides['/page/page_1']).toBeUndefined();
	});

	it('does not bring back a tab closed because its thing was deleted', () => {
		shell.openBeside('/page/page_1');
		shell.closeTabsByRoute('/page/page_1');
		expect(shell.reopenClosedTab()).toBeNull();
	});

	it('leaves a new chat when the only item goes', () => {
		shell.closeTabsByRoute('/chat/chat_a');
		expect(items()).toEqual(['/']);
	});
});

describe('restoring the saved shell', () => {
	it('keeps its saved state under a key the per-space sweep leaves alone', () => {
		expect(internals.getTabStorageKey().startsWith('virtues-window-tabs-')).toBe(false);
	});

	it('drops a tab whose type no longer exists and keeps the rest', () => {
		localStorage.setItem(
			internals.getTabStorageKey(),
			JSON.stringify({
				version: 11,
				index: 0,
				focus: 'main',
				browser: null,
				sideWidth: 520,
				stack: [{ id: 't1', type: 'skill', label: 'Tea log', route: '/site/tea-log' }],
				sides: {
					'/site/tea-log': {
						open: true,
						activeTabId: 't3',
						tabs: [
							{ id: 't2', type: 'gone', label: 'Old', route: '/gone' },
							{ id: 't3', type: 'skills', label: 'Sites', route: '/sites' },
						],
					},
				},
			}),
		);
		internals.restoreTabState();
		expect(main()).toBe('/site/tea-log');
		expect(shell.sideSet.tabs.map((t) => t.type)).toEqual(['skills']);
		expect(beside()).toBe('/sites');
		expect(shell.sideWidth).toBe(520);
	});
});

describe('migrating the tabs from before the side pane', () => {
	const legacy = (panes: unknown[], activePaneId = 'left') =>
		localStorage.setItem('virtues-window-tabs', JSON.stringify({ version: 10, activePaneId, panes }));
	const tab = (id: string, route: string, extra: Record<string, unknown> = {}) => ({
		id,
		type: route.startsWith('/page') ? 'page' : 'chat',
		label: id,
		route,
		createdAt: 1,
		...extra,
	});

	it('makes the left pane\'s tab the main item and keeps every other tab beside it, closed', () => {
		legacy([
			{
				id: 'left',
				width: 50,
				activeTabId: 'l2',
				tabs: [tab('l1', '/page/page_1'), tab('l2', '/chat/chat_x'), tab('l3', '/chat?temporary=1')],
			},
			{ id: 'right', width: 50, activeTabId: 'r2', tabs: [tab('r1', '/page/page_2'), tab('r2', '/page/page_3')] },
		]);
		internals.restoreTabState();
		expect(main()).toBe('/chat/chat_x');
		expect(shell.main?.id).toBe('l2');
		expect(side()).toEqual(['/page/page_2', '/page/page_3', '/page/page_1', '/chat?temporary=1']);
		expect(shell.sideSet.activeTabId).toBe('r2');
		expect(shell.sideOpen).toBe(false);
		expect(localStorage.getItem('virtues-window-shell')).not.toBeNull();
		expect(localStorage.getItem('virtues-window-tabs')).not.toBeNull();
	});

	it('turns the main tab\'s history into the window\'s Back', () => {
		legacy([
			{
				id: 'left',
				width: 100,
				activeTabId: 'l1',
				tabs: [tab('l1', '/page/page_1', { history: ['/chat/chat_x', '/page/page_1', '/page/page_2'], historyIndex: 1 })],
			},
		]);
		internals.restoreTabState();
		expect(items()).toEqual(['/chat/chat_x', '/page/page_1', '/page/page_2']);
		expect(main()).toBe('/page/page_1');
		shell.goBack();
		expect(main()).toBe('/chat/chat_x');
	});

	it('runs once: the shell saved since is what restores', () => {
		legacy([{ id: 'left', width: 100, activeTabId: 'l1', tabs: [tab('l1', '/page/page_1')] }]);
		internals.restoreTabState();
		shell.open('/page/page_9');
		(shell as unknown as { flushTabState(): void }).flushTabState();
		internals.restoreTabState();
		expect(main()).toBe('/page/page_9');
	});

	it('opens a new chat when there is nothing to migrate', () => {
		internals.restoreTabState();
		expect(items()).toEqual(['/']);
	});
});

describe('tabs on top', () => {
	/** The strip's tabs, by the route each shows. */
	function strip(): (string | null)[] {
		return shell.stripTabs.map((t) => t.front?.route ?? null);
	}

	function selected(): string | undefined {
		return shell.stripTabs.find((t) => t.id === shell.selectedTabId)?.front?.route;
	}

	it('starts with the main item as the one tab, keeping its Back', () => {
		shell.open('/page/page_1');
		shell.setTabsMode(true);
		expect(strip()).toEqual(['/page/page_1']);
		shell.goBack();
		expect(main()).toBe('/chat/chat_a');
	});

	it('gives each tab its own Back and Forward', () => {
		shell.setTabsMode(true);
		shell.openTab('/page/page_1');
		shell.open('/page/page_2');
		expect(strip()).toEqual(['/chat/chat_a', '/page/page_2']);
		shell.selectTab(shell.stripTabs[0].id);
		expect(main()).toBe('/chat/chat_a');
		expect(shell.canGoBack()).toBe(false);
		shell.selectTab(shell.stripTabs[1].id);
		shell.goBack();
		expect(main()).toBe('/page/page_1');
	});

	it('opens a new tab right after the selected one, and selects a tab that shows the route already', () => {
		shell.setTabsMode(true);
		shell.openTab('/page/page_1');
		shell.selectTab(shell.stripTabs[0].id);
		shell.openTab('/page/page_2');
		expect(strip()).toEqual(['/chat/chat_a', '/page/page_2', '/page/page_1']);
		shell.openTab('/page/page_1');
		expect(selected()).toBe('/page/page_1');
		expect(shell.stripTabs).toHaveLength(3);
	});

	it('closes the selected tab to the one on its right, else its left', () => {
		shell.setTabsMode(true);
		shell.openTab('/page/page_1');
		shell.openTab('/page/page_2');
		shell.selectTab(shell.stripTabs[1].id);
		shell.closeSelectedTab();
		expect(strip()).toEqual(['/chat/chat_a', '/page/page_2']);
		expect(selected()).toBe('/page/page_2');
		shell.closeSelectedTab();
		expect(selected()).toBe('/chat/chat_a');
	});

	it('leaves a new chat when the last plain tab closes', () => {
		shell.setTabsMode(true);
		shell.closeSelectedTab();
		expect(strip()).toEqual(['/']);
	});

	it('reopens the tab closed last where it was, with its Back', () => {
		shell.setTabsMode(true);
		shell.openTab('/page/page_1');
		shell.open('/page/page_2');
		shell.openTab('/page/page_3');
		shell.selectTab(shell.stripTabs[1].id);
		shell.closeSelectedTab();
		expect(strip()).toEqual(['/chat/chat_a', '/page/page_3']);
		shell.reopenClosedTab();
		expect(strip()).toEqual(['/chat/chat_a', '/page/page_2', '/page/page_3']);
		expect(selected()).toBe('/page/page_2');
		shell.goBack();
		expect(main()).toBe('/page/page_1');
	});

	it('keeps Recently closed across a restart', () => {
		shell.setTabsMode(true);
		shell.openTab('/page/page_1');
		shell.closeSelectedTab();
		internals.flushTabState();
		shell.closed = [];
		internals.restoreTabState();
		expect(shell.closed.map((e) => e.tab && ('stack' in e.tab ? e.tab.stack[0].route : e.tab.route))).toEqual([
			'/page/page_1',
		]);
	});

	it('restores the tabs and the selected one after a restart', () => {
		shell.setTabsMode(true);
		shell.openTab('/page/page_1');
		shell.open('/page/page_2');
		internals.flushTabState();
		shell.tabs = [];
		internals.restoreTabState();
		expect(shell.tabsOn).toBe(true);
		expect(strip()).toEqual(['/chat/chat_a', '/page/page_2']);
		expect(main()).toBe('/page/page_2');
		shell.goBack();
		expect(main()).toBe('/page/page_1');
	});

	it('loads a shell saved before the tabs with none', () => {
		localStorage.setItem(
			internals.getTabStorageKey(),
			JSON.stringify({ version: 11, index: 0, stack: [{ id: 't1', type: 'page', label: 'P', route: '/page/page_1' }] }),
		);
		internals.restoreTabState();
		expect(main()).toBe('/page/page_1');
		expect(shell.tabs).toEqual([]);
		expect(shell.tabsOn).toBe(false);
	});

	it('leaves the tabs as they were when the sidebar shows, and adds the item you moved to', () => {
		shell.setTabsMode(true);
		shell.openTab('/page/page_1');
		shell.setTabsMode(false);
		shell.open('/page/page_2');
		shell.setTabsMode(true);
		expect(strip()).toEqual(['/chat/chat_a', '/page/page_1', '/page/page_2']);
		expect(selected()).toBe('/page/page_2');
		shell.goBack();
		expect(main()).toBe('/page/page_1');
	});

	it('selects the tab you left when nothing moved while the sidebar showed', () => {
		shell.setTabsMode(true);
		shell.openTab('/page/page_1');
		shell.setTabsMode(false);
		shell.setTabsMode(true);
		expect(strip()).toEqual(['/chat/chat_a', '/page/page_1']);
		expect(selected()).toBe('/page/page_1');
	});

	it('never names two views with one id after the sidebar comes and goes', () => {
		shell.setTabsMode(true);
		shell.openTab('/page/page_1');
		shell.setTabsMode(false);
		shell.open('/page/page_2');
		shell.setTabsMode(true);
		const ids = shell.getAllTabs().map((t) => t.id);
		expect(new Set(ids).size).toBe(ids.length);
	});

	it('puts the doors first, each opening its tab on first use', () => {
		shell.setTabsMode(true);
		shell.setHomes(['/inbox', '/page/page_9']);
		expect(strip()).toEqual([null, null, '/chat/chat_a']);
		shell.selectTab(shell.stripTabs[0].id);
		expect(main()).toBe('/inbox');
		expect(strip()).toEqual(['/inbox', null, '/chat/chat_a']);
	});

	it('keeps a link inside a door in its tab, and picking the door again goes to its front page', () => {
		shell.setTabsMode(true);
		shell.setHomes(['/inbox']);
		shell.selectTab(shell.stripTabs[0].id);
		shell.open('/page/page_1');
		expect(strip()).toEqual(['/page/page_1', '/chat/chat_a']);
		shell.selectTab(shell.stripTabs[0].id);
		expect(main()).toBe('/inbox');
		shell.goBack();
		expect(main()).toBe('/page/page_1');
	});

	it('never closes a door', () => {
		shell.setTabsMode(true);
		shell.setHomes(['/inbox']);
		shell.selectTab(shell.stripTabs[0].id);
		shell.closeSelectedTab();
		expect(strip()).toEqual(['/inbox', '/chat/chat_a']);
	});

	it('makes a tab showing a new door\'s route that door\'s tab, and the first plain tab again when the door goes', () => {
		shell.setTabsMode(true);
		shell.openTab('/page/page_1');
		shell.openTab('/page/page_2');
		shell.setHomes(['/page/page_2']);
		expect(strip()).toEqual(['/page/page_2', '/chat/chat_a', '/page/page_1']);
		shell.setHomes([]);
		expect(strip()).toEqual(['/page/page_2', '/chat/chat_a', '/page/page_1']);
		expect(shell.stripTabs[0].home).toBeNull();
	});

	it('starts a new chat in a new tab, or selects the empty one', () => {
		shell.setTabsMode(true);
		shell.newChat();
		expect(strip()).toEqual(['/chat/chat_a', '/']);
		shell.selectTab(shell.stripTabs[0].id);
		shell.newChat();
		expect(selected()).toBe('/');
		expect(shell.stripTabs).toHaveLength(2);
	});

	it('steps through the tabs with the keys, doors counted', () => {
		shell.setTabsMode(true);
		shell.setHomes(['/inbox']);
		shell.openTab('/page/page_1');
		shell.selectTabAt(1);
		expect(main()).toBe('/inbox');
		shell.selectTabAt(9);
		expect(main()).toBe('/page/page_1');
		shell.cycleMainTab(1);
		expect(main()).toBe('/inbox');
		shell.cycleMainTab(-1);
		expect(main()).toBe('/page/page_1');
	});

	it('updates an item on another tab, as a chat naming itself in the background', () => {
		shell.setTabsMode(true);
		const id = shell.newChat();
		shell.selectTab(shell.stripTabs[0].id);
		shell.updateTab(id, { route: '/chat/chat_new' });
		expect(strip()).toEqual(['/chat/chat_a', '/chat/chat_new']);
	});

	it('brings each item\'s side set with its tab', () => {
		shell.setTabsMode(true);
		shell.openBeside('/page/page_1');
		shell.openTab('/page/page_2');
		expect(beside()).toBeNull();
		shell.selectTab(shell.stripTabs[0].id);
		expect(beside()).toBe('/page/page_1');
	});

	it('makes a side tab dropped on the strip a tab of its own', () => {
		shell.setTabsMode(true);
		const id = shell.openBeside('/page/page_1');
		shell.moveToStrip(id, 1);
		expect(strip()).toEqual(['/chat/chat_a', '/page/page_1']);
		expect(shell.main?.id).toBe(id);
		expect(side()).toEqual([]);
	});

	it('opens a strip tab dropped beside in the side pane, keeping its id', () => {
		shell.setTabsMode(true);
		const id = shell.openTab('/page/page_1');
		const dropped = shell.stripTabs[1].id;
		shell.selectTab(shell.stripTabs[0].id);
		shell.moveBeside(dropped);
		expect(strip()).toEqual(['/chat/chat_a']);
		expect(main()).toBe('/chat/chat_a');
		expect(beside()).toBe('/page/page_1');
		expect(shell.sideTab?.id).toBe(id);
	});

	it('opens the tab you are on beside the tab on its right', () => {
		shell.setTabsMode(true);
		shell.openTab('/page/page_1');
		shell.openTab('/page/page_2');
		shell.selectTab(shell.stripTabs[1].id);
		shell.moveBeside(shell.stripTabs[1].id);
		expect(strip()).toEqual(['/chat/chat_a', '/page/page_2']);
		expect(main()).toBe('/page/page_2');
		expect(beside()).toBe('/page/page_1');
	});

	it('keeps the last tab when it is the one you are on', () => {
		shell.setTabsMode(true);
		const only = shell.stripTabs[0].id;
		expect(shell.canMoveBeside(only)).toBe(false);
		shell.moveBeside(only);
		expect(strip()).toEqual(['/chat/chat_a']);
		expect(beside()).toBeNull();
	});

	it('orders the plain tabs as dragged, the doors staying first', () => {
		shell.setTabsMode(true);
		shell.setHomes(['/inbox']);
		shell.openTab('/page/page_1');
		const [, a, b] = shell.stripTabs;
		shell.setStripOrder([b.id, a.id]);
		expect(strip()).toEqual([null, '/page/page_1', '/chat/chat_a']);
	});

	it('closes a deleted thing on every tab', () => {
		shell.setTabsMode(true);
		shell.openTab('/page/page_1');
		shell.selectTab(shell.stripTabs[0].id);
		shell.closeTabsByRoute('/page/page_1');
		expect(strip()).toEqual(['/chat/chat_a']);
	});
});
