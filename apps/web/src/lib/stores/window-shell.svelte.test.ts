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
	closedTabs: unknown[];
	restoreTabState(): void;
	getTabStorageKey(): string;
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
	return shell.isSplit ? (shell.sideTab?.route ?? null) : null;
}

beforeEach(() => {
	localStorage.clear();
	shell.stack = [];
	shell.index = 0;
	shell.sides = {};
	shell.browser = null;
	shell.focus = 'main';
	internals.closedTabs = [];
	shell.openTabFromRoute('/chat/chat_a');
});

describe('the main view', () => {
	it('shows a link as a new item, and Back returns', () => {
		shell.openTabFromRoute('/page/page_1');
		expect(main()).toBe('/page/page_1');
		expect(items()).toEqual(['/chat/chat_a', '/page/page_1']);
		shell.goBack();
		expect(main()).toBe('/chat/chat_a');
		shell.goForward();
		expect(main()).toBe('/page/page_1');
	});

	it('drops Forward when something new is opened, as a browser does', () => {
		shell.openTabFromRoute('/page/page_1');
		shell.goBack();
		shell.openTabFromRoute('/page/page_2');
		expect(items()).toEqual(['/chat/chat_a', '/page/page_2']);
	});

	it('starts a new chat as a new item, and reuses an empty one in front', () => {
		const first = shell.newChat();
		expect(main()).toBe('/');
		expect(shell.newChat()).toBe(first);
		expect(items()).toEqual(['/chat/chat_a', '/']);
	});

	it('gives every item its own tab id', () => {
		shell.openTabFromRoute('/page/page_1');
		shell.openTabFromRoute('/chat/chat_a');
		const ids = new Set(shell.stack.map((t) => t.id));
		expect(ids.size).toBe(3);
	});
});

describe('the side pane', () => {
	it('opens beside as a tab in the main item\'s set, without replacing one', () => {
		shell.openRouteBeside('/page/page_1');
		shell.openRouteBeside('/page/page_2');
		expect(main()).toBe('/chat/chat_a');
		expect(side()).toEqual(['/page/page_1', '/page/page_2']);
		shell.openRouteBeside('/page/page_1');
		expect(side()).toEqual(['/page/page_1', '/page/page_2']);
		expect(beside()).toBe('/page/page_1');
	});

	it('takes a ⌘-click, which used to make a new tab', () => {
		shell.openTabFromRoute('/page/page_1', { forceNew: true });
		expect(main()).toBe('/chat/chat_a');
		expect(beside()).toBe('/page/page_1');
	});

	it('keeps each item\'s set, and brings it back with the item', () => {
		shell.openRouteBeside('/page/page_1');
		shell.openTabFromRoute('/chat/chat_b');
		expect(beside()).toBeNull();
		expect(side()).toEqual([]);
		shell.openRouteBeside('/page/page_2');
		shell.goBack();
		expect(main()).toBe('/chat/chat_a');
		expect(beside()).toBe('/page/page_1');
		shell.goForward();
		expect(beside()).toBe('/page/page_2');
	});

	it('closes and keeps its tabs', () => {
		shell.openRouteBeside('/page/page_1');
		shell.disableSplit();
		expect(beside()).toBeNull();
		expect(side()).toEqual(['/page/page_1']);
		shell.enableSplit();
		expect(beside()).toBe('/page/page_1');
	});

	it('toggles closed and open again with its tabs, from the header or ⌘\\', () => {
		shell.openRouteBeside('/page/page_1');
		shell.openRouteBeside('/page/page_2');
		shell.setActiveTab(shell.sideSet.tabs[0].id);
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
		const id = shell.openRouteBeside('/page/page_1');
		shell.closeTab(id);
		expect(shell.isSplit).toBe(false);
	});

	it('makes a side tab the main item with Open here', () => {
		const id = shell.openRouteBeside('/page/page_1');
		shell.moveTabAcross(id);
		expect(main()).toBe('/page/page_1');
		expect(shell.main?.id).toBe(id);
		shell.goBack();
		expect(main()).toBe('/chat/chat_a');
		expect(side()).toEqual([]);
	});

	it('finds a thing only on screen, so one open under another item opens again', () => {
		shell.openRouteBeside('/page/page_1');
		shell.openTabFromRoute('/chat/chat_b');
		expect(shell.findTab((t) => t.route === '/page/page_1')).toBeUndefined();
		shell.openRouteBeside('/page/page_1');
		expect(side()).toEqual(['/page/page_1']);
		expect(shell.getAllTabs().filter((t) => t.route === '/page/page_1')).toHaveLength(2);
	});

	it('brings the thing to the front when it is already beside', () => {
		shell.openRouteBeside('/page/page_1');
		shell.openTabFromRoute('/page/page_1', { focusExisting: true });
		expect(main()).toBe('/chat/chat_a');
		expect(beside()).toBe('/page/page_1');
		expect(shell.focus).toBe('side');
	});

	it('reopens the side tab closed last under this item, with its history', () => {
		const id = shell.openRouteBeside('/page/page_1');
		shell.setActivePane('right');
		shell.openTabFromRoute('/page/page_2');
		shell.closeTab(id);
		shell.openTabFromRoute('/chat/chat_b');
		expect(shell.reopenClosedTab()).toBeNull();
		shell.goBack();
		shell.reopenClosedTab();
		expect(beside()).toBe('/page/page_2');
		shell.goBack('right');
		expect(beside()).toBe('/page/page_1');
	});

	it('keeps the browser beside whatever the main item is', () => {
		shell.openAside({ type: 'browser', route: '/browser?url=a', label: 'A', icon: 'mynaui:globe' });
		expect(beside()).toBe('/browser?url=a');
		shell.openTabFromRoute('/chat/chat_b');
		expect(beside()).toBe('/browser?url=a');
		expect(shell.sideTabs).toHaveLength(1);
	});
});

