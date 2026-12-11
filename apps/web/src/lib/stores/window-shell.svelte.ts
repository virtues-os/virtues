/**
 * Window Shell Store
 *
 * The window's shell: what the main view shows, the side pane beside it,
 * and the address. agents/plan/shell-plan.md has the design.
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
 * view or the side pane was last clicked in, and a call with no pane named
 * acts there. 'left' names the main view and 'right' the side pane, so the
 * method names and arguments callers already use keep working.
 *
 * The phone has one window: no side pane, and the main item navigates in
 * place with its own history, as it always has.
 */

import {
	type Tab,
	type TabType,
	type PaneState,
	entityIdToRoute,
	routeToEntityId
} from '$lib/tabs/types';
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
type PaneId = 'left' | 'right';
type TabFields = Pick<Tab, 'type' | 'label' | 'icon' | 'storagePath' | 'virtuesPage'>;

/** Where a tab lives in the shell. */
type Place =
	| { kind: 'main'; index: number }
	| { kind: 'side'; key: string; set: SideSet }
	| { kind: 'browser' };

// Input shape for tab creation — history/historyIndex are seeded internally.
type TabInput = Omit<Tab, 'id' | 'createdAt' | 'history' | 'historyIndex'>;

/**
 * Build a route from an entity ID using namespace-based URLs
 */
export function getRouteFromEntityId(entityId: string): string {
	return entityIdToRoute(entityId);
}

// ============================================================================
// Constants
// ============================================================================

/**
 * The desktop's saved shell. It must not start with `virtues-window-tabs-`:
 * `migratePerSpaceTabKeys` deletes every key with that prefix.
 */
const SHELL_STORAGE_KEY = 'virtues-window-shell';
const SHELL_STORAGE_VERSION = 11;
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
/** How many closed side tabs ⌘⇧T can bring back. */
const CLOSED_TABS_CAP = 20;

/** The side pane's width until you drag it. */
export const SIDE_PANE_PX = 480;
/** The narrowest the side pane can be dragged. */
export const SIDE_PANE_MIN_PX = 320;
/** The main view never gets narrower than this for the side pane. */
const MAIN_VIEW_MIN_PX = 360;

/**
 * The gap between the main view and the side pane. There is none: the two
 * cards meet at one hairline, the side card's left edge.
 * TODO(2026-12-11): migrate SplitContainer's gutter plumbing (`Frame.gutter`,
 * `--gutter-width`) off this constant and delete it, once the slice 6 rename
 * of that file has landed.
 */
export const SPLIT_GUTTER_PX = 0;

/**
 * The side pane's width as drawn in a window `totalPx` wide (the main view and
 * the side pane together): its saved width, leaving the main view its room.
 */
export function sidePaneWidthIn(totalPx: number, sideWidth: number): number {
	if (!(totalPx > 0)) return sideWidth;
	return Math.min(sideWidth, Math.max(SIDE_PANE_MIN_PX, totalPx - MAIN_VIEW_MIN_PX - SPLIT_GUTTER_PX));
}

const EMPTY_SET: SideSet = Object.freeze({ tabs: [] as Tab[], activeTabId: null, open: false }) as SideSet;

/** The key of a main item's side set: its route, or its id while it is a new chat. */
function setKeyOf(tab: Tab): string {
	return isNewChat(tab.route) ? tab.id : tab.route;
}

