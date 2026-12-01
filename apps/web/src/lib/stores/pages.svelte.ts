/**
 * Pages Store
 *
 * Domain-specific store for page management. Provides:
 * - Page CRUD operations with automatic cache invalidation
 * - Recent page tracking (localStorage-backed)
 * - Optimistic updates for responsive UI
 *
 * Coordinates with windowShellStore for space-related operations.
 */

import { sameData } from '$lib/utils/sameData';
import { createPage, updatePage, deletePage, listPages, type PageSummary, type Page } from '$lib/api/client';
import { windowShellStore } from './window-shell.svelte';

const RECENT_STORAGE_KEY = 'virtues-recent-pages';
const MAX_RECENT = 20;

class PagesStore {
	loading = $state(false);

	// Pages list state (for PagesView)
	pages = $state<PageSummary[]>([]);
	pagesLoading = $state(false);
	pagesError = $state<string | null>(null);

	// Recent tracking (persisted to localStorage)
	recentPageIds = $state<string[]>([]);

	constructor() {
		this.loadRecent();
	}

	private loadRecent(): void {
		if (typeof window === 'undefined') return;

		try {
			const recentRaw = localStorage.getItem(RECENT_STORAGE_KEY);
			if (recentRaw) {
				this.recentPageIds = JSON.parse(recentRaw);
			}
		} catch (e) {
			console.error('[PagesStore] Failed to load recent pages from localStorage:', e);
		}
	}

	private persistRecent(): void {
		if (typeof window === 'undefined') return;

		try {
			localStorage.setItem(RECENT_STORAGE_KEY, JSON.stringify(this.recentPageIds));
		} catch (e) {
			console.error('[PagesStore] Failed to persist recent pages to localStorage:', e);
		}
	}

	/**
	 * Mark a page as recently accessed
	 */
	markAsRecent(pageId: string): void {
		// Remove if exists, add to front
		const filtered = this.recentPageIds.filter(id => id !== pageId);
		this.recentPageIds = [pageId, ...filtered].slice(0, MAX_RECENT);
		this.persistRecent();
	}

	async init() {
		// Delegate to workspace store
		await windowShellStore.init();
	}

	async refresh() {
		// Folder/view listing removed — nothing to refresh here anymore.
	}

	/**
	 * Create a new page. `content` is what it starts with, as page text.
	 */
	async createNewPage(title: string = 'Untitled', spaceId?: string, content: string = ''): Promise<Page> {
		// Don't auto-add for system space
		const sId = windowShellStore.isSystemSpace
			? undefined
			: (spaceId || windowShellStore.activeShellId);
		const page = await createPage(title, content, sId);

		// Invalidate the Pages view cache so the sidebar refreshes
		windowShellStore.invalidateViewCache('page');

		await this.refresh();
		return page;
	}

	/**
	 * Save page content and metadata. Handles all side effects:
	 * - API call
	 * - Optimistic local update (registry)
	 * - Cache invalidation (smart folders)
	 * - Space items reload (sidebar)
	 */
	async savePage(pageId: string, updates: {
		title?: string;
		content?: string;
		icon?: string | null;
		icon_color?: string | null;
		cover_url?: string | null;
		tags?: string | null;
	}): Promise<void> {
		await updatePage(pageId, updates);

		// Sidebar refresh (only if visible fields changed). `icon_color` counts:
		// the tab and the sidebar row both draw the icon in it.
		if (updates.title || 'icon' in updates || 'icon_color' in updates) {
			windowShellStore.invalidateViewCache('page');
		}
	}

	/**
	 * Update a page locally (optimistic update for title/icon changes)
	 * Used for immediate UI feedback before debounced save
	 */
	updatePageLocally(pageId: string, updates: Partial<PageSummary & { icon?: string | null }>): void {
		if (this.pages.some((p) => p.id === pageId)) {
			this.pages = this.pages.map((p) => (p.id === pageId ? { ...p, ...updates } : p));
		}
	}

	/**
	 * Delete a page. Handles all side effects:
	 * - Close any open tabs for this page
	 * - API call
	 * - Local list update
	 * - Cache invalidation
	 * - Space items reload
	 * - IndexedDB cleanup (Yjs offline persistence)
	 */
	async removePage(pageId: string): Promise<void> {
		// Close any open tabs for this page
		windowShellStore.closeTabsByRoute(`/page/${pageId}`);
		// API call
		await deletePage(pageId);
		// Update local list
		this.removePageFromList(pageId);
		// Cache invalidation
		windowShellStore.invalidateViewCache('page');
		await this.refresh();
		// The Yjs offline doc (IndexedDB, keyed by page id) is deliberately
		// kept: delete is a trip to Recently deleted now, and a restore
		// reopens the page against the same doc. Ids are never reused, so a
		// leftover doc after a purge is a few KB, not a hazard.
	}

	/**
	 * Load all pages (for PagesView flat list)
	 */
	async loadPages(): Promise<void> {
		this.pagesLoading = true;
		this.pagesError = null;
		try {
			const response = await listPages();
			if (!sameData(response.pages, this.pages)) this.pages = response.pages;
		} catch (e) {
			console.error('[PagesStore] Failed to load pages:', e);
			this.pagesError = e instanceof Error ? e.message : 'Failed to load pages';
			// Keep the last good list; a failed reload is not an empty one.
		} finally {
			this.pagesLoading = false;
		}
	}

	/**
	 * Add a page to the list (optimistic update)
	 */
	addPage(page: PageSummary): void {
		this.pages = [page, ...this.pages];
	}

	/**
	 * Remove a page from the list (optimistic update)
	 */
	removePageFromList(pageId: string): void {
		this.pages = this.pages.filter(p => p.id !== pageId);
	}
}

export const pagesStore = new PagesStore();
