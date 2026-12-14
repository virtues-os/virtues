/**
 * Window Shell Store
 *
 * The window's shell: what the main view shows, the side pane beside it,
 * and the address. agents/build/design.md describes it under The shell.
 *
 * The main view shows one item at a time. Every item it has shown is on
 * `stack`, oldest first, and `index` points at the one in front, so the
 * window's Back and Forward move along it. Each item is a Tab with its own
 * id, so keepAlive keeps the last few mounted and switching back is
 * instant.
 *
 * Each main item has its own side set: the tabs the side pane shows while
 * that item is in front. Sets are keyed by the item's route, or by its tab
 * id while it is a new chat with no route of its own, and a set moves when
 * its item's route moves. The in-app browser is the window's one Browser
 * tab (`browser`), shown first in the side pane under every item.
 *
 * Calls act on the surface they come from: `focus` says whether the main
 * view or the side pane was last clicked in, and a call that names no
 * surface acts there. `open` replaces what that surface shows and
 * `openBeside` adds a tab to the side pane.
 *
 * The phone has one window: no side pane, and the main item navigates in
 * place with its own history, as it always has.
 *
 * While the hidden sidebar shows tabs (`setTabsMode`, design.md "Tabs on
 * top"), the main view has a strip of tabs across the window's top row.
 * Each tab (`MainTab`) holds its own stack and index. The selected tab's
 * are the window's `stack` and `index`, so everything above works on it
 * unchanged, and switching tabs swaps them. The doors stand at the strip's
 * start as tabs of their own (`homes`). Your pins are a bar under the main
 * header (PinBar), and a pin opens as a plain tab. With the sidebar shown
 * the tabs wait, and the window's one stack goes on as before.
 */

import { type Tab, type TabType, type SavedPane, routeToEntityId } from '$lib/tabs/types';
import { parseRoute, tabRegistry } from '$lib/tabs/registry';
import { mustStayMounted } from '$lib/tabs/keepAlive';
import { isNewChat } from '$lib/components/chat/state/chatRoute';
import { visits } from '$lib/stores/visits.svelte';
import { pushState, replaceState } from '$app/navigation';
import { mobileLayout } from '$lib/stores/mobileLayout.svelte';

// Re-export types for convenience
export type { Tab, TabType };
export { parseRoute };

// ============================================================================
// Types
// ============================================================================

/** The tabs the side pane shows under one main item. */
export interface SideSet {
	tabs: Tab[];
	activeTabId: string | null;
	/** Closing the pane keeps its tabs. */
	open: boolean;
}

/** Where a call acts: the main view or the side pane. */
export type Surface = 'main' | 'side';
type TabFields = Pick<Tab, 'type' | 'label' | 'icon' | 'storagePath' | 'virtuesPage'>;

/**
 * A tab of the strip across the window's top row (tabs on top): a main item
 * with its own Back and Forward. While it is selected the window's `stack`
 * and `index` are its own, and these two wait until it is switched away.
 */
export interface MainTab {
	id: string;
	stack: Tab[];
	index: number;
	/** The route of the door this tab stands for. */
	home?: string;
}

/** One tab as the strip draws it. `front` is null for a door not opened yet. */
export interface StripTab {
	id: string;
	home: string | null;
	front: Tab | null;
}

/** A tab closed from the strip or the side pane, for ⇧⌘T and Recently closed. */
export type ClosedTab =
	| { kind: 'main'; tab: MainTab; at: number; closedAt: number }
	| { kind: 'side'; tab: Tab; key: string; at: number; closedAt: number };

/** Where a tab lives in the shell. */
type Place =
	| { kind: 'main'; index: number }
	| { kind: 'tab'; tab: MainTab; index: number }
	| { kind: 'side'; key: string; set: SideSet }
	| { kind: 'browser' };

// Input shape for tab creation — history/historyIndex are seeded internally.
type TabInput = Omit<Tab, 'id' | 'createdAt' | 'history' | 'historyIndex'>;

// ============================================================================
// Constants
// ============================================================================

/**
 * The desktop's saved shell. It must not start with `virtues-window-tabs-`:
 * `migratePerSpaceTabKeys` deletes every key with that prefix.
 */
const SHELL_STORAGE_KEY = 'virtues-window-shell';
const SHELL_STORAGE_VERSION = 12;
/** A shell saved before the tabs on top, which loads with no tabs. */
const SHELL_STORAGE_VERSION_BEFORE_TABS = 11;
/** The desktop's tabs before the side pane: read once, to migrate them. */
const LEGACY_TAB_STORAGE_KEY = 'virtues-window-tabs';
// The phone shell keeps its own state, under a key that deliberately does NOT
// start with the prefix above (the per-space migration sweeps that prefix). One
// window's worth of state and many windows' worth are not the same shape, and a
// desktop browser dragged below the mobile breakpoint must not overwrite the
// tabs the user had open at full width. It keeps the one-pane shape it has
// always had.
const MOBILE_STORAGE_KEY = 'virtues-window-mobile';
const MOBILE_STORAGE_VERSION = 10;
const WORKSPACE_STORAGE_KEY = 'virtues-active-workspace'; // Legacy — only used by migration cleanup
/** How long after the last change the shell is saved (`persistTabState`). */
const TAB_SAVE_DELAY_MS = 250;
/** Max items on the window's Back, and routes in one side tab's history. */
const HISTORY_CAP = 50;
/** Side sets are kept for this many items, the ones shown most recently. */
const SIDE_SETS_CAP = 50;
/** How many closed tabs, main and side, Recently closed keeps. */
const CLOSED_TABS_CAP = 10;
/** The id the strip gives a door that has no tab yet. */
const HOME_ID_PREFIX = 'home:';

/** The side pane's width until you drag it. */
export const SIDE_PANE_PX = 480;
/** The narrowest the side pane can be dragged. */
export const SIDE_PANE_MIN_PX = 320;
/** The main view never gets narrower than this for the side pane. */
const MAIN_VIEW_MIN_PX = 360;

/**
 * The side pane's width as drawn in a window `totalPx` wide (the main view and
 * the side pane together): its saved width, leaving the main view its room.
 */
export function sidePaneWidthIn(totalPx: number, sideWidth: number): number {
	if (!(totalPx > 0)) return sideWidth;
	return Math.min(sideWidth, Math.max(SIDE_PANE_MIN_PX, totalPx - MAIN_VIEW_MIN_PX));
}

const EMPTY_SET: SideSet = Object.freeze({ tabs: [] as Tab[], activeTabId: null, open: false }) as SideSet;

/** The key of a main item's side set: its route, or its id while it is a new chat. */
function setKeyOf(tab: Tab): string {
	return isNewChat(tab.route) ? tab.id : tab.route;
}

function makeTab(input: TabInput): Tab {
	return { ...input, id: crypto.randomUUID(), history: [input.route], historyIndex: 0, createdAt: Date.now() };
}

/**
 * The item a route would open, not stored anywhere: what the top strip draws
 * for a door that has no tab yet.
 */
export function previewTab(route: string, label?: string): Tab {
	const parsed = parseRoute(route);
	return makeTab({
		type: parsed.type,
		label: label || parsed.label,
		icon: parsed.icon,
		route: parsed.normalizedRoute || route,
	});
}

/** An empty new chat, at `/` or `/chat` with nothing after it. */
function isNewChatRoute(route: string): boolean {
	return route === '/' || route === '/chat';
}

class WindowShellStore {
	// ============================================================================
	// Shell scope key (single workspace — always space_system)
	// ============================================================================
	activeShellId = $state<string>('space_system');

	// ============================================================================
	// State
	// ============================================================================

	/** Every item the main view has shown, oldest first. */
	stack = $state<Tab[]>([]);
	/** The item in front. */
	index = $state(0);
	/** Each main item's side set, by `setKeyOf`, the most recently shown last. */
	sides = $state<Record<string, SideSet>>({});
	/** The surface last clicked in, where a call that names no surface acts. */
	focus = $state<Surface>('main');
	/** The window's one Browser tab, shown first in the side pane under every item. */
	browser = $state<Tab | null>(null);
	/** The side pane's width in px, saved per device. */
	sideWidth = $state(SIDE_PANE_PX);

	/** True while the seam before the side pane is held. The side strip
	 *  then follows the pointer instead of easing after it. */
	sideResizing = $state(false);

	/** The strip's tabs (tabs on top), the doors' among them. */
	tabs = $state<MainTab[]>([]);
	/** The tab the main view shows, while the strip shows. */
	selectedTabId = $state<string | null>(null);
	/** Whether the strip shows: the hidden sidebar's tabs style, on a desktop. */
	tabsOn = $state(false);
	/** The doors' routes, in the strip's order (TabStrip sets them). */
	homes = $state<string[]>([]);
	/** Tabs closed from the strip and the side pane, newest last. */
	closed = $state<ClosedTab[]>([]);

	viewCacheVersion = $state<number>(0); // Incremented when cache is invalidated

	private initialized = false;
	private urlSyncEnabled = false;
	private _skipUrlSync = false;
	/**
	 * Visits are reported from `syncActiveToUrl` — the one place every
	 * activation passes, which already skips restores and deep links. Armed
	 * only after the first sync at boot, so the tab that came back from
	 * localStorage is not counted as opened; and lowered while an open the
	 * app made on the owner's behalf is in flight (`openBesideChat`).
	 */
	private visitsArmed = false;
	private programmaticOpen = false;

	// ============================================================================
	// Getters
	// ============================================================================

	/**
	 * Single-window mode: the phone shell shows ONE view and mounts nothing
	 * else. Everything that would have opened a second one navigates the one
	 * window in place instead — its history stack is the only back button the
	 * phone has.
	 */
	private get singleWindow(): boolean {
		return mobileLayout.isMobile;
	}

	// Single-workspace model: the shell is always scoped to space_system.
	get isSystemSpace(): boolean {
		return this.activeShellId === 'space_system';
	}

	/** The item the main view shows. */
	get main(): Tab | undefined {
		return this.stack[this.index];
	}

	private get mainKey(): string | null {
		const main = this.main;
		return main ? setKeyOf(main) : null;
	}

	/** The main item's side set, empty when it has none. */
	get sideSet(): SideSet {
		const key = this.mainKey;
		return (key && this.sides[key]) || EMPTY_SET;
	}

	/** The side pane's strip: the browser first, then the main item's own tabs. */
	get sideTabs(): Tab[] {
		const tabs = this.sideSet.tabs;
		return this.browser ? [this.browser, ...tabs] : tabs;
	}