function makeTab(input: TabInput): Tab {
	return { ...input, id: crypto.randomUUID(), history: [input.route], historyIndex: 0, createdAt: Date.now() };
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
	/** The surface last clicked in, where a call with no pane named acts. */
	focus = $state<Surface>('main');
	/** The window's one Browser tab, shown first in the side pane under every item. */
	browser = $state<Tab | null>(null);
	/** The side pane's width in px, saved per device. */
	sideWidth = $state(SIDE_PANE_PX);

	/** True while the seam between the panes is held. The header's strip
	 *  then follows the pointer instead of easing after it. */
	paneResizing = $state(false);

	// Swipe progress — kept as no-op to avoid breaking UnifiedSidebar touch handlers.
	// With a single space there's nothing to swipe to, so this never changes.
	swipeProgress = $state(0);

	viewCacheVersion = $state<number>(0); // Incremented when cache is invalidated

	private initialized = false;
	private urlSyncEnabled = false;
	private _skipUrlSync = false;
	/**
	 * Visits are reported from `syncActiveToUrl` — the one place every
	 * activation passes, which already skips restores and deep links. Armed
	 * only after the first sync at boot, so the tab that came back from
	 * localStorage is not counted as opened; and lowered while an open the
	 * app made on the owner's behalf is in flight (`openRouteInSplitOrActive`).
	 */
	private visitsArmed = false;
	private programmaticOpen = false;
	/**
	 * Side tabs you closed, newest last, for ⌘⇧T, with the item they were
	 * under. Each keeps its history, so a reopened tab's Back still works.
	 * Not kept across reloads.
	 */
	private closedTabs: { tab: Tab; key: string; index: number }[] = [];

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
	get isSplit(): boolean {
		return !this.singleWindow && this.sideSet.open && this.sideTabs.length > 0;
	}

	/** The surface a call with no pane named acts on. */
	private get surface(): Surface {
		return this.focus === 'side' && this.isSplit ? 'side' : 'main';
	}

	/** The tab on the focused surface. */
	get activeTab(): Tab | undefined {
		return this.surface === 'side' ? this.sideTab : this.main;
	}

	/** What is on screen: the main item, and the side pane's tab when it shows. */
	get shownTabs(): Tab[] {
		const shown: Tab[] = [];
		if (this.main) shown.push(this.main);
		const side = this.isSplit ? this.sideTab : undefined;
		if (side) shown.push(side);
		return shown;
	}

	/** Whether a tab is in front of its surface. */
	isShown(tabId: string): boolean {
		return this.shownTabs.some((t) => t.id === tabId);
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
				if (this.activeTab?.route !== '/chat') {
					this.navigate('/chat', { label: 'Chat' });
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
		const side = this.isSplit ? this.sideTab : undefined;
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
		if (this.visitsArmed) visits.note(this.activeTab?.route, this.programmaticOpen);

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
	handleDeepLink(path: string, rightRoute: string | null, fromHistory = false): void {
		this._skipUrlSync = true;

		try {
			const namesMain = !!path && (fromHistory || path !== '/');
			if (namesMain) this.reconcileMain(path, fromHistory);

			if (rightRoute && this.singleWindow) {
				// No side pane on the phone — a ?right= deep link lands in the
				// one window, with the main route behind it in history where
				// back can reach it.
				this.openTabFromRoute(rightRoute, { focusExisting: true });
			} else if (rightRoute && fromHistory) {
				this.reconcileSide(rightRoute);
			} else if (rightRoute) {
				this.openRouteBeside(rightRoute);
			} else if (namesMain && !fromHistory) {
				this.disableSplit();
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
		const rightRoute = searchParams.get('right');

		// Preserve route-level params (e.g. ?page=N) — only ?right= is the shell's.
		const routeParams = new URLSearchParams(searchParams);
		routeParams.delete('right');
		const routeWithParams = routeParams.size > 0 ? `${path}?${routeParams}` : path;

		this.handleDeepLink(routeWithParams, rightRoute, true);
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
				sideWidth: this.sideWidth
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
		if (data?.version !== SHELL_STORAGE_VERSION) return false;

		const seen = new Set<string>();
		const stack = this.cleanTabs(data.stack, seen);
		if (stack.length === 0) return false;
		const [browser] = this.cleanTabs(data.browser ? [data.browser] : [], seen);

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
		return true;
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
		const panes = (data.panes as PaneState[]).map((pane) => {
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
		const panes = (data.panes as PaneState[]).map((pane) => {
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

	/** Where a tab lives: on the window's Back, in a side set, or the browser. */
	private locate(tabId: string): Place | null {
		const index = this.stack.findIndex((t) => t.id === tabId);
		if (index !== -1) return { kind: 'main', index };
		if (this.browser?.id === tabId) return { kind: 'browser' };
		for (const [key, set] of Object.entries(this.sides)) {
			if (set.tabs.some((t) => t.id === tabId)) return { kind: 'side', key, set };
		}
		return null;
	}

	/** A tab by id, wherever it lives. */
	getTab(tabId: string): Tab | undefined {
		const at = this.locate(tabId);
		if (!at) return undefined;
		if (at.kind === 'main') return this.stack[at.index];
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
		const onStack = new Set(this.stack.map(setKeyOf));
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
		const carry = this.isSplit && !!this.browser;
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
		const carry = this.isSplit && !!this.browser;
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

	/** Navigate one tab in place, pushing onto its own history. */
	private walk(tabId: string, route: string, fields: TabFields): string {
		const next = this.patchTab(tabId, (t) => {
			const base = t.history.slice(0, t.historyIndex + 1);
			base.push(route);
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
		const tab = this.isSplit ? this.sideTab : undefined;
		if (!tab || tab.type === 'browser' || fields.type === 'browser') {
			return this.addSide({ ...fields, route: effectiveRoute }, { adjacent: true });
		}
		if (tab.route === effectiveRoute) {
			this.focus = 'side';
			return tab.id;
		}
		return this.walk(tab.id, effectiveRoute, fields);
	}

	/** Whether a call acts on the side pane: it names it, or names no pane and the side pane has focus. */
	private wantsSide(paneId?: string): boolean {
		if (this.singleWindow) return false;
		return paneId === 'right' || (paneId !== 'left' && this.surface === 'side');
	}

	/** The tabs on screen for duplicate checks: the main item and its side set. */
	private onScreen(): { tab: Tab; paneId: PaneId }[] {
		const found: { tab: Tab; paneId: PaneId }[] = [];
		if (this.main) found.push({ tab: this.main, paneId: 'left' });
		for (const tab of this.sideTabs) found.push({ tab, paneId: 'right' });
		return found;
	}

	/** The side set a call came from, by a tab id or a main item's route. */
	private keyFrom(from: string): string | null {
		const at = this.locate(from);
		if (at?.kind === 'main') return setKeyOf(this.stack[at.index]);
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
	 * Add a tab: a new main item, or a tab in the side pane when `paneId`
	 * names it or it has focus. `adjacent` puts a side tab right after the
	 * one in front.
	 */
	openTab(input: TabInput, paneId?: string, options?: { adjacent?: boolean }): string {
		// One window on the phone. Every caller that means "open this somewhere"
		// means "show this" here, and showing it is a navigation of the window
		// already open.
		if (this.singleWindow && this.main) return this.openMain(input.route, input.label);
		if (this.wantsSide(paneId)) {
			return this.addSide(input, { adjacent: options?.adjacent });
		}
		if (input.type === 'browser' && !this.singleWindow) return this.openBrowser(input);
		return this.pushMain(makeTab(input));
	}

	/**
	 * Route → tab dispatcher. Behavior depends on options:
	 * - default          → replace the item on the calling surface (`openHere`),
	 *                      as a link does, and Back returns
	 * - forceNew: true   → open beside, in the side pane
	 * - focusExisting    → bring the thing to the front if it is on screen,
	 *                      else open it here
	 *
	 * `focusExisting` must never fall through to *create*: a fresh chat lives
	 * at `/` until its first message, so a create-on-miss dedupe opened
	 * another window on every press of New chat.
	 */
	openTabFromRoute(route: string, options?: {
		label?: string;
		forceNew?: boolean;
		adjacent?: boolean;
		focusExisting?: boolean;
		preferEmptyPane?: boolean;
		paneId?: 'left' | 'right';
	}): string {
		if (options?.forceNew) {
			return this.openRouteBeside(route, options.label);
		}

		if (options?.focusExisting) {
			const parsed = parseRoute(route);
			const effectiveRoute = parsed.normalizedRoute || route;
			const shown = this.onScreen();

			let result: { tab: Tab; paneId: string } | undefined;
			if (parsed.entityId) {
				result = shown.find(({ tab: t }) => t.route === effectiveRoute);
			} else if (parsed.virtuesPage) {
				result = shown.find(({ tab: t }) => t.type === 'virtues' && t.virtuesPage === parsed.virtuesPage);
			} else if (parsed.storagePath) {
				result = shown.find(({ tab: t }) => t.type === 'drive' && t.storagePath === parsed.storagePath);
			} else {
				result = shown.find(({ tab: t }) => t.type === parsed.type && !t.virtuesPage && !t.storagePath && !routeToEntityId(t.route));
			}

			if (result) {
				if (result.tab.route !== effectiveRoute) {
					this.updateTab(result.tab.id, { route: effectiveRoute });
				}
				this.setActiveTab(result.tab.id);
				return result.tab.id;
			}
			// Not on screen: open it here, don't add a tab.
		}

		return this.openHere(route, { label: options?.label, paneId: options?.paneId });
	}

	/**
	 * Open a route on a surface: in the main view it is a new item, and Back
	 * returns; in the side pane the tab in front navigates in place.
	 */
	openHere(route: string, options?: {
		label?: string;
		paneId?: 'left' | 'right';
		preferEmptyPane?: boolean;
	}): string {
		return this.wantsSide(options?.paneId)
			? this.openSideHere(route, options?.label)
			: this.openMain(route, options?.label);
	}

	/** The new chat on a surface that has no message yet, if there is one. */
	emptyChatIn(paneId?: 'left' | 'right'): Tab | undefined {
		if (this.wantsSide(paneId)) {
			return this.sideSet.tabs.find((t) => isNewChatRoute(t.route));
		}
		const main = this.main;
		return main && isNewChatRoute(main.route) ? main : undefined;
	}

	/**
	 * Start a new chat on a surface (the header's ✎, the side strip's +, ⌘N
	 * and the Home panel's New chat): a new main item, or a new tab in the
	 * side pane. An empty new chat already there is reused rather than
	 * doubled.
	 */
	newChat(paneId?: 'left' | 'right'): string {
		const empty = this.emptyChatIn(paneId);
		if (empty) {
			this.setActiveTab(empty.id);
			return empty.id;
		}
		const { effectiveRoute, fields } = this.identityFromRoute('/', 'New chat');
		if (this.singleWindow) return this.openMain('/', 'New chat');
		if (this.wantsSide(paneId)) {
			return this.addSide({ ...fields, route: effectiveRoute }, { adjacent: true });
		}
		return this.pushMain(makeTab({ ...fields, route: effectiveRoute }));
	}

	/**
	 * Move a surface to a route: a new main item, or the side tab in front in
	 * place. A view moving within itself does this, like the day page stepping
	 * to the next day, which in the main view is the next item with its own
	 * side set.
	 */
	navigate(route: string, options?: {
		label?: string;
		paneId?: 'left' | 'right';
		preferEmptyPane?: boolean;
	}): string {
		return this.openHere(route, options);
	}

	/** Back on a surface: the side tab's own history, or the window's Back. */
	goBack(paneId?: string): void {
		if (this.wantsSide(paneId)) {
			const tab = this.sideTab;
			if (tab) this.applyHistoryIndex(tab.id, tab.historyIndex - 1);
			return;
		}
		const main = this.main;
		if (main && main.historyIndex > 0) this.applyHistoryIndex(main.id, main.historyIndex - 1);
		else this.showIndex(this.index - 1);
	}

	/** Forward on a surface: the side tab's own history, or the window's Forward. */
	goForward(paneId?: string): void {
		if (this.wantsSide(paneId)) {
			const tab = this.sideTab;
			if (tab) this.applyHistoryIndex(tab.id, tab.historyIndex + 1);
			return;
		}
		const main = this.main;
		if (main && main.historyIndex < main.history.length - 1) this.applyHistoryIndex(main.id, main.historyIndex + 1);
		else this.showIndex(this.index + 1);
	}

	canGoBack(paneId?: string): boolean {
		if (this.wantsSide(paneId)) {
			const tab = this.sideTab;
			return !!tab && tab.historyIndex > 0;
		}
		const main = this.main;
		return !!main && (main.historyIndex > 0 || this.index > 0);
	}

	canGoForward(paneId?: string): boolean {
		if (this.wantsSide(paneId)) {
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

	openEntityTab(entityId: string, name?: string): string {
		const route = getRouteFromEntityId(entityId);
		return this.openTabFromRoute(route, { label: name || entityId });
	}

	openOrFocusChat(chatId: string, label?: string): void {
		const entityId = chatId.startsWith('chat_') ? chatId : `chat_${chatId}`;
		this.openTabFromRoute(`/chat/${entityId}`, { label: label || 'Chat', focusExisting: true });
	}

	// ============================================================================
	// Closing
	// ============================================================================

	/** Remember a side tab being closed. An empty new chat has nothing to come back to. */
	private rememberClosed(tab: Tab, key: string, index: number): void {
		if (isNewChatRoute(tab.route)) return;
		this.closedTabs.push({ tab: $state.snapshot(tab), key, index });
		if (this.closedTabs.length > CLOSED_TABS_CAP) this.closedTabs.shift();
	}

	/**
	 * Bring back the side tab closed last under the main item (⌘⇧T), where it
	 * was and with its history. One already open again is switched to rather
	 * than doubled.
	 */
	reopenClosedTab(): string | null {
		const key = this.mainKey;
		if (!key || this.singleWindow) return null;
		let at = -1;
		for (let i = this.closedTabs.length - 1; i >= 0; i--) {
			if (this.closedTabs[i].key === key) {
				at = i;
				break;
			}
		}
		if (at === -1) return null;
		const [entry] = this.closedTabs.splice(at, 1);
		const open = this.sideTabs.find((t) => t.route === entry.tab.route);
		if (open) {
			this.showSide(open.id, true);
			return open.id;
		}
		const set = this.setFor(key);
		const tab: Tab = { ...entry.tab, id: crypto.randomUUID() };
		const tabs = [...set.tabs];
		tabs.splice(Math.min(entry.index, tabs.length), 0, tab);
		set.tabs = tabs;
		this.showSide(tab.id, true);
		return tab.id;
	}

	/**
	 * Whether closing a tab changes anything. The window always shows a main
	 * item, and closing its last one opens a new chat, so the last one, when
	 * it is already an empty new chat, has nothing to close to.
	 */
	canClose(tabId: string): boolean {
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

		if (!this.isSplit) this.focus = 'main';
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
		if (!stack.some((t) => setKeyOf(t) === key)) delete this.sides[key];
		if (wasFront) this.arrive(false);
		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	/** Close side tabs of one set, remembering them for ⌘⇧T. */
	private closeSideTabs(key: string, close: (tab: Tab, index: number) => boolean): void {
		const set = this.sides[key];
		if (!set) return;
		set.tabs.forEach((t, i) => close(t, i) && this.rememberClosed(t, key, i));
		const tabs = set.tabs.filter((t, i) => !close(t, i));
		if (!tabs.some((t) => t.id === set.activeTabId) && set.activeTabId !== this.browser?.id) {
			set.activeTabId = tabs[tabs.length - 1]?.id ?? null;
		}
		set.tabs = tabs;
		this.tidySet(key);
		if (!this.isSplit) this.focus = 'main';
		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	closeOtherTabs(tabId: string, _paneId?: string): void {
		const at = this.locate(tabId);
		const key = at?.kind === 'side' ? at.key : this.mainKey;
		if (!key) return;
		this.closeSideTabs(key, (t) => t.id !== tabId);
	}

	closeTabsToRight(tabId: string, _paneId?: string): void {
		const at = this.locate(tabId);
		if (at?.kind !== 'side') return;
		const index = at.set.tabs.findIndex((t) => t.id === tabId);
		this.closeSideTabs(at.key, (_, i) => i > index);
	}

	closeTabsToLeft(tabId: string, _paneId?: string): void {
		const at = this.locate(tabId);
		if (at?.kind !== 'side') return;
		const index = at.set.tabs.findIndex((t) => t.id === tabId);
		if (index <= 0) return;
		this.closeSideTabs(at.key, (_, i) => i < index);
	}

	closeAllTabs(): void {
		this.resetState();
		localStorage.removeItem(this.getTabStorageKey());
	}

	/**
	 * Close every tab that shows a route, wherever it is, and drop the side
	 * set of an item on it. Used when deleting an entity.
	 */
	closeTabsByRoute(route: string): void {
		for (const tab of this.getAllTabs().filter((t) => t.route === route)) {
			this.closeTab(tab.id, { forget: true });
		}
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
	setActiveTab(tabId: string): void {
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

	setActiveTabInPane(tabId: string, _paneId: 'left' | 'right'): void {
		this.setActiveTab(tabId);
	}

	updateTab(tabId: string, updates: Partial<Omit<Tab, 'id' | 'createdAt'>>): void {
		const current = this.getTab(tabId);
		if (!current) return;
		// Views report their label and icon on every change (a page's title as
		// you type it); one that matches what the tab has already changes
		// nothing, and must not rebuild the shell.
		if (Object.entries(updates).every(([k, v]) => current[k as keyof Tab] === v)) return;

		const routeChanged = updates.route !== undefined;
		const isMainItem = this.stack.some((t) => t.id === tabId);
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

	/** Move a tab within the side pane's strip, by its place among the item's own tabs. */
	reorderTabs(fromIndex: number, toIndex: number, _paneId?: string): void {
		const key = this.mainKey;
		const set = key ? this.sides[key] : undefined;
		if (!set) return;
		if (fromIndex === toIndex) return;
		if (fromIndex < 0 || fromIndex >= set.tabs.length) return;
		if (toIndex < 0 || toIndex >= set.tabs.length) return;
		const tabs = [...set.tabs];
		const [moved] = tabs.splice(fromIndex, 1);
		tabs.splice(toIndex, 0, moved);
		set.tabs = tabs;
		this.persistTabState();
	}

	reorderTabsInPane(fromIndex: number, toIndex: number, paneId: 'left' | 'right'): void {
		this.reorderTabs(fromIndex, toIndex, paneId);
	}

	/**
	 * Set the side strip's order from an array of tab ids, as dndzone gives
	 * it. The browser stays first.
	 */
	setTabOrder(tabIds: string[], _paneId?: string): void {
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
	findTab(predicate: (tab: Tab) => boolean): { tab: Tab; paneId: string } | undefined {
		return this.onScreen().find(({ tab }) => predicate(tab));
	}

	/** 'left' for a main item, 'right' for a side tab or the browser. */
	findTabPane(tabId: string): 'left' | 'right' | null {
		const at = this.locate(tabId);
		if (!at) return null;
		return at.kind === 'main' ? 'left' : 'right';
	}

	/** Every tab the shell holds: the main items, every side set and the browser. */
	getAllTabs(): Tab[] {
		const all = [...this.stack];
		for (const set of Object.values(this.sides)) all.push(...set.tabs);
		if (this.browser) all.push(this.browser);
		return all;
	}

	getActiveTabsForSidebar(): Tab[] {
		return this.shownTabs;
	}

	// ============================================================================
	// The side pane
	// ============================================================================

	/** Open the side pane on the main item's set. */
	enableSplit(): void {
		// The phone shell shows a single view and has no side pane.
		if (this.singleWindow) return;
		const key = this.mainKey;
		if (!key) return;
		this.setFor(key).open = true;
		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	/** Close the side pane. Its tabs stay in the item's set. */
	disableSplit(): void {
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
	 * new chat there, as the strip's + does, so the pane never opens empty.
	 */
	toggleSidePane(): void {
		if (this.singleWindow || !this.main) return;
		if (this.isSplit) this.disableSplit();
		else if (this.sideTabs.length > 0) this.enableSplit();
		else this.newChat('right');
	}

	/** Focus a surface: 'left' the main view, 'right' the side pane. */
	setActivePane(paneId: 'left' | 'right'): void {
		const focus: Surface = paneId === 'right' && this.isSplit ? 'side' : 'main';
		if (this.focus === focus) return;
		this.focus = focus;
		this.persistTabState();
	}

	/** The Nth tab on screen (1-based): the main item, then the side pane's strip. */
	activateTabByOrdinal(n: number): void {
		const tab = [this.main, ...(this.isSplit ? this.sideTabs : [])][n - 1];
		if (tab) this.setActiveTab(tab.id);
	}

	/**
	 * Step through the side pane's tabs, wrapping at both ends. No-ops while
	 * the pane is closed or holds fewer than two.
	 */
	cycleTab(direction: 1 | -1): void {
		if (!this.isSplit) return;
		const tabs = this.sideTabs;
		if (tabs.length < 2) return;
		const current = tabs.findIndex((t) => t.id === this.sideTab?.id);
		if (current === -1) return;
		const next = (current + direction + tabs.length) % tabs.length;
		this.setActiveTab(tabs[next].id);
	}

	/**
	 * ⌘-click (Ctrl elsewhere) and "Open in new tab": open beside, or the tab
	 * already showing it, so nothing opens twice.
	 */
	openInNewTab(route: string, label?: string): string {
		if (this.singleWindow) return this.openTabFromRoute(route, { label });
		const { effectiveRoute } = this.identityFromRoute(route);
		if (this.main?.route === effectiveRoute) {
			this.focus = 'main';
			return this.main.id;
		}
		return this.openRouteBeside(route, label);
	}

	/**
	 * Open a route in the side pane, beside the main item: a new tab in the
	 * item's set, unless the set already has it. Focus stays where it was, so
	 * the chat you clicked in keeps the keyboard.
	 */
	openRouteBeside(route: string, label?: string): string {
		// Nothing is beside anything on a phone — "open" is just open.
		if (this.singleWindow) return this.openTabFromRoute(route, { label });

		const { effectiveRoute, fields } = this.identityFromRoute(route, label);
		const there = this.sideTabs.find((t) => t.route === effectiveRoute);
		if (there) {
			this.showSide(there.id);
			return there.id;
		}
		return this.addSide({ ...fields, route: effectiveRoute }, { adjacent: true });
	}

	/**
	 * Open a route the app produced on the user's behalf — a page the
	 * assistant just created or edited, the interview's narrative document,
	 * the "Open" button on a result card. It joins the side set of the chat
	 * it came from (`from`, the chat's tab id or route), which may not be the
	 * main item when a chat replies in the background, and that pane opens
	 * by itself to show it. With no `from` it joins the main item's set.
	 */
	openRouteInSplitOrActive(route: string, label?: string, from?: string): string {
		// Not a visit: the app opened this, the owner did not walk to it.
		this.programmaticOpen = true;
		try {
			if (this.singleWindow) return this.openTabFromRoute(route, { label });
			const key = from ? this.keyFrom(from) : this.mainKey;
			if (!key) return this.openRouteBeside(route, label);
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

	openTabInPane(input: TabInput, paneId: 'left' | 'right'): string {
		return this.openTab(input, paneId);
	}

	closeTabInPane(tabId: string, _paneId: 'left' | 'right'): void {
		this.closeTab(tabId);
	}

	/** "Open here": a side tab becomes the main item. */
	moveTabAcross(tabId: string): void {
		this.moveTabToPane(tabId, 'left');
	}

	/**
	 * Move a side tab to the main view, as its new item: the menu's Open here,
	 * or a side tab dropped on the main view. The tab keeps its id, so its
	 * view slides across instead of loading again. The browser stays beside.
	 */
	moveTabToPane(tabId: string, targetPaneId: 'left' | 'right'): void {
		if (targetPaneId !== 'left') return;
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

	/** Size the side pane, in px. SplitContainer keeps it inside the window. */
	setPaneWidth(sidePx: number): void {
		const width = Math.max(SIDE_PANE_MIN_PX, Math.round(sidePx));
		if (width === this.sideWidth) return;
		this.sideWidth = width;
		this.persistTabState();
	}

	/**
	 * Open a tab beside the main item, or bring it to the front if it is on
	 * screen. For the "click something, see its detail beside the list"
	 * pattern. Returns the tab id (new or existing).
	 */
	openAside(input: TabInput): string {
		const existing = this.findTab((t) => t.route === input.route);
		if (existing) {
			this.setActiveTab(existing.tab.id);
			return existing.tab.id;
		}

		// No side pane on the phone shell — "beside" degrades to opening it here.
		if (this.singleWindow) {
			return this.openTab(input, 'left');
		}

		return this.addSide(input, { adjacent: true });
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
