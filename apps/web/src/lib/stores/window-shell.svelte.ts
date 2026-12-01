/**
 * Window Shell Store
 *
 * The tab/window/navigation shell. SINGLE source of truth for panes, splits,
 * tabs and URL sync.
 *
 * Architecture: Always-Panes Model
 * - Every tab lives in a pane
 * - Single-pane mode = panes.length === 1
 * - This eliminates 30+ conditional checks for split mode
 *
 * Features:
 * - Tabs (with full split-screen support)
 */

import { gettingStarted } from '$lib/stores/gettingStarted.svelte';
import {
	type Tab,
	type TabType,
	type PaneState,
	entityIdToRoute,
	routeToEntityId
} from '$lib/tabs/types';
import { parseRoute, tabRegistry } from '$lib/tabs/registry';
import { visits } from '$lib/stores/visits.svelte';
import { pushState, replaceState } from '$app/navigation';
import { mobileLayout } from '$lib/stores/mobileLayout.svelte';

// Re-export types for convenience
export type { Tab, TabType, PaneState };
export { parseRoute };


// ============================================================================
// Types
// ============================================================================

// Split state for backwards compatibility
export interface SplitState {
	enabled: boolean;
	panes: [PaneState, PaneState] | null;
	activePaneId: 'left' | 'right';
}

export interface TabState {
	tabs: Tab[];
	activeTabId: string | null;
	split: SplitState;
}

// ============================================================================
// Entity Type Utilities
// ============================================================================

/**
 * Build a route from an entity ID using namespace-based URLs
 */
export function getRouteFromEntityId(entityId: string): string {
	return entityIdToRoute(entityId);
}

// ============================================================================
// Store Class
// ============================================================================

const TAB_STORAGE_KEY_PREFIX = 'virtues-window-tabs';
// The phone shell keeps its own state, under a key that deliberately does NOT
// start with the prefix above (the per-space migration sweeps that prefix). One
// window's worth of state and many windows' worth are not the same shape, and a
// desktop browser dragged below the mobile breakpoint must not overwrite the
// tabs the user had open at full width.
const MOBILE_STORAGE_KEY = 'virtues-window-mobile';
const TAB_STORAGE_VERSION = 10; // Per-tab navigation history (browser model)
/** How long after the last change the tabs are saved (`persistTabState`). */
const TAB_SAVE_DELAY_MS = 250;
const HISTORY_CAP = 50; // Max routes kept in a single tab's history stack

/**
 * The gap between the two panes in split view, where the painting shows
 * between two cards. SplitContainer lays the panes
 * out with it and the window header lines their tab strips up with it.
 */
export const SPLIT_GUTTER_PX = 10;

// Input shape for tab creation — history/historyIndex are seeded internally.
type TabInput = Omit<Tab, 'id' | 'createdAt' | 'history' | 'historyIndex'>;
const WORKSPACE_STORAGE_KEY = 'virtues-active-workspace'; // Legacy — only used by migration cleanup

class WindowShellStore {
	// ============================================================================
	// Shell scope key (single workspace — always space_system)
	// ============================================================================
	activeShellId = $state<string>('space_system');

	// ============================================================================
	// Tab State - Always Panes Model
	// ============================================================================
	// Every tab lives in a pane. Single-pane mode = panes.length === 1.

	panes = $state<PaneState[]>([
		{ id: 'left', tabs: [], activeTabId: null, width: 100 }
	]);
	activePaneId = $state<string>('left');

	/** True while the seam between the panes is held. The header's strips
	 *  then follow the pointer instead of easing after it. */
	paneResizing = $state(false);

	// Derived - computed, not stored
	get isSplit(): boolean {
		return this.panes.length > 1;
	}

	/**
	 * Single-window mode: the phone shell shows ONE view and mounts nothing
	 * else. Panes and tabs both collapse to that one window, and everything
	 * that would have opened a second one navigates it in place instead — its
	 * history stack is the only back button the phone has.
	 */
	private get singleWindow(): boolean {
		return mobileLayout.isMobile;
	}

	get activePane(): PaneState | undefined {
		return this.panes.find(p => p.id === this.activePaneId);
	}

	get activeTab(): Tab | undefined {
		const pane = this.activePane;
		return pane?.tabs.find(t => t.id === pane.activeTabId);
	}

	// Backwards compatibility getters (read-only, for components not yet migrated)
	get tabs(): Tab[] {
		return this.panes[0]?.tabs ?? [];
	}

	get activeTabId(): string | null {
		return this.panes[0]?.activeTabId ?? null;
	}

	get split(): SplitState {
		if (this.panes.length > 1) {
			return {
				enabled: true,
				panes: [this.panes[0], this.panes[1]] as [PaneState, PaneState],
				activePaneId: this.activePaneId as 'left' | 'right'
			};
		}
		return { enabled: false, panes: null, activePaneId: 'left' };
	}

	get leftPane(): PaneState | null {
		return this.panes[0] || null;
	}

	get rightPane(): PaneState | null {
		return this.panes[1] || null;
	}

	// ============================================================================
	// Other State
	// ============================================================================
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
	 * Tabs you closed, newest last, for ⌘⇧T. Each keeps its history, so a
	 * reopened tab's Back still works. Not kept across reloads.
	 */
	private closedTabs: { tab: Tab; paneId: string; index: number }[] = [];