	/** The tab in front of the side pane, whether or not the pane is open. */
	get sideTab(): Tab | undefined {
		const set = this.sideSet;
		const browser = this.browser;
		if (browser && set.activeTabId === browser.id) return browser;
		return set.tabs.find((t) => t.id === set.activeTabId) ?? set.tabs[0] ?? browser ?? undefined;
	}

	/** Whether the side pane is showing. */
	get sideOpen(): boolean {
		return !this.singleWindow && this.sideSet.open && this.sideTabs.length > 0;
	}

	/** The surface a call that names no surface acts on. */
	private get focusedSurface(): Surface {
		return this.focus === 'side' && this.sideOpen ? 'side' : 'main';
	}

	/** The tab on the focused surface. */
	get focusedTab(): Tab | undefined {
		return this.focusedSurface === 'side' ? this.sideTab : this.main;
	}

	/** What is on screen: the main item, and the side pane's tab when it shows. */
	get shownTabs(): Tab[] {
		const shown: Tab[] = [];
		if (this.main) shown.push(this.main);
		const side = this.sideOpen ? this.sideTab : undefined;
		if (side) shown.push(side);
		return shown;
	}

	/** Whether a tab is in front of its surface. */
	isShown(tabId: string): boolean {
		return this.shownTabs.some((t) => t.id === tabId);
	}

	/** The strip's selected tab. */
	get selectedTab(): MainTab | undefined {
		return this.tabs.find((t) => t.id === this.selectedTabId);
	}

	/**
	 * The strip, in its order: the doors (`homes`), then the other
	 * tabs as you arranged them.
	 */
	get stripTabs(): StripTab[] {
		const homes = new Set(this.homes);
		const out: StripTab[] = this.homes.map((route) => {
			const tab = this.tabs.find((t) => t.home === route);
			return tab
				? { id: tab.id, home: route, front: this.frontOf(tab) ?? null }
				: { id: HOME_ID_PREFIX + route, home: route, front: null };
		});
		for (const tab of this.tabs) {
			if (tab.home && homes.has(tab.home)) continue;
			out.push({ id: tab.id, home: null, front: this.frontOf(tab) ?? null });
		}
		return out;
	}

	/** The item a tab shows: the main item while it is selected. */
	private frontOf(tab: MainTab): Tab | undefined {
		return this.isLive(tab) ? this.main : tab.stack[tab.index];
	}

	/** Whether a tab's stack is the window's own just now. */
	private isLive(tab: MainTab): boolean {
		return this.tabsOn && tab.id === this.selectedTabId;
	}

	/** The tabs that are not a door, in the strip's order. */
	private get plainTabs(): MainTab[] {
		const homes = new Set(this.homes);
		return this.tabs.filter((t) => !(t.home && homes.has(t.home)));
	}

	// ============================================================================
	// Initialization
	// ============================================================================

	async init(): Promise<void> {
		if (this.initialized) return;
		if (typeof window === 'undefined') return;

		this.initialized = true;

		try {
			this.restoreTabState();
			if (this.singleWindow) {
				this.collapseToSingleWindow();
				// Chat-first: the phone opens on a fresh chat, whatever view the
				// last session ended on — recents are one drawer away, and the
				// empty composer is what auto-raises the keyboard. A deep link
				// still wins: handleDeepLink runs after init and navigates on top
				// of this. Not inside collapseToSingleWindow, which also serves a
				// desktop browser resized below the breakpoint mid-session, where
				// yanking the current view away would lose the user's place.
				if (this.focusedTab?.route !== '/chat') {
					this.open('/chat', { label: 'Chat' });
				}
			}
		} catch (e) {
			console.error('[WindowShellStore] Failed to initialize:', e);
		}
	}

	/**
	 * Fold the window to the main item alone, for the phone shell.
	 *
	 * The phone shell mounts only the active view and has no side pane. Runs on
	 * every phone boot, and when a desktop browser is dragged below the
	 * breakpoint, where the side sets stay as they were for when it widens.
	 */
	collapseToSingleWindow(): void {
		this.focus = 'main';
		if (this.main) {
			this.persistTabState();
		} else {
			this.openDefaultTab();
		}
	}

	// ============================================================================
	// URL Sync
	// ============================================================================

	initUrlSync(): void {
		if (typeof window === 'undefined') return;
		if (this.urlSyncEnabled) return;

		this.urlSyncEnabled = true;
		window.addEventListener('popstate', this.handlePopState);
		this.syncActiveToUrl(false);
		this.visitsArmed = true;
	}

	destroyUrlSync(): void {
		if (typeof window === 'undefined') return;
		window.removeEventListener('popstate', this.handlePopState);
		this.urlSyncEnabled = false;
	}

	/** The main item's route, with `?right=` naming the side pane's tab while it shows. */
	private buildUrlFromState(): string {
		const main = this.main;
		if (!main?.route) return '/';
		const side = this.sideOpen ? this.sideTab : undefined;
		if (side?.route) {
			const url = new URL(main.route, window.location.origin);
			url.searchParams.set('right', side.route);
			return url.pathname + url.search;
		}
		return main.route;
	}

	/**
	 * Write the address. `usePush` makes a new entry in the browser's history,
	 * which only a change of main item does: Back and Forward move the main
	 * item, so a change in the side pane replaces the current entry.
	 */
	syncActiveToUrl(usePush: boolean = false): void {
		if (typeof window === 'undefined') return;
		if (!this.urlSyncEnabled || this._skipUrlSync) return;

		const url = this.buildUrlFromState();
		const currentUrl = window.location.pathname + window.location.search;

		if (currentUrl === url) return;

		// The URL changed, so what is in front of the owner changed. The visits
		// store decides whether it counts (dwell, dedupe, kind).
		if (this.visitsArmed) visits.note(this.focusedTab?.route, this.programmaticOpen);

		// Use SvelteKit's shallow routing to update URL without triggering navigation
		if (usePush) {
			pushState(url, {});
		} else {
			replaceState(url, {});
		}
	}

	/**
	 * Put the window where an address says. `fromHistory` is the browser's
	 * Back or Forward: there `/` names the new chat you came from, and the
	 * side pane is left as its item has it now. On a load `/` names nothing,
	 * and the shell opens as it was saved. A typed or linked address without
	 * `?right=` closes the side pane.
	 */
	handleDeepLink(path: string, sideRoute: string | null, fromHistory = false): void {
		this._skipUrlSync = true;

		try {
			const namesMain = !!path && (fromHistory || path !== '/');
			if (namesMain) this.reconcileMain(path, fromHistory);

			if (sideRoute && this.singleWindow) {
				// No side pane on the phone — a ?right= deep link lands in the
				// one window, with the main route behind it in history where
				// back can reach it.
				this.open(sideRoute, { focusExisting: true });
			} else if (sideRoute && fromHistory) {
				this.reconcileSide(sideRoute);
			} else if (sideRoute) {
				this.openBeside(sideRoute);
			} else if (namesMain && !fromHistory) {
				this.closeSidePane();
			}
		} finally {
			this._skipUrlSync = false;
		}
		// Back to an item whose side pane has changed since: the address says
		// what shows now.
		if (fromHistory) this.syncActiveToUrl(false);
	}

	private handlePopState = (): void => {
		if (typeof window === 'undefined') return;

		const path = window.location.pathname;
		const searchParams = new URLSearchParams(window.location.search);
		const sideRoute = searchParams.get('right');

		// Preserve route-level params (e.g. ?page=N) — only ?right= is the shell's.
		const routeParams = new URLSearchParams(searchParams);
		routeParams.delete('right');
		const routeWithParams = routeParams.size > 0 ? `${path}?${routeParams}` : path;

		this.handleDeepLink(routeWithParams, sideRoute, true);
	};

	/**
	 * Bring the main item an address names to the front. An item next to the
	 * one in front is stepped to, so the browser's Back and Forward mirror the
	 * app's own; from history, the nearest item with the route is; otherwise
	 * the route opens as a new item.
	 */
	private reconcileMain(path: string, fromHistory: boolean): void {
		const { effectiveRoute } = this.identityFromRoute(path);
		const main = this.main;
		if (main) {
			if (main.route === effectiveRoute) return;
			// The phone's one window walks its own history.
			if (main.history[main.historyIndex - 1] === effectiveRoute) {
				this.applyHistoryIndex(main.id, main.historyIndex - 1);
				return;
			}
			if (main.history[main.historyIndex + 1] === effectiveRoute) {
				this.applyHistoryIndex(main.id, main.historyIndex + 1);
				return;
			}
		}
		if (this.stack[this.index - 1]?.route === effectiveRoute) return this.showIndex(this.index - 1);
		if (this.stack[this.index + 1]?.route === effectiveRoute) return this.showIndex(this.index + 1);
		if (fromHistory) {
			let nearest = -1;
			this.stack.forEach((t, i) => {
				if (t.route !== effectiveRoute) return;
				if (nearest === -1 || Math.abs(i - this.index) < Math.abs(nearest - this.index)) nearest = i;
			});
			if (nearest !== -1) return this.showIndex(nearest);
		}
		this.openMain(path);
	}

	/** Back or Forward to an address naming a side tab: bring it to the front if the item still has it. */
	private reconcileSide(route: string): void {
		const { effectiveRoute } = this.identityFromRoute(route);
		const tab = this.sideTabs.find((t) => t.route === effectiveRoute);
		const key = this.mainKey;
		if (!tab || !key || !this.sides[key]) return;
		this.sides[key].activeTabId = tab.id;
		this.persistTabState();
	}

	// ============================================================================
	// Smart Section Cache (sidebar Chats/Pages live links)
	// ============================================================================

	/**
	 * Invalidate the smart section cache.
	 * Use this when entities are created/updated/deleted to refresh smart sections.
	 * @param namespace - Optional namespace (e.g., 'chat', 'page'). When omitted,
	 *                    clears the entire smart section cache.
	 */
	invalidateViewCache(_namespace?: string): void {
		// The smart-section cache this used to clear is gone with the Library
		// shelf that read it; views re-fetch on the version bump alone. The
		// parameter stays so callers that name a namespace still typecheck.
		this.viewCacheVersion++;
	}

	// ============================================================================
	// Persistence
	// ============================================================================

	private getTabStorageKey(): string {
		return this.singleWindow ? MOBILE_STORAGE_KEY : SHELL_STORAGE_KEY;
	}