describe('calls from the side pane', () => {
	beforeEach(() => {
		shell.openRouteBeside('/day/day_2026-03-01');
		shell.setActivePane('right');
	});

	it('move the side tab in place and leave the main item', () => {
		shell.openTabFromRoute('/page/page_1');
		expect(main()).toBe('/chat/chat_a');
		expect(beside()).toBe('/page/page_1');
		expect(side()).toEqual(['/page/page_1']);
		shell.goBack();
		expect(beside()).toBe('/day/day_2026-03-01');
	});

	it('step a day page to the next day there', () => {
		shell.navigate('/day/day_2026-03-02');
		expect(main()).toBe('/chat/chat_a');
		expect(beside()).toBe('/day/day_2026-03-02');
		expect(items()).toEqual(['/chat/chat_a']);
	});

	it('open beside into the same strip', () => {
		shell.openRouteBeside('/page/page_1');
		expect(side()).toEqual(['/day/day_2026-03-01', '/page/page_1']);
	});

	it('act on the main item again once it is clicked in', () => {
		shell.setActivePane('left');
		shell.openTabFromRoute('/page/page_1');
		expect(main()).toBe('/page/page_1');
		expect(items()).toEqual(['/chat/chat_a', '/page/page_1']);
	});

	it('name a surface outright with paneId', () => {
		shell.openTabFromRoute('/page/page_1', { paneId: 'left' });
		expect(main()).toBe('/page/page_1');
	});
});

describe('a new chat', () => {
	it('carries its side set to its id when its first turn is saved', () => {
		const chat = shell.newChat();
		shell.openRouteBeside('/page/page_1');
		expect(Object.keys(shell.sides)).toEqual([chat]);
		shell.updateTab(chat, { route: '/chat/chat_new' });
		expect(Object.keys(shell.sides)).toEqual(['/chat/chat_new']);
		expect(beside()).toBe('/page/page_1');
	});

	it('never shares a set with another new chat', () => {
		shell.newChat();
		shell.openRouteBeside('/page/page_1');
		shell.openTabFromRoute('/page/page_2');
		shell.newChat();
		expect(main()).toBe('/');
		expect(beside()).toBeNull();
		expect(side()).toEqual([]);
	});

	it('gets the pages the assistant makes in its own set, even from behind', () => {
		const chat = shell.newChat();
		shell.updateTab(chat, { route: '/chat/chat_new' });
		shell.openTabFromRoute('/page/page_2');
		shell.openRouteInSplitOrActive('/page/page_made', undefined, chat);
		expect(beside()).toBeNull();
		shell.goBack();
		expect(beside()).toBe('/page/page_made');
	});
});