	// ============================================================================
	// Shell scope getters
	// ============================================================================
	// Single-workspace model: the shell is always scoped to space_system.
	get isSystemSpace(): boolean {
		return this.activeShellId === 'space_system';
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
	 * Fold whatever was restored down to one pane holding one tab.
	 *
	 * The phone shell mounts only the active view, so a second tab would be both
	 * unreachable (there is no tab strip to reach it with) and expensive — it
	 * would keep its sockets, Yjs document and polling alive off-screen. Runs on
	 * every phone boot, so state written before this mode existed, or by a
	 * desktop browser dragged below the breakpoint, still lands on one window.
	 */
	collapseToSingleWindow(): void {
		const pane = this.activePane ?? this.panes[0];
		const keep = pane?.tabs.find(t => t.id === pane.activeTabId) ?? pane?.tabs[0] ?? null;

		this.activePaneId = 'left';
		this.panes = [{
			id: 'left',
			tabs: keep ? [keep] : [],
			activeTabId: keep?.id ?? null,
			width: 100
		}];

		if (keep) {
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

	private buildUrlFromState(): string {
		const leftPane = this.panes[0];
		const rightPane = this.panes[1];

		const leftTab = leftPane?.tabs.find(t => t.id === leftPane.activeTabId);
		if (!leftTab?.route) return '/';

		if (rightPane) {
			const rightTab = rightPane.tabs.find(t => t.id === rightPane.activeTabId);
			if (rightTab?.route) {
				const url = new URL(leftTab.route, window.location.origin);
				url.searchParams.set('right', rightTab.route);
				return url.pathname + url.search;
			}
		}

		return leftTab.route;
	}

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

	handleDeepLink(path: string, rightRoute: string | null): void {
		this._skipUrlSync = true;

		try {
			const namesLeft = !!path && path !== '/';

			// An address without ?right= names one pane, as Back from "Open
			// beside" does. Fold the split first, with the left pane's tab in
			// front, so the tab you see is the one the address names. Folded
			// after, the right pane's tab stayed in front under the left's URL.
			if (!rightRoute && this.isSplit) {
				if (namesLeft) this.activePaneId = 'left';
				this.disableSplit();
			}

			if (namesLeft) {
				// Walk per-tab history when the URL is an adjacent entry (OS back/forward
				// mirrors the in-app buttons); otherwise focus-existing / restore.
				this.reconcilePaneToRoute('left', path);
			}

			if (rightRoute && mobileLayout.isMobile) {
				// No split, and no second window, on the phone — a ?right= deep
				// link lands in the one window, with the left-hand route behind
				// it in history where back can reach it.
				this.openTabFromRoute(rightRoute, { focusExisting: true });
			} else if (rightRoute) {
				if (!this.isSplit) {
					this.enableSplit();
					// Forward after that Back: the tab that was beside now sits in
					// the one pane. It moves back to the right, where finding it
					// would otherwise light it up on the left and leave the right
					// pane empty.
					const { effectiveRoute } = this.identityFromRoute(rightRoute);
					const left = this.panes[0];
					const beside = left.tabs.find((t) => t.route === effectiveRoute && t.id !== left.activeTabId);
					if (beside) this.moveTabToPane(beside.id, 'right');
				}
				this.reconcilePaneToRoute('right', rightRoute);
			}
		} finally {
			this._skipUrlSync = false;
		}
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

		this.handleDeepLink(routeWithParams, rightRoute);
	};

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
	// Tab Persistence
	// ============================================================================

	private getTabStorageKey(): string {
		// Single global key — multi-space carousel removed. The phone shell keeps
		// its one window separately (see MOBILE_STORAGE_KEY).
		return this.singleWindow ? MOBILE_STORAGE_KEY : TAB_STORAGE_KEY_PREFIX;
	}

	/**
	 * Save the windows' tabs, a moment after the last change. Serializing
	 * every pane and each tab's history walks the whole state and writes
	 * localStorage synchronously, and it ran inside every tab switch's click.
	 * Leaving the page (a reload, a quit) saves at once.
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
		const data = {
			version: TAB_STORAGE_VERSION,
			panes: $state.snapshot(this.panes),
			activePaneId: this.activePaneId,
		};

		try {
			localStorage.setItem(this.getTabStorageKey(), JSON.stringify(data));
		} catch (e) {
			console.warn('[WindowShellStore] Failed to persist tab state:', e);
		}
	}

	private restoreTabState(): void {
		if (typeof window === 'undefined') return;

		const storageKey = this.getTabStorageKey();

		try {
			// One-time migration: if the global key doesn't exist but a per-space
			// key does, adopt the most recent one and clean up the rest. Desktop
			// only — the per-space keys were never a phone shape.
			if (!this.singleWindow && !localStorage.getItem(storageKey)) {
				this.migratePerSpaceTabKeys(storageKey);
			}

			const stored = localStorage.getItem(storageKey);
			if (stored) {
				const data = JSON.parse(stored);

				// v9 (no per-tab history) and v10 both migrate forward: dedup tab ids
				// and seed each tab with a history stack. Only older formats clean-slate.
				if (data.version >= 9 && Array.isArray(data.panes)) {
					const migratedPanes = data.panes.map((pane: PaneState) => {
						const seenIds = new Set<string>();
						const uniqueTabs = pane.tabs
							// A tab whose view no longer exists restores as nothing
							// rather than as "Unknown View".
							.filter((tab: Tab) => tab.type in tabRegistry)
							.filter((tab: Tab) => {
								if (seenIds.has(tab.id)) {
									console.warn(`[WindowShellStore] Removing duplicate tab: ${tab.id}`);
									return false;
								}
								seenIds.add(tab.id);
								return true;
							})
							.map((tab: Tab) => this.ensureHistory(tab));
						const activeTabId = uniqueTabs.some((t: Tab) => t.id === pane.activeTabId)
							? pane.activeTabId
							: (uniqueTabs[0]?.id ?? null);
						return { ...pane, tabs: uniqueTabs, activeTabId };
					});

					// A split saved with one side empty (the old split button made
					// exactly that) restores whole: an empty pane has no pill.
					const filled = migratedPanes.filter((p: PaneState) => p.tabs.length > 0);
					if (migratedPanes.length > 1 && filled.length === 1) {
						this.panes = [{ ...filled[0], id: 'left', width: 100 }];
						this.activePaneId = 'left';
						return;
					}

					this.panes = migratedPanes;
					this.activePaneId = data.activePaneId || 'left';
					if (migratedPanes.every((p: PaneState) => p.tabs.length === 0)) this.openDefaultTab();
					return;
				}

				// Older versions - clear and start fresh (clean slate approach)
				localStorage.removeItem(storageKey);
			}
		} catch (e) {
			console.warn('[WindowShellStore] Failed to restore tab state:', e);
		}

		// Default: single pane with no tabs
		this.panes = [{ id: 'left', tabs: [], activeTabId: null, width: 100 }];
		this.activePaneId = 'left';
		this.openDefaultTab();
	}

	private openDefaultTab(): void {
		// Fresh sessions land on a new chat: home and chat are one place.
		this.openTab({ type: 'chat', label: 'New chat', route: '/', icon: 'atlas:chats' });
	}

	/**
	 * One-time migration: adopt the most recent per-space tab key and
	 * clean up all old per-space keys. Only runs once (when the global
	 * key doesn't exist yet).
	 */
	private migratePerSpaceTabKeys(globalKey: string): void {
		const prefix = `${TAB_STORAGE_KEY_PREFIX}-`;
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
	// Pane Helpers (internal)
	// ============================================================================

	private updatePane(paneId: string, updater: (pane: PaneState) => PaneState): void {
		this.panes = this.panes.map(p => p.id === paneId ? updater(p) : p);
	}

	private findPaneForTab(tabId: string): PaneState | undefined {
		return this.panes.find(p => p.tabs.some(t => t.id === tabId));
	}

	// ============================================================================
	// Tab CRUD - Unified Implementation
	// ============================================================================

	/**
	 * Add a tab to a pane, at the end of the strip, or right after the tab you
	 * were on with `adjacent` (a ⌘-click opens next to where you clicked).
	 */
	openTab(input: TabInput, paneId?: string, options?: { adjacent?: boolean }): string {
		// One window on the phone. Every caller that means "open this somewhere"
		// — a new tab, a tab beside, a forced-new chat — means "show this" here,
		// and showing it is a navigation of the window already open. Replacing
		// the tab instead would throw away the history stack that back walks.
		if (this.singleWindow) {
			const pane = this.panes[0];
			const active = pane?.tabs.find(t => t.id === pane.activeTabId);
			if (active) return this.navigate(input.route, { label: input.label });
		}

		const id = crypto.randomUUID();
		// Seed the history stack with the tab's opening route.
		const tab: Tab = {
			...input,
			id,
			history: [input.route],
			historyIndex: 0,
			createdAt: Date.now()
		};
		const targetPaneId = this.singleWindow ? 'left' : (paneId ?? this.activePaneId);

		this.updatePane(targetPaneId, pane => {
			if (!options?.adjacent) return { ...pane, tabs: [...pane.tabs, tab], activeTabId: id };
			const at = pane.tabs.findIndex(t => t.id === pane.activeTabId);
			const tabs = [...pane.tabs];
			tabs.splice(at === -1 ? tabs.length : at + 1, 0, tab);
			return { ...pane, tabs, activeTabId: id };
		});

		this.activePaneId = targetPaneId;
		this.persistTabState();
		this.syncActiveToUrl(true);
		return id;
	}

	/**
	 * Route → tab dispatcher. Behavior depends on options:
	 * - default          → open it in the current tab (`openHere`), as a link does
	 * - forceNew: true   → always create a new tab (`adjacent` puts it next to
	 *                      the current one, as a ⌘-click does)
	 * - focusExisting    → focus an already-open matching tab, else open it here
	 *
	 * Every door (the sidebar, search, a link in a page) changes the tab you
	 * are on, so clicking through things never adds tabs, and Back returns.
	 * A new tab is always asked for: ⌘-click, "Open in new tab", the strip's
	 * +, New chat. `focusExisting` must never fall through to *create*: a
	 * fresh chat lives at `/` until its first message, so a create-on-miss
	 * dedupe opened another window on every press of New chat, and a week
	 * produced ninety-nine tabs.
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
			return this.createTabFromRoute(route, options);
		}

		if (options?.focusExisting) {
			const parsed = parseRoute(route);
			const effectiveRoute = parsed.normalizedRoute || route;

			let result: { tab: Tab; paneId: string } | undefined;
			if (parsed.entityId) {
				result = this.findTab((t) => t.route === effectiveRoute);
			} else if (parsed.virtuesPage) {
				result = this.findTab((t) => t.type === 'virtues' && t.virtuesPage === parsed.virtuesPage);
			} else if (parsed.storagePath) {
				result = this.findTab((t) => t.type === 'drive' && t.storagePath === parsed.storagePath);
			} else {
				result = this.findTab((t) => t.type === parsed.type && !t.virtuesPage && !t.storagePath && !routeToEntityId(t.route));
			}

			if (result) {
				if (result.tab.route !== effectiveRoute) {
					this.updateTab(result.tab.id, { route: effectiveRoute });
				}
				this.setActiveTab(result.tab.id);
				return result.tab.id;
			}
			// Not open anywhere: open it here, don't add a tab.
		}

		return this.openHere(route, {
			label: options?.label,
			paneId: options?.paneId,
			preferEmptyPane: options?.preferEmptyPane
		});
	}

	/**
	 * Open a route in the pane's current tab: it navigates in place, and Back
	 * returns. A pane with no tab gets one.
	 */
	openHere(route: string, options?: {
		label?: string;
		paneId?: 'left' | 'right';
		preferEmptyPane?: boolean;
	}): string {
		if (this.singleWindow) return this.navigate(route, { label: options?.label });

		const targetPaneId = this.pickPane(options?.paneId, options?.preferEmptyPane);
		const pane = this.panes.find(p => p.id === targetPaneId);
		const active = pane?.tabs.find(t => t.id === pane.activeTabId);
		if (!pane || !active) {
			return this.createTabFromRoute(route, { label: options?.label, paneId: targetPaneId as 'left' | 'right' });
		}

		const { effectiveRoute } = this.identityFromRoute(route);
		if (active.route === effectiveRoute) {
			this.setActiveTab(active.id);
			return active.id;
		}
		return this.navigate(route, { label: options?.label, paneId: targetPaneId as 'left' | 'right' });
	}

	/** Which pane an open lands in: the one asked for, else an empty one when
	 *  asked to prefer it, else the focused one. */
	private pickPane(paneId?: 'left' | 'right', preferEmptyPane?: boolean): string {
		if (this.singleWindow) return 'left';
		if (preferEmptyPane && this.isSplit) {
			if (this.panes[0].tabs.length === 0) return 'left';
			if (this.panes[1]?.tabs.length === 0) return 'right';
		}
		return paneId ?? this.activePaneId;
	}

	/** The new chat in a pane that has no message yet, if there is one. */
	emptyChatIn(paneId?: 'left' | 'right'): Tab | undefined {
		const pane = this.panes.find(p => p.id === (paneId ?? this.activePaneId));
		return pane?.tabs.find(t => this.isNewChatRoute(t.route));
	}

	/**
	 * Start a new chat in a pane (the header's ✎, the strip's +, ⌘N and the Home
	 * panel's New chat). It gets a new tab next to the one you were on, since
	 * asking for something new means you meant to come back to that one. An
	 * empty new chat already in the pane is reused rather than doubled.
	 */
	newChat(paneId?: 'left' | 'right'): string {
		const targetPaneId = paneId ?? this.activePaneId;
		const empty = this.emptyChatIn(targetPaneId as 'left' | 'right');
		if (empty) {
			this.setActiveTab(empty.id);
			return empty.id;
		}
		return this.createTabFromRoute('/', { label: 'New chat', paneId: targetPaneId as 'left' | 'right', adjacent: true });
	}

	private isNewChatRoute(route: string): boolean {
		return route === '/' || route === '/chat';
	}

	/**
	 * Navigate the active tab of the target pane IN PLACE — swap its content and
	 * push onto its history stack (browser model). Opening a link is this,
	 * through `openHere`; so is a view moving within itself, like the day
	 * page stepping to the next day. Falls back to creating a tab when the target
	 * pane has no active tab (e.g. an empty split pane).
	 */
	navigate(route: string, options?: {
		label?: string;
		paneId?: 'left' | 'right';
		preferEmptyPane?: boolean;
	}): string {
		const { effectiveRoute, fields } = this.identityFromRoute(route, options?.label);

		const targetPaneId = this.pickPane(options?.paneId, options?.preferEmptyPane);

		const pane = this.panes.find(p => p.id === targetPaneId);
		const activeTab = pane?.tabs.find(t => t.id === pane.activeTabId);

		// No tab to navigate — create one instead.
		if (!pane || !activeTab) {
			return this.createTabFromRoute(route, { label: options?.label, paneId: options?.paneId, preferEmptyPane: options?.preferEmptyPane });
		}

		// Truncate any forward history, push the new route, cap depth.
		const base = activeTab.history.slice(0, activeTab.historyIndex + 1);
		base.push(effectiveRoute);
		const { history, index } = this.capHistory(base, base.length - 1);

		this.updatePane(targetPaneId, p => ({
			...p,
			tabs: p.tabs.map(t => t.id === activeTab.id ? {
				...t,
				...fields,
				route: effectiveRoute,
				history,
				historyIndex: index,
				scrollPosition: 0
			} : t)
		}));

		this.activePaneId = targetPaneId;
		this.persistTabState();
		this.syncActiveToUrl(true);
		return activeTab.id;
	}

	/** Move the active tab of a pane back one step in its history. */
	goBack(paneId?: string): void {
		const targetPaneId = paneId ?? this.activePaneId;
		const pane = this.panes.find(p => p.id === targetPaneId);
		const tab = pane?.tabs.find(t => t.id === pane.activeTabId);
		if (!tab) return;
		this.applyHistoryIndex(targetPaneId, tab.id, tab.historyIndex - 1);
	}

	/** Move the active tab of a pane forward one step in its history. */
	goForward(paneId?: string): void {
		const targetPaneId = paneId ?? this.activePaneId;
		const pane = this.panes.find(p => p.id === targetPaneId);
		const tab = pane?.tabs.find(t => t.id === pane.activeTabId);
		if (!tab) return;
		this.applyHistoryIndex(targetPaneId, tab.id, tab.historyIndex + 1);
	}

	canGoBack(paneId?: string): boolean {
		const targetPaneId = paneId ?? this.activePaneId;
		const pane = this.panes.find(p => p.id === targetPaneId);
		const tab = pane?.tabs.find(t => t.id === pane.activeTabId);
		return !!tab && tab.historyIndex > 0;
	}

	canGoForward(paneId?: string): boolean {
		const targetPaneId = paneId ?? this.activePaneId;
		const pane = this.panes.find(p => p.id === targetPaneId);
		const tab = pane?.tabs.find(t => t.id === pane.activeTabId);
		return !!tab && tab.historyIndex < tab.history.length - 1;
	}

	// ── History helpers ──────────────────────────────────────────────────────

	/** Parse a route into the identity fields a tab carries. */
	private identityFromRoute(route: string, label?: string): {
		effectiveRoute: string;
		fields: Pick<Tab, 'type' | 'label' | 'icon' | 'storagePath' | 'virtuesPage'>;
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

	/** Create a brand-new tab from a route (honors preferEmptyPane in split). */
	private createTabFromRoute(route: string, options?: {
		label?: string;
		preferEmptyPane?: boolean;
		paneId?: 'left' | 'right';
		adjacent?: boolean;
	}): string {
		const { effectiveRoute, fields } = this.identityFromRoute(route, options?.label);
		const targetPaneId = this.pickPane(options?.paneId, options?.preferEmptyPane);
		return this.openTab({ ...fields, route: effectiveRoute }, targetPaneId, { adjacent: options?.adjacent });
	}

	/** Move a specific tab to a history index, re-deriving its identity fields. */
	private applyHistoryIndex(paneId: string, tabId: string, newIndex: number): void {
		const pane = this.panes.find(p => p.id === paneId);
		const tab = pane?.tabs.find(t => t.id === tabId);
		if (!tab) return;
		if (newIndex < 0 || newIndex >= tab.history.length) return;

		const route = tab.history[newIndex];
		const { fields } = this.identityFromRoute(route);

		this.updatePane(paneId, p => ({
			...p,
			tabs: p.tabs.map(t => t.id === tabId ? {
				...t,
				...fields,
				route,
				historyIndex: newIndex,
				scrollPosition: 0
			} : t)
		}));

		this.persistTabState();
		this.syncActiveToUrl(true);
	}

	/**
	 * Reconcile a pane's active tab to a route arriving from the URL (popstate).
	 * If the route is an adjacent history entry, walk the index (so OS back/forward
	 * mirror the in-app buttons); otherwise focus-existing or create.
	 */
	private reconcilePaneToRoute(paneId: 'left' | 'right', route: string): void {
		const pane = this.panes.find(p => p.id === paneId);
		const tab = pane?.tabs.find(t => t.id === pane.activeTabId);
		if (pane && tab) {
			const parsed = parseRoute(route);
			const effectiveRoute = parsed.normalizedRoute || route;
			if (tab.route === effectiveRoute) return;
			if (tab.history[tab.historyIndex - 1] === effectiveRoute) {
				this.applyHistoryIndex(paneId, tab.id, tab.historyIndex - 1);
				return;
			}
			if (tab.history[tab.historyIndex + 1] === effectiveRoute) {
				this.applyHistoryIndex(paneId, tab.id, tab.historyIndex + 1);
				return;
			}
		}
		// Not adjacent (or no active tab) — restore by focusing/creating.
		this.openTabFromRoute(route, { focusExisting: true, paneId });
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

	/** How many closed tabs ⌘⇧T can bring back. */
	private static readonly CLOSED_TABS_CAP = 20;

	/** Remember a tab being closed. An empty new chat has nothing to come back to. */
	private rememberClosed(tab: Tab, paneId: string, index: number): void {
		if (this.isNewChatRoute(tab.route)) return;
		this.closedTabs.push({ tab, paneId, index });
		if (this.closedTabs.length > WindowShellStore.CLOSED_TABS_CAP) this.closedTabs.shift();
	}

	/**
	 * Bring back the tab closed last (⌘⇧T), where it was and with its history.
	 * One already open again is switched to rather than doubled.
	 */
	reopenClosedTab(): string | null {
		const entry = this.closedTabs.pop();
		if (!entry) return null;
		const open = this.findTab(t => t.route === entry.tab.route);
		if (open) {
			this.setActiveTab(open.tab.id);
			return open.tab.id;
		}
		const paneId = this.panes.some(p => p.id === entry.paneId) ? entry.paneId : this.activePaneId;
		const tab: Tab = { ...entry.tab, id: crypto.randomUUID() };
		this.updatePane(paneId, pane => {
			const tabs = [...pane.tabs];
			tabs.splice(Math.min(entry.index, tabs.length), 0, tab);
			return { ...pane, tabs, activeTabId: tab.id };
		});
		this.activePaneId = paneId;
		this.persistTabState();
		this.syncActiveToUrl(true);
		return tab.id;
	}

	/**
	 * Whether closing a tab changes anything. The window always holds a tab,
	 * and closing its last one opens a new chat, so the last tab, when it is
	 * already an empty new chat, has nothing to close to. It shows no ✕, and
	 * ⌘W leaves it be, instead of closing it and opening the same thing.
	 */
	canClose(tabId: string): boolean {
		const pane = this.findPaneForTab(tabId);
		if (!pane || this.isSplit || pane.tabs.length !== 1) return true;
		return !this.isNewChatRoute(pane.tabs[0].route);
	}

	/** Close a tab. `forget` leaves it out of ⌘⇧T, for a thing that was deleted. */
	closeTab(tabId: string, options?: { forget?: boolean }): void {
		const pane = this.findPaneForTab(tabId);
		if (!pane || !this.canClose(tabId)) return;

		const tabIndex = pane.tabs.findIndex(t => t.id === tabId);
		if (!options?.forget && tabIndex !== -1) this.rememberClosed(pane.tabs[tabIndex], pane.id, tabIndex);
		const newTabs = pane.tabs.filter(t => t.id !== tabId);

		// If this was the last tab in a split pane, collapse split
		if (newTabs.length === 0 && this.isSplit) {
			const otherPane = this.panes.find(p => p.id !== pane.id);
			if (otherPane) {
				this.panes = [{
					id: 'left',
					tabs: otherPane.tabs,
					activeTabId: otherPane.activeTabId,
					width: 100
				}];
				this.activePaneId = 'left';
				this.persistTabState();
				this.syncActiveToUrl(false);
				return;
			}
		}

		// If closing last tab in single pane, open default
		if (newTabs.length === 0 && !this.isSplit) {
			this.panes = [{ id: 'left', tabs: [], activeTabId: null, width: 100 }];
			this.openDefaultTab();
			return;
		}

		// Update active tab if needed
		let newActiveId = pane.activeTabId;
		if (newActiveId === tabId) {
			if (tabIndex === newTabs.length) {
				newActiveId = newTabs[tabIndex - 1]?.id || null;
			} else {
				newActiveId = newTabs[tabIndex]?.id || null;
			}
		}

		this.updatePane(pane.id, () => ({
			...pane,
			tabs: newTabs,
			activeTabId: newActiveId
		}));

		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	closeOtherTabs(tabId: string, paneId?: string): void {
		const targetPaneId = paneId ?? this.findPaneForTab(tabId)?.id;
		if (!targetPaneId) return;

		const pane = this.panes.find(p => p.id === targetPaneId);
		const tabToKeep = pane?.tabs.find(t => t.id === tabId);
		if (!tabToKeep) return;
		pane!.tabs.forEach((t, i) => t.id !== tabId && this.rememberClosed(t, targetPaneId, i));

		this.updatePane(targetPaneId, () => ({
			id: targetPaneId,
			tabs: [tabToKeep],
			activeTabId: tabId,
			width: pane?.width ?? 100
		}));

		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	closeTabsToRight(tabId: string, paneId?: string): void {
		const targetPaneId = paneId ?? this.findPaneForTab(tabId)?.id;
		if (!targetPaneId) return;

		const pane = this.panes.find(p => p.id === targetPaneId);
		if (!pane) return;

		const index = pane.tabs.findIndex(t => t.id === tabId);
		if (index === -1) return;

		const newTabs = pane.tabs.slice(0, index + 1);
		pane.tabs.slice(index + 1).forEach((t, i) => this.rememberClosed(t, targetPaneId, index + 1 + i));
		const newActiveId = newTabs.some(t => t.id === pane.activeTabId)
			? pane.activeTabId
			: newTabs[newTabs.length - 1]?.id || null;

		this.updatePane(targetPaneId, () => ({
			...pane,
			tabs: newTabs,
			activeTabId: newActiveId
		}));

		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	closeTabsToLeft(tabId: string, paneId?: string): void {
		const targetPaneId = paneId ?? this.findPaneForTab(tabId)?.id;
		if (!targetPaneId) return;

		const pane = this.panes.find(p => p.id === targetPaneId);
		if (!pane) return;

		const index = pane.tabs.findIndex(t => t.id === tabId);
		if (index <= 0) return;

		const newTabs = pane.tabs.slice(index);
		pane.tabs.slice(0, index).forEach((t, i) => this.rememberClosed(t, targetPaneId, i));
		const newActiveId = newTabs.some(t => t.id === pane.activeTabId)
			? pane.activeTabId
			: newTabs[0]?.id || null;

		this.updatePane(targetPaneId, () => ({
			...pane,
			tabs: newTabs,
			activeTabId: newActiveId
		}));

		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	closeAllTabs(): void {
		this.panes = [{ id: 'left', tabs: [], activeTabId: null, width: 100 }];
		this.activePaneId = 'left';
		localStorage.removeItem(this.getTabStorageKey());
	}

	/**
	 * Close all tabs that match a given route.
	 * Used when deleting an entity to close any open tabs for it.
	 */
	closeTabsByRoute(route: string): void {
		for (const pane of this.panes) {
			const tabsToClose = pane.tabs.filter(t => t.route === route);
			for (const tab of tabsToClose) {
				this.closeTab(tab.id, { forget: true });
			}
		}
	}

	/**
	 * Show a tab. Only the pane's `activeTabId` changes, in place: replacing
	 * the panes array made everything that reads it recompute on every switch
	 * (the slots, the tab strip, each toolbar), though only which tab shows
	 * had changed.
	 */
	setActiveTab(tabId: string): void {
		const pane = this.findPaneForTab(tabId);
		if (!pane) return;
		if (pane.activeTabId === tabId && this.activePaneId === pane.id) return;

		pane.activeTabId = tabId;
		this.activePaneId = pane.id;
		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	// Backwards compatibility alias
	setActiveTabInPane(tabId: string, paneId: 'left' | 'right'): void {
		const pane = this.panes.find(p => p.id === paneId);
		if (!pane?.tabs.some(t => t.id === tabId)) return;
		if (pane.activeTabId === tabId && this.activePaneId === paneId) return;

		pane.activeTabId = tabId;
		this.activePaneId = paneId;
		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	updateTab(tabId: string, updates: Partial<Omit<Tab, 'id' | 'createdAt'>>): void {
		const pane = this.findPaneForTab(tabId);
		if (!pane) return;
		// Views report their label and icon on every change (a page's title as
		// you type it); one that matches what the tab has already changes
		// nothing, and must not rebuild the panes.
		const current = pane.tabs.find(t => t.id === tabId);
		if (current && Object.entries(updates).every(([k, v]) => current[k as keyof Tab] === v)) return;

		// Check if route is changing (need to sync URL if so)
		const routeChanged = updates.route !== undefined;

		this.updatePane(pane.id, p => ({
			...p,
			tabs: p.tabs.map(t => {
				if (t.id !== tabId) return t;
				const next = { ...t, ...updates };
				// A route change here is an identity refinement of the SAME viewport
				// (e.g. new chat "/" → "/chat/chat_xyz"), not a navigation. Replace the
				// current history slot in place rather than pushing a new entry, so the
				// back button never lands on the pre-refinement route.
				if (routeChanged && updates.route) {
					const history = [...t.history];
					history[t.historyIndex] = updates.route;
					next.history = history;
				}
				return next;
			})
		}));

		this.persistTabState();

		// Sync URL if route changed (e.g., new chat "/" → "/chat/chat_xyz")
		if (routeChanged) {
			this.syncActiveToUrl(false);
		}
	}

	/**
	 * Point one tab at another route in place, re-resolving what kind of tab
	 * it is: the redirect for a route that moved to a different view (an old
	 * Settings route that is now Sources). It replaces the tab's current
	 * history slot, so Back skips the old route, and it acts on that tab
	 * whichever pane has focus.
	 */
	retarget(tabId: string, route: string, label?: string): void {
		const { effectiveRoute, fields } = this.identityFromRoute(route, label);
		this.updateTab(tabId, { ...fields, route: effectiveRoute });
	}

	/**
	 * Compact a tab to its icon, or expand it back. A compact tab (stored as
	 * `pinned`) sorts to the front of its pane.
	 */
	toggleCompact(tabId: string): void {
		const pane = this.findPaneForTab(tabId);
		if (!pane) return;

		const tab = pane.tabs.find(t => t.id === tabId);
		if (!tab) return;

		this.updatePane(pane.id, p => {
			const updatedTabs = p.tabs.map(t =>
				t.id === tabId ? { ...t, pinned: !t.pinned } : t
			);
			// Compact tabs first
			const sortedTabs = [...updatedTabs].sort((a, b) => {
				if (a.pinned && !b.pinned) return -1;
				if (!a.pinned && b.pinned) return 1;
				return 0;
			});
			return { ...p, tabs: sortedTabs };
		});

		this.persistTabState();
	}

	reorderTabs(fromIndex: number, toIndex: number, paneId?: string): void {
		const targetPaneId = paneId ?? this.activePaneId;
		const pane = this.panes.find(p => p.id === targetPaneId);
		if (!pane) return;

		if (fromIndex === toIndex) return;
		if (fromIndex < 0 || fromIndex >= pane.tabs.length) return;
		if (toIndex < 0 || toIndex >= pane.tabs.length) return;

		this.updatePane(targetPaneId, p => {
			const newTabs = [...p.tabs];
			const [moved] = newTabs.splice(fromIndex, 1);
			newTabs.splice(toIndex, 0, moved);
			return { ...p, tabs: newTabs };
		});

		this.persistTabState();
	}

	// Backwards compatibility alias
	reorderTabsInPane(fromIndex: number, toIndex: number, paneId: 'left' | 'right'): void {
		this.reorderTabs(fromIndex, toIndex, paneId);
	}

	/**
	 * Set tab order directly from an array of tab IDs.
	 * Used by dndzone which provides the reordered array.
	 */
	setTabOrder(tabIds: string[], paneId?: string): void {
		const targetPaneId = paneId ?? this.activePaneId;
		const pane = this.panes.find(p => p.id === targetPaneId);
		if (!pane) return;

		this.updatePane(targetPaneId, p => {
			// Create a map for quick lookup
			const tabMap = new Map(p.tabs.map(t => [t.id, t]));
			// Reorder based on the provided IDs
			const reorderedTabs = tabIds
				.map(id => tabMap.get(id))
				.filter((t): t is Tab => t !== undefined);
			return { ...p, tabs: reorderedTabs };
		});

		this.persistTabState();
	}

	// ============================================================================
	// Tab Query Methods
	// ============================================================================

	findTab(predicate: (tab: Tab) => boolean): { tab: Tab; paneId: string } | undefined {
		for (const pane of this.panes) {
			const found = pane.tabs.find(predicate);
			if (found) return { tab: found, paneId: pane.id };
		}
		return undefined;
	}

	findTabPane(tabId: string): 'left' | 'right' | null {
		const pane = this.findPaneForTab(tabId);
		if (!pane) return null;
		return pane.id as 'left' | 'right';
	}

	getAllTabs(): Tab[] {
		return this.panes.flatMap(p => p.tabs);
	}

	getActiveTabsForSidebar(): Tab[] {
		return this.panes
			.map(pane => pane.tabs.find(t => t.id === pane.activeTabId))
			.filter((t): t is Tab => t !== undefined);
	}

	// ============================================================================
	// Split Screen Methods
	// ============================================================================

	enableSplit(): void {
		// The phone shell shows a single pane; split has no touch affordances
		// there (resize handle is hover/mouse-only), so refuse to enter it.
		if (mobileLayout.isMobile) return;
		if (this.isSplit) return;

		const currentPane = this.panes[0];
		this.panes = [
			{ ...currentPane, width: 50 },
			{ id: 'right', tabs: [], activeTabId: null, width: 50 }
		];

		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	disableSplit(): void {
		if (!this.isSplit) return;

		// Merge all tabs to single pane.
		const allTabs = this.panes.flatMap(p => p.tabs);
		const activeId = this.activePane?.activeTabId ?? allTabs[0]?.id ?? null;

		this.panes = [{ id: 'left', tabs: allTabs, activeTabId: activeId, width: 100 }];
		this.activePaneId = 'left';

		this.persistTabState();
		this.syncActiveToUrl(false);
	}

	setActivePane(paneId: 'left' | 'right'): void {
		if (!this.panes.some(p => p.id === paneId)) return;
		this.activePaneId = paneId;
		this.persistTabState();
	}

	/**
	 * Activate the Nth tab (1-based) counting left-to-right across the whole
	 * window: the left pane's tabs first, then the right pane's. Focus follows
	 * the tab into its pane. Out-of-range ordinals no-op.
	 */
	activateTabByOrdinal(n: number): void {
		const tab = this.panes.flatMap(p => p.tabs)[n - 1];
		if (tab) this.setActiveTab(tab.id);
	}

	/**
	 * Move to the next/previous tab within the focused pane, wrapping at both
	 * ends. No-ops on a pane with fewer than two tabs.
	 */
	cycleTab(direction: 1 | -1): void {
		const pane = this.activePane;
		if (!pane || pane.tabs.length < 2) return;

		const current = pane.tabs.findIndex(t => t.id === pane.activeTabId);
		if (current === -1) return;

		const next = (current + direction + pane.tabs.length) % pane.tabs.length;
		this.setActiveTabInPane(pane.tabs[next].id, pane.id as 'left' | 'right');
	}

	/**
	 * ⌘-click (Ctrl elsewhere) and "Open in new tab": a new tab next to the
	 * current one, or the tab already showing it, so nothing opens twice.
	 */
	openInNewTab(route: string, label?: string): string {
		if (this.singleWindow) return this.openTabFromRoute(route, { label });
		const { effectiveRoute } = this.identityFromRoute(route);
		const open = this.findTab((t) => t.route === effectiveRoute);
		if (open) {
			this.setActiveTab(open.tab.id);
			return open.tab.id;
		}
		return this.createTabFromRoute(route, { label, adjacent: true });
	}

	/**
	 * Open a route in the pane BESIDE the active one, splitting if needed.
	 * This is the "open" gesture for references (⌘-click / embed click): it keeps
	 * the pane you were working in visible instead of burying it behind a tab.
	 */
	openRouteBeside(route: string, label?: string): string {
		// Nothing is beside anything on a phone — "open" is just open.
		if (this.singleWindow) return this.openTabFromRoute(route, { label });

		const other: 'left' | 'right' = this.activePaneId === 'right' ? 'left' : 'right';
		if (!this.isSplit) this.enableSplit();
		// A new tab on the other side, unless it is already open there: asking
		// for it beside must not replace what that side was showing.
		const { effectiveRoute } = this.identityFromRoute(route);
		const there = this.panes.find(p => p.id === other)?.tabs.find(t => t.route === effectiveRoute);
		if (there) {
			this.setActiveTab(there.id);
			return there.id;
		}
		return this.createTabFromRoute(route, { label, paneId: other, adjacent: true });
	}

	/**
	 * Open a route the app produced on the user's behalf — a page the assistant
	 * just created or edited, the interview's narrative document, the "Open"
	 * button on a result card. This is NOT the explicit "open beside" gesture
	 * (right-click → Open beside, ⌘-click a Ref), so it must NEVER create a
	 * split. When the user is already in split view it opens beside (keeping the
	 * pane they were in visible); otherwise it opens in a new tab next to the
	 * active one, which stays as it was, since the app is acting on the work
	 * in it.
	 */
	openRouteInSplitOrActive(route: string, label?: string): string {
		// Not a visit: the app opened this, the owner did not walk to it.
		this.programmaticOpen = true;
		try {
			if (this.isSplit) {
				return this.openRouteBeside(route, label);
			}
			return this.createTabFromRoute(route, { label, adjacent: true });
		} finally {
			this.programmaticOpen = false;
		}
	}

	// Backwards compatibility aliases
	openTabInPane(input: TabInput, paneId: 'left' | 'right'): string {
		return this.openTab(input, paneId);
	}

	closeTabInPane(tabId: string, _paneId: 'left' | 'right'): void {
		this.closeTab(tabId);
	}

	/**
	 * Move a tab to the other side, splitting the window if it is whole. The
	 * menu twin of dragging a tab to a pane's edge. A pane is only ever made
	 * by putting a tab in it: an empty pane has no pill to grab, close or
	 * drag back, so nothing may leave one on screen.
	 */
	moveTabAcross(tabId: string): void {
		const source = this.findTabPane(tabId);
		if (!source) return;
		if (!this.isSplit) {
			if (this.singleWindow || this.panes[0].tabs.length < 2) return;
			this.enableSplit();
		}
		this.moveTabToPane(tabId, source === 'left' ? 'right' : 'left');
	}

	moveTabToPane(tabId: string, targetPaneId: 'left' | 'right'): void {
		if (!this.isSplit) return;

		const sourcePaneId = this.findTabPane(tabId);
		if (!sourcePaneId || sourcePaneId === targetPaneId) return;

		const sourcePane = this.panes.find(p => p.id === sourcePaneId);
		const targetPane = this.panes.find(p => p.id === targetPaneId);
		if (!sourcePane || !targetPane) return;

		const found = sourcePane.tabs.find(t => t.id === tabId);
		if (!found) return;
		const tab: Tab = found;

		// Remove from source
		const newSourceTabs = sourcePane.tabs.filter(t => t.id !== tabId);
		const newSourceActiveId = sourcePane.activeTabId === tabId
			? (newSourceTabs[0]?.id || null)
			: sourcePane.activeTabId;

		// Add to target
		const newTargetTabs = [...targetPane.tabs, tab];

		this.panes = this.panes.map(p => {
			if (p.id === sourcePaneId) {
				return { ...p, tabs: newSourceTabs, activeTabId: newSourceActiveId };
			}
			if (p.id === targetPaneId) {
				return { ...p, tabs: newTargetTabs, activeTabId: tabId };
			}
			return p;
		});

		this.activePaneId = targetPaneId;

		// If source pane is now empty, collapse split
		if (newSourceTabs.length === 0) {
			this.disableSplit();
		} else {
			this.persistTabState();
			this.syncActiveToUrl(false);
		}
	}

	setPaneWidth(leftWidth: number): void {
		if (!this.isSplit) return;

		const clampedWidth = Math.max(20, Math.min(80, leftWidth));

		this.panes = [
			{ ...this.panes[0], width: clampedWidth },
			{ ...this.panes[1], width: 100 - clampedWidth }
		];

		this.persistTabState();
	}

	/**
	 * Open a tab in the opposite pane — auto-enables split, dedupes by route.
	 *
	 * For the "click something, see its detail beside the list" pattern.
	 * Returns the tab id (new or existing).
	 */
	openAside(input: TabInput): string {
		// Dedupe: if a tab for this route is already open anywhere, activate it.
		const existing = this.findTab((t) => t.route === input.route);
		if (existing) {
			this.setActiveTab(existing.tab.id);
			return existing.tab.id;
		}

		// No split on the phone shell — "beside" degrades to opening it here.
		if (this.singleWindow) {
			return this.openTab(input, 'left');
		}

		// Target the *other* pane from the currently active one.
		const targetPaneId: 'left' | 'right' =
			this.activePaneId === 'right' ? 'left' : 'right';

		if (!this.isSplit) {
			this.enableSplit();
		}

		return this.openTab(input, targetPaneId, { adjacent: true });
	}

	// ============================================================================
	// Debug
	// ============================================================================

	debug(): void {
		console.log('[WindowShellStore Debug]', {
			activeShellId: this.activeShellId,
			panes: this.panes,
			activePaneId: this.activePaneId,
			isSplit: this.isSplit,
			activeTab: this.activeTab
		});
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