	/**
	 * Save the shell, a moment after the last change. Serializing every item
	 * and set walks the whole state and writes localStorage synchronously,
	 * and it ran inside every switch's click. Leaving the page (a reload, a
	 * quit) saves at once.
	 */
	private persistTabState(): void {
		if (typeof window === 'undefined') return;
		if (!this.#saveOnLeave) {
			this.#saveOnLeave = true;
			window.addEventListener('pagehide', () => this.flushTabState());
		}
		clearTimeout(this.#saveTimer);
		this.#saveTimer = setTimeout(() => this.flushTabState(), TAB_SAVE_DELAY_MS);
	}

	#saveTimer: ReturnType<typeof setTimeout> | undefined;
	#saveOnLeave = false;

	private flushTabState(): void {
		clearTimeout(this.#saveTimer);
		this.#saveTimer = undefined;
		let data: unknown;
		if (this.singleWindow) {
			const main = this.main ? $state.snapshot(this.main) : null;
			data = {
				version: MOBILE_STORAGE_VERSION,
				panes: [{ id: 'left', tabs: main ? [main] : [], activeTabId: main?.id ?? null, width: 100 }],
				activePaneId: 'left'
			};
		} else {
			data = {
				version: SHELL_STORAGE_VERSION,
				stack: $state.snapshot(this.stack),
				index: this.index,
				sides: $state.snapshot(this.sides),
				focus: this.focus,
				browser: $state.snapshot(this.browser),
				sideWidth: this.sideWidth,
				// The selected tab's stack is the window's while the strip
				// shows, so it is saved once, as `stack`.
				tabs: this.tabs.map((t) =>
					this.isLive(t) ? { id: t.id, home: t.home, live: true } : $state.snapshot(t)
				),
				selectedTabId: this.selectedTabId,
				closed: $state.snapshot(this.closed)
			};
		}

		try {
			localStorage.setItem(this.getTabStorageKey(), JSON.stringify(data));
		} catch (e) {
			console.warn('[WindowShellStore] Failed to persist tab state:', e);
		}
	}

	private restoreTabState(): void {
		if (typeof window === 'undefined') return;

		try {
			if (this.singleWindow) {
				if (this.restorePhone()) return;
			} else {
				if (this.restoreShell()) return;
				if (this.migrateWindowTabs()) {
					this.flushTabState();
					return;
				}
			}
		} catch (e) {
			console.warn('[WindowShellStore] Failed to restore tab state:', e);
		}

		this.resetState();
		this.openDefaultTab();
	}

	private resetState(): void {
		this.stack = [];
		this.index = 0;
		this.sides = {};
		this.focus = 'main';
		this.browser = null;
		this.tabs = [];
		this.selectedTabId = null;
		this.tabsOn = false;
		this.closed = [];
	}

	/**
	 * The tabs of one saved list that can still be shown: a tab whose view no
	 * longer exists restores as nothing rather than as "Unknown View", one
	 * whose id was already seen is dropped, and each gets a history stack.
	 */
	private cleanTabs(tabs: unknown, seen: Set<string>): Tab[] {
		if (!Array.isArray(tabs)) return [];
		return (tabs as Tab[])
			.filter((tab) => !!tab && typeof tab.route === 'string' && tab.type in tabRegistry)
			.filter((tab) => {
				if (seen.has(tab.id)) {
					console.warn(`[WindowShellStore] Removing duplicate tab: ${tab.id}`);
					return false;
				}
				seen.add(tab.id);
				return true;
			})
			.map((tab) => this.ensureHistory(tab));
	}

	/** The desktop's saved shell. False when there is none to restore. */
	private restoreShell(): boolean {
		const stored = localStorage.getItem(SHELL_STORAGE_KEY);
		if (!stored) return false;
		const data = JSON.parse(stored);
		if (data?.version !== SHELL_STORAGE_VERSION && data?.version !== SHELL_STORAGE_VERSION_BEFORE_TABS) return false;

		const seen = new Set<string>();
		const stack = this.cleanTabs(data.stack, seen);
		if (stack.length === 0) return false;
		const [browser] = this.cleanTabs(data.browser ? [data.browser] : [], seen);
		const { tabs, selectedTabId, live } = this.cleanMainTabs(data.tabs, data.selectedTabId, seen);
		const closed = this.cleanClosed(data.closed);

		const sides: Record<string, SideSet> = {};
		for (const [key, raw] of Object.entries((data.sides ?? {}) as Record<string, Partial<SideSet>>)) {
			const tabs = this.cleanTabs(raw?.tabs, seen);
			const open = raw?.open === true;
			if (tabs.length === 0 && !open) continue;
			const activeTabId =
				raw?.activeTabId && (tabs.some((t) => t.id === raw.activeTabId) || raw.activeTabId === browser?.id)
					? raw.activeTabId
					: (tabs[0]?.id ?? null);
			sides[key] = { tabs, activeTabId, open };
		}

		this.stack = stack;
		this.index = Math.max(0, Math.min(Number(data.index) || 0, stack.length - 1));
		this.sides = sides;
		this.browser = browser ?? null;
		this.focus = data.focus === 'side' ? 'side' : 'main';
		const width = Number(data.sideWidth);
		this.sideWidth = Number.isFinite(width) && width >= SIDE_PANE_MIN_PX ? width : SIDE_PANE_PX;
		this.tabs = tabs;
		this.selectedTabId = selectedTabId;
		this.tabsOn = live;
		this.closed = closed;
		return true;
	}

	/**
	 * The strip's saved tabs. The one saved `live` was selected with the strip
	 * showing: its stack is the window's, saved once as `stack`.
	 */
	private cleanMainTabs(
		raw: unknown,
		selected: unknown,
		seen: Set<string>
	): { tabs: MainTab[]; selectedTabId: string | null; live: boolean } {
		const tabs: MainTab[] = [];
		let live = false;
		for (const t of Array.isArray(raw) ? (raw as Partial<MainTab & { live: boolean }>[]) : []) {
			if (!t || typeof t.id !== 'string' || tabs.some((x) => x.id === t.id)) continue;
			const home = typeof t.home === 'string' ? t.home : undefined;
			if (t.live) {
				if (t.id !== selected || live) continue;
				live = true;
				tabs.push({ id: t.id, stack: [], index: 0, home });
				continue;
			}
			const stack = this.cleanTabs(t.stack, seen);
			if (stack.length === 0) continue;
			const index = Math.max(0, Math.min(Number(t.index) || 0, stack.length - 1));
			tabs.push({ id: t.id, stack, index, home });
		}
		const selectedTabId = tabs.some((t) => t.id === selected) ? (selected as string) : null;
		return { tabs, selectedTabId, live: live && selectedTabId !== null };
	}

	/** Recently closed as saved. A closed tab's ids are its own, so each gets its own `seen`. */
	private cleanClosed(raw: unknown): ClosedTab[] {
		const closed: ClosedTab[] = [];
		for (const e of Array.isArray(raw) ? (raw as Partial<ClosedTab>[]) : []) {
			const closedAt = Number(e?.closedAt) || 0;
			const at = Number(e?.at) || 0;
			if (e?.kind === 'main' && e.tab) {
				const stack = this.cleanTabs(e.tab.stack, new Set());
				if (stack.length === 0) continue;
				const index = Math.max(0, Math.min(Number(e.tab.index) || 0, stack.length - 1));
				closed.push({ kind: 'main', tab: { id: String(e.tab.id), stack, index }, at, closedAt });
			} else if (e?.kind === 'side' && e.tab && typeof e.key === 'string') {
				const [tab] = this.cleanTabs([e.tab], new Set());
				if (tab) closed.push({ kind: 'side', tab, key: e.key, at, closedAt });
			}
		}
		return closed.slice(-CLOSED_TABS_CAP);
	}

	/**
	 * The desktop's tabs from before the side pane, once. The left pane's tab
	 * in front becomes the main item, with its history as the window's Back.
	 * The right pane's tabs, then the left pane's other tabs, become its side
	 * set, with the pane closed. Nothing is dropped, so a temporary chat
	 * survives. The old key is left as it was.
	 */
	private migrateWindowTabs(): boolean {
		// One-time migration from before that: if the global key doesn't exist
		// but a per-space key does, adopt the most recent one.
		if (!localStorage.getItem(LEGACY_TAB_STORAGE_KEY)) {
			this.migratePerSpaceTabKeys(LEGACY_TAB_STORAGE_KEY);
		}
		const stored = localStorage.getItem(LEGACY_TAB_STORAGE_KEY);
		if (!stored) return false;
		const data = JSON.parse(stored);
		if (!(data?.version >= 9 && Array.isArray(data.panes))) return false;

		const seen = new Set<string>();
		const panes = (data.panes as SavedPane[]).map((pane) => {
			const tabs = this.cleanTabs(pane?.tabs, seen);
			const active = tabs.find((t) => t.id === pane?.activeTabId) ?? tabs[0];
			return { tabs, active };
		});
		const [left, right] = panes;
		const all = panes.flatMap((p) => p.tabs);
		if (all.length === 0) return false;

		// The browser belongs to the window, never to the main view.
		const browser = all.find((t) => t.type === 'browser') ?? null;
		const front =
			[left?.active, ...(left?.tabs ?? []), right?.active, ...(right?.tabs ?? [])].find(
				(t): t is Tab => !!t && t.type !== 'browser'
			) ?? null;

		const { stack, index } = front
			? this.itemsOfHistory(front)
			: { stack: [this.newChatTab()], index: 0 };
		const rest = [...(right?.tabs ?? []), ...(left?.tabs ?? [])].filter(
			(t) => t !== front && t !== browser
		);

		this.stack = stack;
		this.index = index;
		this.browser = browser;
		this.focus = 'main';
		this.sides = {};
		if (rest.length > 0) {
			const activeTabId = rest.includes(right?.active as Tab) ? right!.active!.id : rest[0].id;
			this.sides[setKeyOf(stack[index])] = { tabs: rest, activeTabId, open: false };
		}
		return true;
	}

	/** A tab's history as main items, each its own, with the tab itself in front. */
	private itemsOfHistory(tab: Tab): { stack: Tab[]; index: number } {
		const stack = tab.history.map((route, i) => {
			if (i === tab.historyIndex) return { ...tab, history: [tab.route], historyIndex: 0 };
			const { effectiveRoute, fields } = this.identityFromRoute(route);
			return { ...makeTab({ ...fields, route: effectiveRoute }), createdAt: tab.createdAt };
		});
		return { stack, index: tab.historyIndex };
	}

	/** The phone's one window. False when there is none to restore. */
	private restorePhone(): boolean {
		const stored = localStorage.getItem(MOBILE_STORAGE_KEY);
		if (!stored) return false;
		const data = JSON.parse(stored);
		if (!(data?.version >= 9 && Array.isArray(data.panes))) {
			localStorage.removeItem(MOBILE_STORAGE_KEY);
			return false;
		}
		const seen = new Set<string>();
		const panes = (data.panes as SavedPane[]).map((pane) => {
			const tabs = this.cleanTabs(pane?.tabs, seen);
			return tabs.find((t) => t.id === pane?.activeTabId) ?? tabs[0];
		});
		const pane = data.activePaneId === 'right' ? panes[1] : panes[0];
		const tab = pane ?? panes.find(Boolean);
		if (!tab) return false;
		this.resetState();
		this.stack = [tab];
		return true;
	}

	private newChatTab(): Tab {
		return makeTab({ type: 'chat', label: 'New chat', route: '/', icon: 'atlas:chats' });
	}

	private openDefaultTab(): void {
		// Fresh sessions land on a new chat: home and chat are one place.
		this.pushMain(this.newChatTab());
	}

	/**
	 * One-time migration: adopt the most recent per-space tab key and
	 * clean up all old per-space keys. Only runs once (when the global
	 * key doesn't exist yet).
	 */
	private migratePerSpaceTabKeys(globalKey: string): void {
		const prefix = `${LEGACY_TAB_STORAGE_KEY}-`;
		let bestKey: string | null = null;
		let bestVersion = -1;

		for (let i = 0; i < localStorage.length; i++) {
			const key = localStorage.key(i);
			if (!key || !key.startsWith(prefix)) continue;

			try {
				const data = JSON.parse(localStorage.getItem(key) || '');
				const version = data.version ?? 0;
				if (version > bestVersion) {
					bestVersion = version;
					bestKey = key;
				}
			} catch {
				// skip malformed entries
			}
		}

		if (bestKey) {
			const data = localStorage.getItem(bestKey);
			if (data) {
				localStorage.setItem(globalKey, data);
			}
		}

		// Clean up all per-space keys
		const toRemove: string[] = [];
		for (let i = 0; i < localStorage.length; i++) {
			const key = localStorage.key(i);
			if (key && key.startsWith(prefix)) {
				toRemove.push(key);
			}
		}
		for (const key of toRemove) {
			localStorage.removeItem(key);
		}

		// Also clean up the workspace selector key
		localStorage.removeItem(WORKSPACE_STORAGE_KEY);
	}

	// ============================================================================
	// Internal helpers
	// ============================================================================

	/**
	 * Where a tab lives: on the window's Back, on the Back of a strip tab
	 * that is not selected, in a side set, or the browser.
	 */
	private locate(tabId: string): Place | null {
		const index = this.stack.findIndex((t) => t.id === tabId);
		if (index !== -1) return { kind: 'main', index };
		if (this.browser?.id === tabId) return { kind: 'browser' };
		for (const [key, set] of Object.entries(this.sides)) {
			if (set.tabs.some((t) => t.id === tabId)) return { kind: 'side', key, set };
		}
		for (const tab of this.tabs) {
			if (this.isLive(tab)) continue;
			const at = tab.stack.findIndex((t) => t.id === tabId);
			if (at !== -1) return { kind: 'tab', tab, index: at };
		}
		return null;
	}

	/** A tab by id, wherever it lives. */
	getTab(tabId: string): Tab | undefined {
		const at = this.locate(tabId);
		if (!at) return undefined;
		if (at.kind === 'main') return this.stack[at.index];
		if (at.kind === 'tab') return at.tab.stack[at.index];
		if (at.kind === 'browser') return this.browser ?? undefined;
		return at.set.tabs.find((t) => t.id === tabId);
	}

	/** Replace a tab, wherever it lives, with what `fn` makes of it. */
	private patchTab(tabId: string, fn: (tab: Tab) => Tab): Tab | undefined {
		const at = this.locate(tabId);
		if (!at) return undefined;
		if (at.kind === 'main') {
			this.stack[at.index] = fn(this.stack[at.index]);
			return this.stack[at.index];
		}
		if (at.kind === 'tab') {
			at.tab.stack[at.index] = fn(at.tab.stack[at.index]);
			return at.tab.stack[at.index];
		}
		if (at.kind === 'browser') {
			this.browser = fn(this.browser!);
			return this.browser;
		}
		const i = at.set.tabs.findIndex((t) => t.id === tabId);
		at.set.tabs[i] = fn(at.set.tabs[i]);
		return at.set.tabs[i];
	}

	/** An item's side set, made empty if it has none yet. */
	private setFor(key: string): SideSet {
		if (!this.sides[key]) this.sides[key] = { tabs: [], activeTabId: null, open: false };
		return this.sides[key];
	}

	/** Drop a set that holds nothing and is closed: it would restore as nothing. */
	private tidySet(key: string): void {
		const set = this.sides[key];
		if (set && set.tabs.length === 0 && !(set.open && this.browser)) delete this.sides[key];
	}

	/** Move a set to the end of `sides`, where the most recently shown are, and keep only SIDE_SETS_CAP. */
	private touchSet(key: string): void {
		const set = this.sides[key];
		if (set) {
			delete this.sides[key];
			this.sides[key] = set;
		}
		const keys = Object.keys(this.sides);
		let excess = keys.length - SIDE_SETS_CAP;
		if (excess <= 0) return;
		const onStack = new Set([...this.stack, ...this.tabs.flatMap((t) => t.stack)].map(setKeyOf));
		for (const k of keys) {
			if (excess <= 0) break;
			if (onStack.has(k)) continue;
			delete this.sides[k];
			excess--;
		}
	}

	/** A main item's route moved: its set moves with it. */
	private moveSet(from: string, to: string): void {
		const set = this.sides[from];
		if (!set || from === to) return;
		delete this.sides[from];
		const there = this.sides[to];
		if (!there) {
			this.sides[to] = set;
			return;
		}
		const routes = new Set(there.tabs.map((t) => t.route));
		there.tabs = [...there.tabs, ...set.tabs.filter((t) => !routes.has(t.route))];
		there.open = there.open || set.open;
		if (set.activeTabId && there.tabs.some((t) => t.id === set.activeTabId)) there.activeTabId = set.activeTabId;
	}

	/**
	 * The main view has a new item in front. While the browser shows in the
	 * side pane it stays there, so the new item's pane opens with it.
	 */
	private arrive(carryBrowser: boolean): void {
		this.focus = 'main';
		const key = this.mainKey;
		if (!key) return;
		if (carryBrowser) this.setFor(key).open = true;
		this.touchSet(key);
	}

	/**
	 * Put a new item in front of the main view, onto the window's Back. What
	 * was ahead of the one in front is dropped, as a browser drops Forward,
	 * except a temporary chat: its view is the only copy of it, so it moves
	 * behind the new item instead.
	 */
	private pushMain(entry: Tab): string {
		const carry = this.sideOpen && !!this.browser;
		const ahead = this.stack.slice(this.index + 1).filter(mustStayMounted);
		const stack = [...this.stack.slice(0, this.index + 1), ...ahead, entry];
		while (stack.length > HISTORY_CAP) {
			const oldest = stack.findIndex((t) => !mustStayMounted(t));
			if (oldest === -1 || oldest === stack.length - 1) break;
			stack.splice(oldest, 1);
		}
		this.stack = stack;
		this.index = stack.length - 1;
		this.arrive(carry);
		this.persistTabState();
		this.syncActiveToUrl(true);
		return entry.id;
	}

	/** Step the main view to another item already on its Back or Forward. */
	private showIndex(index: number): void {
		if (index < 0 || index >= this.stack.length || index === this.index) return;
		const carry = this.sideOpen && !!this.browser;
		this.index = index;
		this.arrive(carry);
		this.persistTabState();
		this.syncActiveToUrl(true);
	}

	/** Show an item from elsewhere on the stack as the newest, so Back returns to where you were. */
	private bringForward(index: number): void {
		if (index === this.index) {
			this.focus = 'main';
			return;
		}
		const entry = this.stack[index];
		this.stack = this.stack.filter((_, i) => i !== index);
		if (index < this.index) this.index--;
		this.pushMain(entry);
	}

	/**
	 * Show a route as the main item: a new item onto the window's Back. The
	 * phone's one window walks its history in place instead, as it always has.
	 * A browser route opens the window's browser beside.
	 */
	private openMain(route: string, label?: string): string {
		const { effectiveRoute, fields } = this.identityFromRoute(route, label);
		const main = this.main;
		if (main && main.route === effectiveRoute) {
			this.focus = 'main';
			return main.id;
		}
		if (this.singleWindow && main) return this.walk(main.id, effectiveRoute, fields);
		if (fields.type === 'browser') return this.openBrowser({ ...fields, route: effectiveRoute });
		return this.pushMain(makeTab({ ...fields, route: effectiveRoute }));
	}

	/** Navigate one tab in place, pushing onto its own history, or with
	 *  `replace`, taking the place of the entry it is on. */
	private walk(tabId: string, route: string, fields: TabFields, replace = false): string {
		const next = this.patchTab(tabId, (t) => {
			const base = t.history.slice(0, t.historyIndex + 1);
			if (replace && base.length > 0) base[base.length - 1] = route;
			else base.push(route);
			const { history, index } = this.capHistory(base, base.length - 1);
			return { ...t, ...fields, route, history, historyIndex: index, scrollPosition: 0 };
		});
		this.persistTabState();
		this.syncActiveToUrl(next?.id === this.main?.id);
		return tabId;
	}

	/**
	 * Add a tab to a side set (the main item's unless `key` names another)
	 * and open the pane. `adjacent` puts it right after the tab in front.
	 */
	private addSide(input: TabInput, options: { key?: string | null; adjacent?: boolean } = {}): string {
		if (input.type === 'browser') return this.openBrowser(input);
		const key = options.key ?? this.mainKey;
		if (!key) return this.openMain(input.route, input.label);
		const set = this.setFor(key);
		const tab = makeTab(input);
		const at = options.adjacent ? set.tabs.findIndex((t) => t.id === set.activeTabId) : -1;
		const tabs = [...set.tabs];
		tabs.splice(at === -1 ? tabs.length : at + 1, 0, tab);
		set.tabs = tabs;
		set.activeTabId = tab.id;
		set.open = true;
		this.persistTabState();
		if (key === this.mainKey) this.syncActiveToUrl(false);
		return tab.id;
	}

	/** Open the window's one browser on a page, beside the main item. */
	private openBrowser(input: TabInput): string {
		if (this.singleWindow) return this.openMain(input.route, input.label);
		if (!this.browser) this.browser = makeTab(input);
		else if (this.browser.route !== input.route) this.updateTab(this.browser.id, { route: input.route, label: input.label });
		this.showSide(this.browser.id);
		return this.browser.id;
	}

	/** Bring a tab of the side pane to its front and open the pane. */
	private showSide(tabId: string, focus = false): void {
		const key = this.mainKey;
		if (!key) return;
		const set = this.setFor(key);
		set.activeTabId = tabId;
		set.open = true;
		if (focus) this.focus = 'side';
		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	/** Open a route in the side pane's tab in front, in place. */
	private openSideHere(route: string, label?: string): string {
		const { effectiveRoute, fields } = this.identityFromRoute(route, label);
		const tab = this.sideOpen ? this.sideTab : undefined;
		if (!tab || tab.type === 'browser' || fields.type === 'browser') {
			return this.addSide({ ...fields, route: effectiveRoute }, { adjacent: true });
		}
		if (tab.route === effectiveRoute) {
			this.focus = 'side';
			return tab.id;
		}
		return this.walk(tab.id, effectiveRoute, fields);
	}

	/** Whether a call acts on the side pane: it names it, or names no surface and the side pane has focus. */
	private wantsSide(surface?: Surface): boolean {
		if (this.singleWindow) return false;
		return surface === 'side' || (surface !== 'main' && this.focusedSurface === 'side');
	}

	/** The tabs on screen for duplicate checks: the main item and its side set. */
	private onScreen(): Tab[] {
		return this.main ? [this.main, ...this.sideTabs] : [...this.sideTabs];
	}

	/** The side set a call came from, by a tab id or a main item's route. */
	private keyFrom(from: string): string | null {
		const at = this.locate(from);
		if (at?.kind === 'main') return setKeyOf(this.stack[at.index]);
		if (at?.kind === 'tab') return setKeyOf(at.tab.stack[at.index]);
		if (at?.kind === 'side') return at.key;
		if (from.startsWith('/')) {
			const entry = this.stack.find((t) => t.route === from);
			return entry ? setKeyOf(entry) : from;
		}
		return this.mainKey;
	}

	// ============================================================================
	// Opening things
	// ============================================================================

	/**
	 * Open a route on a surface, as a link does: in the main view it is a new
	 * item and Back returns to the one before; in the side pane the tab in
	 * front navigates in place. `surface` names where; without it the call
	 * acts on the surface that has focus.
	 *
	 * `focusExisting` brings the thing to the front when it is on screen
	 * already, the main item or a tab in its side set, and otherwise opens it
	 * here. It must never fall through to *create*: a fresh chat lives at `/`
	 * until its first message, so a create-on-miss dedupe opened another
	 * window on every press of New chat.
	 */
	open(route: string, options?: { label?: string; focusExisting?: boolean; surface?: Surface }): string {
		if (options?.focusExisting) {
			const parsed = parseRoute(route);
			const effectiveRoute = parsed.normalizedRoute || route;
			const shown = this.onScreen();

			let found: Tab | undefined;
			if (parsed.entityId) {
				found = shown.find((t) => t.route === effectiveRoute);
			} else if (parsed.virtuesPage) {
				found = shown.find((t) => t.type === 'virtues' && t.virtuesPage === parsed.virtuesPage);
			} else if (parsed.storagePath) {
				found = shown.find((t) => t.type === 'drive' && t.storagePath === parsed.storagePath);
			} else {
				found = shown.find((t) => t.type === parsed.type && !t.virtuesPage && !t.storagePath && !routeToEntityId(t.route));
			}

			if (found) {
				if (found.route !== effectiveRoute) {
					this.updateTab(found.id, { route: effectiveRoute });
				}
				this.showTab(found.id);
				return found.id;
			}
		}

		return this.wantsSide(options?.surface)
			? this.openSideHere(route, options?.label)
			: this.openMain(route, options?.label);
	}

	/**
	 * Open a route in the item in front, in place: its view stays mounted and
	 * Back walks that item's own history. Moving from one day to another uses
	 * it, so the days list beside the page keeps its place and its scroll.
	 * With `replace` the route takes the place of the entry the item is on,
	 * so stepping through a list with the arrow keys leaves one Back entry.
	 */
	openInPlace(route: string, { surface, replace = false }: { surface?: Surface; replace?: boolean } = {}): string {
		if (this.wantsSide(surface)) return this.openSideHere(route);
		const main = this.main;
		const { effectiveRoute, fields } = this.identityFromRoute(route);
		if (!main || main.type === 'browser' || fields.type === 'browser') return this.open(route, { surface });
		if (main.route === effectiveRoute) {
			this.focus = 'main';
			return main.id;
		}
		return this.walk(main.id, effectiveRoute, fields, replace);
	}

	/** The new chat on a surface that has no message yet, if there is one. */
	private emptyChatIn(surface?: Surface): Tab | undefined {
		if (this.wantsSide(surface)) {
			return this.sideSet.tabs.find((t) => isNewChatRoute(t.route));
		}
		const main = this.main;
		return main && isNewChatRoute(main.route) ? main : undefined;
	}

	/**
	 * Start a new chat on a surface (the header's ✎, ⌘N, the New menu, and
	 * "Ask" beside a page): a new main item, or a new tab in the side pane.
	 * An empty new chat already there is reused rather than doubled.
	 */
	newChat(surface?: Surface): string {
		const empty = this.emptyChatIn(surface);
		if (empty) {
			this.showTab(empty.id);
			return empty.id;
		}
		// With the strip, a new chat is a new tab, or a tab that is one already.
		if (this.tabsOn && !this.wantsSide(surface)) {
			const blank = this.tabs.find((t) => isNewChatRoute(this.frontOf(t)?.route ?? ''));
			if (blank) {
				this.selectTab(blank.id);
				return this.main?.id ?? '';
			}
			return this.openTab('/', { label: 'New chat' });
		}
		const { effectiveRoute, fields } = this.identityFromRoute('/', 'New chat');
		if (this.singleWindow) return this.openMain('/', 'New chat');
		if (this.wantsSide(surface)) {
			return this.addSide({ ...fields, route: effectiveRoute }, { adjacent: true });
		}
		return this.pushMain(makeTab({ ...fields, route: effectiveRoute }));
	}

	/** Back on a surface: the side tab's own history, or the window's Back. */
	goBack(surface?: Surface): void {
		if (this.wantsSide(surface)) {
			const tab = this.sideTab;
			if (tab) this.applyHistoryIndex(tab.id, tab.historyIndex - 1);
			return;
		}
		const main = this.main;
		if (main && main.historyIndex > 0) this.applyHistoryIndex(main.id, main.historyIndex - 1);
		else this.showIndex(this.index - 1);
	}

	/** Forward on a surface: the side tab's own history, or the window's Forward. */
	goForward(surface?: Surface): void {
		if (this.wantsSide(surface)) {
			const tab = this.sideTab;
			if (tab) this.applyHistoryIndex(tab.id, tab.historyIndex + 1);
			return;
		}
		const main = this.main;
		if (main && main.historyIndex < main.history.length - 1) this.applyHistoryIndex(main.id, main.historyIndex + 1);
		else this.showIndex(this.index + 1);
	}

	canGoBack(surface?: Surface): boolean {
		if (this.wantsSide(surface)) {
			const tab = this.sideTab;
			return !!tab && tab.historyIndex > 0;
		}
		const main = this.main;
		return !!main && (main.historyIndex > 0 || this.index > 0);
	}

	canGoForward(surface?: Surface): boolean {
		if (this.wantsSide(surface)) {
			const tab = this.sideTab;
			return !!tab && tab.historyIndex < tab.history.length - 1;
		}
		const main = this.main;
		return !!main && (main.historyIndex < main.history.length - 1 || this.index < this.stack.length - 1);
	}

	// ── History helpers ──────────────────────────────────────────────────────

	/** Parse a route into the identity fields a tab carries. */
	private identityFromRoute(route: string, label?: string): {
		effectiveRoute: string;
		fields: TabFields;
	} {
		const parsed = parseRoute(route);
		const effectiveRoute = parsed.normalizedRoute || route;
		return {
			effectiveRoute,
			fields: {
				type: parsed.type,
				label: label || parsed.label,
				icon: parsed.icon,
				storagePath: parsed.storagePath,
				virtuesPage: parsed.virtuesPage
			}
		};
	}

	/** Cap a history stack to HISTORY_CAP, dropping from the front. */
	private capHistory(history: string[], index: number): { history: string[]; index: number } {
		if (history.length <= HISTORY_CAP) return { history, index };
		const overflow = history.length - HISTORY_CAP;
		return { history: history.slice(overflow), index: Math.max(0, index - overflow) };
	}

	/** Move a tab to a place in its own history, re-deriving its identity fields. */
	private applyHistoryIndex(tabId: string, newIndex: number): void {
		const tab = this.getTab(tabId);
		if (!tab) return;
		if (newIndex < 0 || newIndex >= tab.history.length) return;

		const route = tab.history[newIndex];
		const { fields } = this.identityFromRoute(route);
		this.patchTab(tabId, (t) => ({ ...t, ...fields, route, historyIndex: newIndex, scrollPosition: 0 }));

		this.persistTabState();
		this.syncActiveToUrl(tabId === this.main?.id);
	}

	/** Normalize a persisted tab so it always carries a valid history stack. */
	private ensureHistory(tab: Tab): Tab {
		const history = Array.isArray(tab.history) && tab.history.length > 0 ? tab.history : [tab.route];
		let index = typeof tab.historyIndex === 'number' ? tab.historyIndex : history.length - 1;
		index = Math.max(0, Math.min(index, history.length - 1));
		return { ...tab, history, historyIndex: index, route: history[index] ?? tab.route };
	}

	// ============================================================================
	// Closing
	// ============================================================================

	/** Remember a closed tab for Recently closed, keeping the newest CLOSED_TABS_CAP. */
	private remember(entry: ClosedTab): void {
		this.closed = [...this.closed, entry].slice(-CLOSED_TABS_CAP);
		this.persistTabState();
	}

	/** Remember a side tab being closed. An empty new chat has nothing to come back to. */
	private rememberClosed(tab: Tab, key: string, index: number): void {
		if (isNewChatRoute(tab.route)) return;
		this.remember({ kind: 'side', tab: $state.snapshot(tab), key, at: index, closedAt: Date.now() });
	}

	/**
	 * ⌘⇧T: bring back the tab closed last, where it was and with its history.
	 * With the strip that is the newest strip tab, or a side tab of the main
	 * item; without it, the newest side tab of the main item.
	 */
	reopenClosedTab(): string | null {
		const key = this.mainKey;
		if (!key || this.singleWindow) return null;
		for (let i = this.closed.length - 1; i >= 0; i--) {
			const entry = this.closed[i];
			if (entry.kind === 'main' ? this.tabsOn : entry.key === key) return this.reopenClosed(i);
		}
		return null;
	}

	/**
	 * Bring back one tab of Recently closed (`closed[i]`). A strip tab goes
	 * back where it was, or opens in the main view when the strip is not
	 * showing. A side tab goes back under its item when that is the main
	 * item, and opens beside it otherwise. One already open again is switched
	 * to rather than doubled.
	 */
	reopenClosed(i: number): string | null {
		const entry = this.closed[i];
		if (!entry || this.singleWindow) return null;
		this.closed = this.closed.filter((_, j) => j !== i);
		this.persistTabState();

		if (entry.kind === 'side') {
			const key = this.mainKey;
			const open = this.sideTabs.find((t) => t.route === entry.tab.route);
			if (open) {
				this.showSide(open.id, true);
				return open.id;
			}
			if (entry.key !== key || !key) return this.openBeside(entry.tab.route, { label: entry.tab.label });
			const set = this.setFor(key);
			const tab: Tab = { ...entry.tab, id: crypto.randomUUID() };
			const tabs = [...set.tabs];
			tabs.splice(Math.min(entry.at, tabs.length), 0, tab);
			set.tabs = tabs;
			this.showSide(tab.id, true);
			return tab.id;
		}

		const front = entry.tab.stack[entry.tab.index];
		if (!this.tabsOn) return this.open(front.route, { label: front.label });
		const already = this.tabs.find((t) => this.frontOf(t)?.route === front.route);
		if (already) {
			this.selectTab(already.id);
			return this.main?.id ?? null;
		}
		// Its items keep their ids, so a view not yet unmounted comes back as
		// it was, unless something has taken an id since.
		const stack = entry.tab.stack.map((t) => (this.locate(t.id) ? { ...t, id: crypto.randomUUID() } : t));
		const plain = this.plainTabs;
		const before = plain[entry.at];
		const at = before ? this.tabs.indexOf(before) : this.tabs.length;
		this.stowSelected();
		const tab = this.addMainTab({ id: crypto.randomUUID(), stack, index: entry.tab.index }, at);
		this.showMainTab(tab);
		return this.main?.id ?? null;
	}

	/**
	 * Whether closing a tab changes anything. The window always shows a main
	 * item, and closing its last one opens a new chat, so the last one, when
	 * it is already an empty new chat, has nothing to close to.
	 */
	private canClose(tabId: string): boolean {
		const at = this.locate(tabId);
		if (at?.kind !== 'main') return true;
		return !(this.stack.length === 1 && isNewChatRoute(this.stack[0].route));
	}

	/** Close a tab. `forget` leaves it out of ⌘⇧T, for a thing that was deleted. */
	closeTab(tabId: string, options?: { forget?: boolean }): void {
		const at = this.locate(tabId);
		if (!at || !this.canClose(tabId)) return;

		if (at.kind === 'main') {
			this.dropMainItem(at.index);
			return;
		}

		if (at.kind === 'tab') {
			this.dropFromTab(at.tab, at.index);
			return;
		}

		if (at.kind === 'browser') {
			this.browser = null;
			const key = this.mainKey;
			if (key) {
				const set = this.sides[key];
				if (set?.activeTabId === tabId) set.activeTabId = set.tabs[0]?.id ?? null;
				this.tidySet(key);
			}
		} else {
			const { key, set } = at;
			const index = set.tabs.findIndex((t) => t.id === tabId);
			if (!options?.forget) this.rememberClosed(set.tabs[index], key, index);
			const tabs = set.tabs.filter((t) => t.id !== tabId);
			if (set.activeTabId === tabId) set.activeTabId = (tabs[index] ?? tabs[index - 1])?.id ?? null;
			set.tabs = tabs;
			this.tidySet(key);
		}

		if (!this.sideOpen) this.focus = 'main';
		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	/**
	 * Take an item off the window's Back. The one in front gives way to the
	 * item behind it, or to a new chat when there is none. Its side set goes
	 * with it unless another item on the stack shares it.
	 */
	private dropMainItem(index: number): void {
		const entry = this.stack[index];
		const key = setKeyOf(entry);
		const wasFront = index === this.index;
		let stack = this.stack.filter((_, i) => i !== index);
		let front = this.index;
		if (index < front) front--;
		else if (wasFront) {
			if (front > 0) front--;
			else stack = [this.newChatTab(), ...stack];
		}
		this.stack = stack;
		this.index = Math.min(front, stack.length - 1);
		if (!this.anyItemKeyed(key)) delete this.sides[key];
		if (wasFront) this.arrive(false);
		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	/**
	 * Take an item off the Back of a strip tab that is not selected. A tab
	 * left with nothing goes from the strip.
	 */
	private dropFromTab(tab: MainTab, index: number): void {
		const key = setKeyOf(tab.stack[index]);
		const stack = tab.stack.filter((_, i) => i !== index);
		if (stack.length === 0) {
			this.tabs = this.tabs.filter((t) => t.id !== tab.id);
		} else {
			tab.stack = stack;
			if (index <= tab.index) tab.index = Math.max(0, tab.index - 1);
		}
		if (!this.anyItemKeyed(key)) delete this.sides[key];
		this.persistTabState();
	}

	/** Whether any main item, in front or on any tab's Back, keeps the side set `key`. */
	private anyItemKeyed(key: string): boolean {
		if (this.stack.some((t) => setKeyOf(t) === key)) return true;
		return this.tabs.some((t) => !this.isLive(t) && t.stack.some((x) => setKeyOf(x) === key));
	}

	/**
	 * Close every tab that shows a route, wherever it is, and drop the side
	 * set of an item on it. Used when deleting an entity.
	 */
	closeTabsByRoute(route: string): void {
		const everywhere = [
			...this.getAllTabs(),
			...this.tabs.filter((t) => !this.isLive(t)).flatMap((t) => t.stack)
		];
		const ids = new Set(everywhere.filter((t) => t.route === route).map((t) => t.id));
		for (const id of ids) this.closeTab(id, { forget: true });
		delete this.sides[route];
	}

	// ============================================================================
	// Showing and changing tabs
	// ============================================================================

	/**
	 * Show a tab. An item elsewhere on the window's Back comes to the front as
	 * the newest. A side tab comes to the front of the side pane and opens it;
	 * one under another item shows that item first.
	 */
	showTab(tabId: string): void {
		const at = this.locate(tabId);
		if (!at) return;

		if (at.kind === 'main') {
			if (at.index === this.index) {
				if (this.focus !== 'main') this.focus = 'main';
				return;
			}
			this.bringForward(at.index);
			return;
		}

		// On the Back of another strip tab: select that tab, and bring the
		// item to its front.
		if (at.kind === 'tab') {
			this.selectTab(at.tab.id);
			const index = this.stack.findIndex((t) => t.id === tabId);
			if (index !== -1 && index !== this.index) this.bringForward(index);
			return;
		}

		if (at.kind === 'side' && at.key !== this.mainKey) {
			const owner = this.stack.findIndex((t) => setKeyOf(t) === at.key);
			if (owner !== -1) this.bringForward(owner);
			else if (at.key.startsWith('/')) this.openMain(at.key);
			if (this.mainKey !== at.key) return;
		}

		const set = this.sideSet;
		if (set.activeTabId === tabId && set.open && this.focus === 'side') return;
		this.showSide(tabId, true);
	}

	updateTab(tabId: string, updates: Partial<Omit<Tab, 'id' | 'createdAt'>>): void {
		const current = this.getTab(tabId);
		if (!current) return;
		// Views report their label and icon on every change (a page's title as
		// you type it); one that matches what the tab has already changes
		// nothing, and must not rebuild the shell.
		if (Object.entries(updates).every(([k, v]) => current[k as keyof Tab] === v)) return;

		const routeChanged = updates.route !== undefined;
		const place = this.locate(tabId)?.kind;
		const isMainItem = place === 'main' || place === 'tab';
		const oldKey = isMainItem ? setKeyOf(current) : null;

		const next = this.patchTab(tabId, (t) => {
			const tab = { ...t, ...updates };
			// A route change here is an identity refinement of the SAME viewport
			// (e.g. new chat "/" → "/chat/chat_xyz"), not a navigation. Replace the
			// current history slot in place rather than pushing a new entry, so the
			// back button never lands on the pre-refinement route.
			if (routeChanged && updates.route) {
				const history = [...t.history];
				history[t.historyIndex] = updates.route;
				tab.history = history;
			}
			return tab;
		});

		// The item keeps its side set when its route moves: a new chat getting
		// its id, a view redirecting to its new address.
		if (oldKey && next) this.moveSet(oldKey, setKeyOf(next));

		this.persistTabState();
		if (routeChanged) this.syncActiveToUrl(false);
	}

	/**
	 * Point one tab at another route in place, re-resolving what kind of tab
	 * it is: the redirect for a route that moved to a different view (an old
	 * Settings route that is now Sources). It replaces the tab's current
	 * history slot, so Back skips the old route, and it acts on that tab
	 * whichever surface has focus.
	 */
	retarget(tabId: string, route: string, label?: string): void {
		const { effectiveRoute, fields } = this.identityFromRoute(route, label);
		this.updateTab(tabId, { ...fields, route: effectiveRoute });
	}

	/**
	 * Compact a side tab to its icon, or expand it back. A compact tab (stored
	 * as `pinned`) sorts to the front of its strip.
	 */
	toggleCompact(tabId: string): void {
		const at = this.locate(tabId);
		if (at?.kind === 'browser') {
			this.patchTab(tabId, (t) => ({ ...t, pinned: !t.pinned }));
		} else if (at?.kind === 'side') {
			const tabs = at.set.tabs.map((t) => (t.id === tabId ? { ...t, pinned: !t.pinned } : t));
			at.set.tabs = [...tabs].sort((a, b) => Number(!!b.pinned) - Number(!!a.pinned));
		} else {
			return;
		}
		this.persistTabState();
	}

	/**
	 * Set the side strip's order from an array of tab ids, as dndzone gives
	 * it. The browser stays first.
	 */
	setSideOrder(tabIds: string[]): void {
		const key = this.mainKey;
		const set = key ? this.sides[key] : undefined;
		if (!set) return;
		const byId = new Map(set.tabs.map((t) => [t.id, t]));
		const ordered = tabIds.map((id) => byId.get(id)).filter((t): t is Tab => t !== undefined);
		const rest = set.tabs.filter((t) => !tabIds.includes(t.id));
		set.tabs = [...ordered, ...rest];
		this.persistTabState();
	}

	// ============================================================================
	// Tab Query Methods
	// ============================================================================

	/** A tab on screen that matches: the main item, its side set or the browser. */
	findOnScreen(predicate: (tab: Tab) => boolean): Tab | undefined {
		return this.onScreen().find(predicate);
	}

	/** The surface a tab shows on: 'main' for a main item, 'side' for a side tab or the browser. */
	surfaceOf(tabId: string): Surface | null {
		const at = this.locate(tabId);
		if (!at) return null;
		return at.kind === 'main' || at.kind === 'tab' ? 'main' : 'side';
	}

	/**
	 * Every tab the shell holds: the main items, every side set and the
	 * browser. Of a strip tab that is not selected, only the item it shows
	 * and the temporary chats on its Back, which are the only copy of
	 * themselves (keepAlive); its other items load from their routes when
	 * it is selected.
	 */
	getAllTabs(): Tab[] {
		const all = [...this.stack];
		if (this.tabsOn) {
			const seen = new Set(all.map((t) => t.id));
			for (const tab of this.tabs) {
				if (this.isLive(tab)) continue;
				tab.stack.forEach((t, i) => {
					if (seen.has(t.id) || (i !== tab.index && !mustStayMounted(t))) return;
					seen.add(t.id);
					all.push(t);
				});
			}
		}
		for (const set of Object.values(this.sides)) all.push(...set.tabs);
		if (this.browser) all.push(this.browser);
		return all;
	}

	// ============================================================================
	// The side pane
	// ============================================================================

	/** Open the side pane on the main item's set. */
	openSidePane(): void {
		// The phone shell shows a single view and has no side pane.
		if (this.singleWindow) return;
		const key = this.mainKey;
		if (!key) return;
		this.setFor(key).open = true;
		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	/** Close the side pane. Its tabs stay in the item's set. */
	closeSidePane(): void {
		const key = this.mainKey;
		const set = key ? this.sides[key] : undefined;
		this.focus = 'main';
		if (!key || !set?.open) return;
		set.open = false;
		this.tidySet(key);
		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	/**
	 * The main header's toggle and ⌘\: close the side pane, or open it on
	 * the main item's set as it was left. A set with nothing in it starts a
	 * new chat there, so the pane never opens empty.
	 */
	toggleSidePane(): void {
		if (this.singleWindow || !this.main) return;
		if (this.sideOpen) this.closeSidePane();
		else if (this.sideTabs.length > 0) this.openSidePane();
		else this.newChat('side');
	}

	/** Give a surface the focus, where calls that name no surface act. */
	setFocus(surface: Surface): void {
		const focus: Surface = surface === 'side' && this.sideOpen ? 'side' : 'main';
		if (this.focus === focus) return;
		this.focus = focus;
		this.persistTabState();
	}

	/**
	 * Step through the side pane's tabs (⌘⇧[ and ⌘⇧]), wrapping at both
	 * ends. No-ops while the pane is closed or holds fewer than two.
	 */
	cycleSideTab(direction: 1 | -1): void {
		if (!this.sideOpen) return;
		const tabs = this.sideTabs;
		if (tabs.length < 2) return;
		const current = tabs.findIndex((t) => t.id === this.sideTab?.id);
		if (current === -1) return;
		const next = (current + direction + tabs.length) % tabs.length;
		this.showTab(tabs[next].id);
	}

	/**
	 * Open a route in the side pane, beside the main item: ⌘-click (Ctrl
	 * elsewhere), Open beside, and the views that show a thing's detail next
	 * to a list. A thing already on screen, the main item or a tab in its
	 * side set, comes to the front instead of opening twice. Focus stays
	 * where it was, so the chat you clicked in keeps the keyboard. `icon`
	 * overrides the one the route gives the tab.
	 */
	openBeside(route: string, options: { label?: string; icon?: string } = {}): string {
		// Nothing is beside anything on a phone: open is open.
		if (this.singleWindow) return this.open(route, { label: options.label });

		const { effectiveRoute, fields } = this.identityFromRoute(route, options.label);
		if (this.main?.route === effectiveRoute) {
			this.focus = 'main';
			return this.main.id;
		}
		const there = this.sideTabs.find((t) => t.route === effectiveRoute);
		if (there) {
			this.showSide(there.id);
			return there.id;
		}
		const icon = options.icon ?? fields.icon;
		return this.addSide({ ...fields, icon, route: effectiveRoute }, { adjacent: true });
	}

	/**
	 * Open a route the app produced on the owner's behalf: a page the
	 * assistant just created or edited, the interview's narrative document,
	 * the Open button on a result card. It joins the side set of the chat it
	 * came from (`chat`, the chat's tab id or route), which may not be the
	 * main item when a chat replies in the background, and that pane opens by
	 * itself to show it. With no `chat` it joins the main item's set.
	 */
	openBesideChat(route: string, options: { chat?: string; label?: string } = {}): string {
		// Not a visit: the app opened this, the owner did not walk to it.
		this.programmaticOpen = true;
		try {
			const { chat, label } = options;
			if (this.singleWindow) return this.open(route, { label });
			const key = chat ? this.keyFrom(chat) : this.mainKey;
			if (!key) return this.openBeside(route, { label });
			const { effectiveRoute, fields } = this.identityFromRoute(route, label);
			const here = key === this.mainKey;
			const set = this.setFor(key);
			const there = (here ? this.sideTabs : set.tabs).find((t) => t.route === effectiveRoute);
			if (!there) return this.addSide({ ...fields, route: effectiveRoute }, { key, adjacent: true });
			set.activeTabId = there.id;
			set.open = true;
			this.persistTabState();
			if (here) this.syncActiveToUrl(false);
			return there.id;
		} finally {
			this.programmaticOpen = false;
		}
	}

	/**
	 * Make a side tab the main item: the side tab's Open here, or the tab
	 * dropped on the main view. The tab keeps its id, so its view slides
	 * across instead of loading again. The browser stays beside.
	 */
	moveToMain(tabId: string): void {
		const at = this.locate(tabId);
		if (at?.kind !== 'side') return;
		const { key, set } = at;
		const index = set.tabs.findIndex((t) => t.id === tabId);
		const tab = set.tabs[index];
		const tabs = set.tabs.filter((t) => t.id !== tabId);
		if (set.activeTabId === tabId) set.activeTabId = (tabs[index] ?? tabs[index - 1])?.id ?? null;
		set.tabs = tabs;
		this.tidySet(key);
		this.pushMain({ ...tab, history: [tab.route], historyIndex: 0 });
	}

	// ============================================================================
	// The strip (tabs on top)
	// ============================================================================

	/**
	 * Show or put away the strip, as the sidebar hides and shows with the
	 * tabs style. Showing it brings back the tabs as they were: the main
	 * item selects its tab, or joins at the end as a new one carrying the
	 * window's Back. Putting it away keeps the tabs for next time, and the
	 * window's one stack goes on from the selected tab's.
	 */
	setTabsMode(on: boolean): void {
		const next = on && !this.singleWindow;
		if (next === this.tabsOn) return;
		if (next) this.enterTabs();
		else this.leaveTabs();
		this.persistTabState();
	}

	private enterTabs(): void {
		const main = this.main;
		let tab = main ? this.tabs.find((t) => t.stack[t.index]?.route === main.route) : undefined;
		if (!tab && main && this.homes.includes(main.route)) {
			tab = this.tabs.find((t) => t.home === main.route);
		}
		// The tab takes the window's stack as it is: its own was put away when
		// the strip last went, and the window's has the newer Back.
		tab ??= this.addMainTab({
			id: crypto.randomUUID(),
			stack: [],
			index: 0,
			home: main && this.homes.includes(main.route) ? main.route : undefined
		});
		this.selectedTabId = tab.id;
		this.tabsOn = true;
	}

	private leaveTabs(): void {
		// The window's items go on as its one stack, so the tab keeps copies
		// with ids of their own: one id never names two views.
		const tab = this.selectedTab;
		if (tab) {
			tab.stack = this.stack.map((t) => ({ ...$state.snapshot(t), id: crypto.randomUUID() }));
			tab.index = this.index;
		}
		this.tabsOn = false;
	}

	/**
	 * The doors' routes, in the order the strip shows them. A tab whose door
	 * went becomes a plain tab, first among them; a plain tab showing a new
	 * door's route becomes that door's tab.
	 */
	setHomes(routes: string[]): void {
		if (routes.length === this.homes.length && routes.every((r, i) => r === this.homes[i])) return;
		const homes = new Set(routes);
		const kept: MainTab[] = [];
		const freed: MainTab[] = [];
		const rest: MainTab[] = [];
		for (const tab of this.tabs) {
			if (tab.home && homes.has(tab.home)) kept.push(tab);
			else if (tab.home) freed.push({ ...tab, home: undefined });
			else rest.push(tab);
		}
		for (const route of routes) {
			if (kept.some((t) => t.home === route)) continue;
			const i = rest.findIndex((t) => this.frontOf(t)?.route === route);
			if (i === -1) continue;
			const [tab] = rest.splice(i, 1);
			kept.push({ ...tab, home: route });
		}
		this.homes = routes;
		this.tabs = [...kept, ...freed, ...rest];
		this.persistTabState();
	}

	/** Put the selected tab's stack away from the window's, before another tab shows. */
	private stowSelected(): void {
		const tab = this.selectedTab;
		if (!tab || !this.tabsOn) return;
		tab.stack = [...this.stack];
		tab.index = this.index;
	}

	/** Show a strip tab: its stack becomes the window's. */
	private showMainTab(tab: MainTab): void {
		const carry = this.sideOpen && !!this.browser;
		this.selectedTabId = tab.id;
		this.stack = [...tab.stack];
		this.index = Math.max(0, Math.min(tab.index, this.stack.length - 1));
		this.arrive(carry);
		this.persistTabState();
		// Switching tabs is not a step on Back, so the browser's own Back
		// never switches tabs.
		this.syncActiveToUrl(false);
	}

	/** Add a tab to the strip at `at` in `tabs` (the end by default); returns it as the store holds it. */
	private addMainTab(tab: MainTab, at = this.tabs.length): MainTab {
		const tabs = [...this.tabs];
		tabs.splice(Math.max(0, Math.min(at, tabs.length)), 0, tab);
		this.tabs = tabs;
		return this.tabs.find((t) => t.id === tab.id)!;
	}

	/** Where a new tab goes in `tabs`: right after the selected one, or first among the plain tabs. */
	private get afterSelected(): number {
		const selected = this.selectedTab;
		const plain = this.plainTabs;
		if (selected && plain.includes(selected)) return this.tabs.indexOf(selected) + 1;
		return plain.length ? this.tabs.indexOf(plain[0]) : this.tabs.length;
	}

	/**
	 * Select a strip tab. A door with no tab yet (`home:` id) gets one.
	 */
	selectTab(id: string): void {
		if (!this.tabsOn) return;
		if (id.startsWith(HOME_ID_PREFIX)) {
			this.selectHome(id.slice(HOME_ID_PREFIX.length));
			return;
		}
		const next = this.tabs.find((t) => t.id === id);
		if (!next) return;
		if (next.home && this.homes.includes(next.home)) {
			this.selectHome(next.home);
			return;
		}
		if (id === this.selectedTabId) {
			this.focus = 'main';
			return;
		}
		this.stowSelected();
		this.showMainTab(next);
	}

	/**
	 * Select the tab of a door, making it on first use. Picked again
	 * while it is selected, it goes back to its front page, a step Back can
	 * undo.
	 */
	selectHome(route: string): void {
		if (!this.tabsOn) return;
		const tab = this.tabs.find((t) => t.home === route);
		if (tab && tab.id === this.selectedTabId) {
			this.openMain(route);
			return;
		}
		if (tab) {
			this.stowSelected();
			this.showMainTab(tab);
			return;
		}
		const { effectiveRoute, fields } = this.identityFromRoute(route);
		this.stowSelected();
		const made = this.addMainTab(
			{ id: crypto.randomUUID(), stack: [makeTab({ ...fields, route: effectiveRoute })], index: 0, home: route },
			0
		);
		this.showMainTab(made);
	}

	/**
	 * Open a route in a tab of its own, after the selected one: ⌘-click, a
	 * search result, a new thing. A tab that shows it already, or the door
	 * it names, is selected instead. Without the strip it opens in
	 * the main view. Returns the item's id.
	 */
	openTab(route: string, options: { label?: string } = {}): string {
		if (!this.tabsOn) return this.open(route, { label: options.label });
		const { effectiveRoute, fields } = this.identityFromRoute(route, options.label);
		if (fields.type === 'browser') return this.openBrowser({ ...fields, route: effectiveRoute });
		const there = this.tabs.find((t) => this.frontOf(t)?.route === effectiveRoute);
		if (there) {
			this.selectTab(there.id);
			return this.main?.id ?? '';
		}
		if (this.homes.includes(effectiveRoute)) {
			this.selectHome(effectiveRoute);
			return this.main?.id ?? '';
		}
		const item = makeTab({ ...fields, route: effectiveRoute });
		const at = this.afterSelected;
		this.stowSelected();
		this.showMainTab(this.addMainTab({ id: crypto.randomUUID(), stack: [item], index: 0 }, at));
		return item.id;
	}

	/** Close a strip tab. A door is not closed. */
	closeMainTab(id: string): void {
		const tab = this.tabs.find((t) => t.id === id);
		const plain = this.plainTabs;
		const at = tab ? plain.indexOf(tab) : -1;
		if (!tab || at === -1) return;
		const live = this.isLive(tab);
		const stack = live ? [...this.stack] : tab.stack;
		const index = live ? this.index : tab.index;
		const front = stack[index];
		if (front && !isNewChatRoute(front.route)) {
			this.remember({ kind: 'main', tab: $state.snapshot({ id: tab.id, stack, index }), at, closedAt: Date.now() });
		}
		this.tabs = this.tabs.filter((t) => t.id !== id);
		if (live) {
			// The selected tab gives way to the one on its right, else its
			// left, else a new tab: the main view always shows something.
			const rest = plain.filter((t) => t.id !== id);
			const next = rest[at] ?? rest[at - 1];
			this.showMainTab(next ?? this.addMainTab({ id: crypto.randomUUID(), stack: [this.newChatTab()], index: 0 }));
		}
		// The side sets of its items go with them, unless another item has one.
		for (const item of stack) {
			const key = setKeyOf(item);
			if (!this.anyItemKeyed(key)) delete this.sides[key];
		}
		this.persistTabState();
	}

	/** ⌘W with the strip: close the selected tab, unless it is a door. */
	closeSelectedTab(): void {
		if (this.selectedTabId) this.closeMainTab(this.selectedTabId);
	}

	/** Close every plain tab but one, which is selected. */
	closeOtherTabs(id: string): void {
		this.selectTab(id);
		for (const tab of this.plainTabs) if (tab.id !== id) this.closeMainTab(tab.id);
	}

	/** Ctrl-Tab and ⇧⌘[ ]: the next or previous strip tab, wrapping at the ends. */
	cycleMainTab(direction: 1 | -1): void {
		const strip = this.stripTabs;
		if (strip.length < 2) return;
		const current = strip.findIndex((t) => t.id === this.selectedTabId);
		const next = (current + direction + strip.length) % strip.length;
		this.selectTab(strip[next].id);
	}

	/** ⌘1 to ⌘8 pick that tab, doors counted; ⌘9 the last. */
	selectTabAt(n: number): void {
		const strip = this.stripTabs;
		const tab = n >= 9 ? strip[strip.length - 1] : strip[n - 1];
		// The key for the tab you are on changes nothing, a door's included.
		if (tab && tab.id !== this.selectedTabId) this.selectTab(tab.id);
	}

	/** Set the order of the plain tabs from an array of tab ids, as dndzone gives it. */
	setStripOrder(ids: string[]): void {
		const plain = this.plainTabs;
		const byId = new Map(plain.map((t) => [t.id, t]));
		const ordered = ids.map((id) => byId.get(id)).filter((t): t is MainTab => !!t);
		const rest = plain.filter((t) => !ids.includes(t.id));
		const homes = this.tabs.filter((t) => !plain.includes(t));
		this.tabs = [...homes, ...ordered, ...rest];
		this.persistTabState();
	}

	/**
	 * A side tab dropped on the strip: it becomes a strip tab there (`at`
	 * among the plain tabs) and is selected. It keeps its id, so its view
	 * moves across instead of loading again.
	 */
	moveToStrip(tabId: string, at: number): void {
		const place = this.locate(tabId);
		if (place?.kind !== 'side' || !this.tabsOn) return;
		const { key, set } = place;
		const index = set.tabs.findIndex((t) => t.id === tabId);
		const item = set.tabs[index];
		const tabs = set.tabs.filter((t) => t.id !== tabId);
		if (set.activeTabId === tabId) set.activeTabId = (tabs[index] ?? tabs[index - 1])?.id ?? null;
		set.tabs = tabs;
		this.tidySet(key);
		const plain = this.plainTabs;
		const before = plain[at];
		this.stowSelected();
		const tab = this.addMainTab(
			{ id: crypto.randomUUID(), stack: [{ ...item, history: [item.route], historyIndex: 0 }], index: 0 },
			before ? this.tabs.indexOf(before) : this.tabs.length
		);
		this.showMainTab(tab);
	}

	/**
	 * Whether a strip tab can open beside (`moveBeside`): a plain tab, and
	 * not the last one while you are on it, which would leave the main view
	 * with nothing to show.
	 */
	canMoveBeside(id: string): boolean {
		if (!this.tabsOn || this.singleWindow) return false;
		const plain = this.plainTabs;
		const tab = plain.find((t) => t.id === id);
		return !!tab && (plain.length > 1 || !this.isLive(tab));
	}

	/**
	 * A strip tab dropped on the side pane, or on the right of the main view
	 * while the pane is closed: what it shows opens beside the main item and
	 * the tab leaves the strip, the reverse of `moveToStrip`. The item keeps
	 * its id and its own Back, so its view moves across instead of loading
	 * again. Dropping the tab you are on selects the tab on its right, else
	 * its left, first, so it opens beside the tab you land on.
	 */
	moveBeside(id: string): void {
		if (!this.canMoveBeside(id)) return;
		const plain = this.plainTabs;
		const tab = plain.find((t) => t.id === id)!;
		const live = this.isLive(tab);
		const stack = live ? [...this.stack] : tab.stack;
		const item = stack[live ? this.index : tab.index];
		if (!item) return;
		this.tabs = this.tabs.filter((t) => t.id !== id);
		if (live) {
			const at = plain.indexOf(tab);
			const rest = plain.filter((t) => t.id !== id);
			this.showMainTab(rest[at] ?? rest[at - 1]);
		}
		// The side sets of the tab's items go with it, as on close: the item
		// it showed is a side tab now, and a side tab has no set of its own.
		for (const other of stack) {
			const key = setKeyOf(other);
			if (!this.anyItemKeyed(key)) delete this.sides[key];
		}
		const key = this.mainKey;
		if (!key) return;
		const set = this.setFor(key);
		const there = set.tabs.find((t) => t.route === item.route);
		if (there) {
			// Already beside: the dropped tab's copy comes to the front instead.
			set.activeTabId = there.id;
		} else {
			const at = set.tabs.findIndex((t) => t.id === set.activeTabId);
			const tabs = [...set.tabs];
			tabs.splice(at === -1 ? tabs.length : at + 1, 0, { ...item });
			set.tabs = tabs;
			set.activeTabId = item.id;
		}
		set.open = true;
		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	/** Size the side pane, in px. SplitContainer keeps it inside the window. */
	setSideWidth(sidePx: number): void {
		const width = Math.max(SIDE_PANE_MIN_PX, Math.round(sidePx));
		if (width === this.sideWidth) return;
		this.sideWidth = width;
		this.persistTabState();
	}
}

// ============================================================================
// Export singleton
// ============================================================================

export const windowShellStore = new WindowShellStore();

// Expose to window for debugging
if (typeof window !== 'undefined') {
	(window as unknown as { windowShellStore: WindowShellStore }).windowShellStore = windowShellStore;
}