describe("the browser's Back and Forward", () => {
	it('move across items, each with its set as it is now', () => {
		shell.openRouteBeside('/page/page_1');
		shell.openTabFromRoute('/chat/chat_b');
		shell.handleDeepLink('/chat/chat_a', '/page/page_1', true);
		expect(main()).toBe('/chat/chat_a');
		expect(beside()).toBe('/page/page_1');
		shell.handleDeepLink('/chat/chat_b', null, true);
		expect(main()).toBe('/chat/chat_b');
		expect(beside()).toBeNull();
	});

	it('leave the side pane open on an address without ?right=', () => {
		shell.openTabFromRoute('/page/page_1');
		shell.openRouteBeside('/page/page_2');
		shell.goBack();
		shell.handleDeepLink('/page/page_1', null, true);
		expect(beside()).toBe('/page/page_2');
	});

	it('go back to the new chat a place was opened from', () => {
		shell.newChat();
		shell.openTabFromRoute('/inbox');
		shell.handleDeepLink('/', null, true);
		expect(main()).toBe('/');
		expect(shell.canGoForward()).toBe(true);
	});

	it('find an item further back than one step', () => {
		shell.openTabFromRoute('/page/page_1');
		shell.openTabFromRoute('/page/page_2');
		shell.handleDeepLink('/chat/chat_a', null, true);
		expect(main()).toBe('/chat/chat_a');
		expect(items()).toEqual(['/chat/chat_a', '/page/page_1', '/page/page_2']);
	});

	it('leave the saved shell alone when the app loads at /', () => {
		shell.handleDeepLink('/', null);
		expect(main()).toBe('/chat/chat_a');
	});

	it('close the side pane for a typed address without ?right=', () => {
		shell.openRouteBeside('/page/page_1');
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
		shell.openTabFromRoute('/chat?temporary=1');
		const ghost = shell.main!.id;
		shell.openTabFromRoute('/page/page_1');
		expect(shell.getAllTabs().some((t) => t.id === ghost)).toBe(true);
	});

	it('is not dropped with Forward when something new opens', () => {
		shell.openTabFromRoute('/chat?temporary=1');
		const ghost = shell.main!.id;
		shell.goBack();
		shell.openTabFromRoute('/page/page_1');
		expect(shell.stack.some((t) => t.id === ghost)).toBe(true);
		expect(main()).toBe('/page/page_1');
	});
});

describe('deleting a thing', () => {
	it('takes it off the window and goes back one step', () => {
		shell.openRouteBeside('/page/page_2');
		shell.openTabFromRoute('/page/page_1');
		shell.openRouteBeside('/page/page_3');
		shell.closeTabsByRoute('/page/page_1');
		expect(items()).toEqual(['/chat/chat_a']);
		expect(beside()).toBe('/page/page_2');
		expect(shell.sides['/page/page_1']).toBeUndefined();
	});

	it('does not bring back a tab closed because its thing was deleted', () => {
		shell.openRouteBeside('/page/page_1');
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
		expect(shell.isSplit).toBe(false);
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
		shell.openTabFromRoute('/page/page_9');
		(shell as unknown as { flushTabState(): void }).flushTabState();
		internals.restoreTabState();
		expect(main()).toBe('/page/page_9');
	});

	it('opens a new chat when there is nothing to migrate', () => {
		internals.restoreTabState();
		expect(items()).toEqual(['/']);
	});
});
