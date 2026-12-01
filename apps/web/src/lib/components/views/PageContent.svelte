<script lang="ts">
	/**
	 * PageContent - Platform-agnostic page editor content
	 *
	 * Displays and edits a user page. Can be used in tabs, modals, or mobile WebViews.
	 * Uses Yjs for real-time collaborative editing with WebSocket sync.
	 *
	 * A block page opens in `DocumentEditor` on its Yjs tree (`pageDocument.ts`);
	 * a page still in markdown, which no editor here edits, is shown read only
	 * as its markdown. History, Copy markdown and View as markdown go through
	 * the server, which holds the page.
	 */
	import { Page } from "$lib";
	import Icon from "$lib/components/Icon.svelte";
	import Button from "$lib/components/Button.svelte";
	import IconPicker from "$lib/components/IconPicker.svelte";
	import CoverImagePicker from "$lib/components/CoverImagePicker.svelte";
	import { identityOf } from "$lib/refs/identity.svelte";
	import { kindIcon } from "$lib/utils/iconHelpers";
	import { accentCss } from "$lib/sidebar/pin-colors";
	import DocumentEditor from "$lib/components/pages/DocumentEditor.svelte";
	import MarkdownView from "$lib/components/pages/MarkdownView.svelte";
	import Modal from "$lib/components/Modal.svelte";
	import type { DocStats } from "$lib/components/pages/stats";
	import type { OutlineNav, PageHeading } from "$lib/components/pages/outline";
	import PageCoverImage from "$lib/components/pages/PageCoverImage.svelte";
	import PageStatusNote from "$lib/components/pages/PageStatusNote.svelte";
	import PageToolbar from "$lib/components/pages/PageToolbar.svelte";
	import PageProjects from "$lib/components/pages/PageProjects.svelte";
	import PageMasthead from "$lib/components/pages/PageMasthead.svelte";
	import Rail from "$lib/components/Rail.svelte";
	import ReferencesPanel from "$lib/components/pages/ReferencesPanel.svelte";
	import { Popover } from "$lib/floating";
	import {
		getPageBacklinks,
		getPageMarkdown,
		listPublications,
		request,
		ApiError,
		setPageLayout,
		type Backlink,
		type Masthead,
		type PageFormat,
		type PageLayout,
		type PagePaper,
	} from "$lib/api/client";
	import { toast } from "svelte-sonner";
	import ShareSheet from "$lib/components/skills/ShareSheet.svelte";
	import { pagesStore } from "$lib/stores/pages.svelte";
	import { isUntitled, untitled } from "$lib/refs/identity.svelte";
	import { pageDisplay } from "$lib/stores/pageDisplay.svelte";
	import { usePageWidth } from "$lib/stores/pageWidth.svelte";
	import type { TreeDocument } from "$lib/yjs";
	import { cutServerVersion } from "$lib/yjs/versions";
	import { canPrint, printAlone, printThis } from "$lib/document/print";
	import { treeAiDriver } from "$lib/ai/treeAiSession";
	import { converterSettled } from "$lib/document/converter";
	import {
		MARKDOWN_READ_ONLY,
		mayShowKeptCopy,
		openPageDocument,
		stillLoading,
		type OpenedPage,
	} from "./pageDocument";
	import { onDestroy, onMount, tick, untrack } from "svelte";
	import { motionMs } from "$lib/utils/motion";
	import { reducedMotion } from "$lib/stores/motion.svelte";
	import { usePageActions, usePageStatus, usePhoneTitle, type StatusMark } from "$lib/stores/paneActions.svelte";
	import { aiSession } from "$lib/ai/aiSession.svelte";

	interface Props {
		/** The page ID to display/edit */
		pageId?: string;
		/** Whether this content is currently active/visible */
		active?: boolean;
		/** Callback when the page title changes (for tab label updates) */
		onLabelChange?: (label: string) => void;
		/** Callback when the page icon changes (for tab icon updates) */
		onIconChange?: (icon: string | null) => void;
		/** Callback when navigating away (e.g., after delete) */
		onNavigate?: (route: string) => void;
	}

	let {
		pageId = "",
		active = true,
		onLabelChange,
		onIconChange,
		onNavigate,
	}: Props = $props();

	// On the desktop the top bar (the projects, the page's actions, and find
	// when it docks there) is the end of the tab's action toolbar. On the
	// phone the page's actions go to the shell's top bar, and the threads it
	// is in take the bar's title slot beside the menu button.
	const toolbar = usePageActions(() => (pageData ? topbar : null), { phone: true });
	const phoneTitle = usePhoneTitle(() => (pageData && pageId ? pageThreads : null));

	// A page opens in the reading column chat's messages use, so a page and a
	// chat start their text at one edge when you switch tabs. The page bar
	// changes it, and offers the A4 sheet the page prints on.
	const width = usePageWidth(() => "reading", { sheet: true });

	// ── layout: paper, columns and a report's masthead ──────────────────────
	// A page set on paper is that sheet whatever width this device picked,
	// and prints on it; two columns are set when it prints. The layout is
	// read with the page (`layoutFor` names which), so a click before the
	// page has loaded never writes the last page's layout onto this one.
	let paper = $state<PagePaper>("screen");
	let columnCount = $state<1 | 2>(1);
	let masthead = $state<Masthead | null>(null);
	let layoutFor = $state<string | null>(null);
	const onPaper = $derived(paper !== "screen");
	/** The masthead as drawn: a hidden one is kept, not shown. */
	const shownMasthead = $derived(masthead && !masthead.hidden ? masthead : null);

	/**
	 * Save part of the page's layout, shown at once. A failed save puts back
	 * what was there, unless the page changed or a newer save started since.
	 * Resolves whether it saved.
	 */
	let layoutSaves = 0;
	async function saveLayout(patch: PageLayout, id = pageId): Promise<boolean> {
		if (!id || id !== pageId || layoutFor !== id) return false;
		const mine = ++layoutSaves;
		const before = { paper, columnCount, masthead };
		if (patch.paper) paper = patch.paper;
		if (patch.column_count) columnCount = patch.column_count;
		if (patch.masthead !== undefined) masthead = patch.masthead;
		try {
			await setPageLayout(id, patch);
			return true;
		} catch (e) {
			if (id === pageId && mine === layoutSaves) ({ paper, columnCount, masthead } = before);
			toast.error("Your server couldn't change the page's layout", {
				description: e instanceof Error ? e.message : "Nothing changed. Try again",
			});
			return false;
		}
	}

	// A block page's state, as the action toolbar's status mark. The phone
	// has no toolbar, and there PageStatusNote says it in the page's corner.
	const statusMark = $derived.by((): StatusMark | null => {
		if (!treeDoc) return null;
		if (aiSession.active) {
			return {
				label: "Virtues is writing",
				tip: "Virtues is writing in this page. Click to stop.",
				run: () => treeAiDriver.abort(),
			};
		}
		if (aiSession.status === "error") {
			return {
				label: "AI couldn't finish",
				tip: aiSession.error ?? "The model stopped before it finished. Click to dismiss.",
				icon: "mynaui:danger-circle",
				tone: "error",
				run: () => aiSession.reset(),
			};
		}
		if (!isConnected && !connectionGracePeriod) {
			return { label: "Offline", tip: "Your server can't be reached right now.", icon: "mynaui:wifi-off", tone: "error" };
		}
		if (saveError) {
			return {
				label: "Couldn't save",
				tip: "Your server didn't save the page's title, icon or cover. Change it again to retry.",
				icon: "mynaui:danger-circle",
				tone: "error",
			};
		}
		// Saved is the usual state and shows nothing. A save of the title,
		// icon or cover shows Saving only once it has lasted 1.5 seconds, so
		// a quick save doesn't flash in the bar. The page's text syncs through
		// Yjs, which reports no pending edits here.
		if (slowSave) return { label: "Saving", tip: "Your server hasn't confirmed the title, icon or cover yet." };
		return null;
	});

	const SLOW_SAVE_MS = 1500;
	let slowSave = $state(false);
	$effect(() => {
		if (!saving) {
			slowSave = false;
			return;
		}
		const timer = setTimeout(() => (slowSave = true), SLOW_SAVE_MS);
		return () => clearTimeout(timer);
	});
	const status = usePageStatus(() => statusMark);

	interface PageData {
		id: string;
		title: string;
		content: string;
		icon: string | null;
		icon_color: string | null;
		cover_url: string | null;
		tags: string | null;
		created_at: string;
		updated_at: string;
		/**
		 * The document contract the page is written under; null when the
		 * server could not read it. A box from before the contract does not
		 * send it, and every page on such a box is markdown.
		 */
		contract?: number | null;
		/** How the page holds its text; absent from a box from before block pages. */
		format?: PageFormat;
		/** The newest contract the server reads; absent from a box from before block pages. */
		box_contract?: number;
		/** How the page is laid out; absent from a box from before page layout. */
		paper?: PagePaper;
		column_count?: 1 | 2;
		masthead?: Masthead | null;
		/** `article` for a wiki article or a day page, `page` for a person's own; absent from an older box. */
		kind?: string;
	}

	let pageData = $state<PageData | null>(null);
	let title = $state("");
	let icon = $state<string | null>(null);
	/** `--cat-*` token key for the icon, or null. Migration 0079. */
	let iconColor = $state<string | null>(null);
	let coverUrl = $state<string | null>(null);
	// The cover slides only when you add or remove it, not as a page opens.
	let coverMoves = $state(false);
	// A removed cover is still sliding out; the icon keeps its place over it
	// until it has gone.
	let coverLeaving = $state(false);
	let headerEl: HTMLDivElement | undefined = $state();

	// With the cover gone the icon moves from over the title to beside it.
	// The icon and title glide from where they were, and the header's
	// margin takes up the height it lost, so the text below rises with them.
	async function settleHeader() {
		const icon = headerEl?.querySelector<HTMLElement>(".page-icon-btn");
		const title = headerEl?.querySelector<HTMLElement>(".page-title-input");
		if (!headerEl || !icon || !title || reducedMotion()) {
			coverLeaving = false;
			return;
		}
		const was = { icon: icon.getBoundingClientRect(), title: title.getBoundingClientRect(), height: headerEl.offsetHeight };
		coverLeaving = false;
		await tick();
		const now = { icon: icon.getBoundingClientRect(), title: title.getBoundingClientRect(), height: headerEl.offsetHeight };
		const timing = { duration: motionMs("--motion-state", 150) * 2, easing: "cubic-bezier(0.2, 0, 0, 1)" };
		icon.animate(
			[
				{
					transformOrigin: "left top",
					transform: `translate(${was.icon.left - now.icon.left}px, ${was.icon.top - now.icon.top}px) scale(${was.icon.width / now.icon.width})`,
				},
				{ transformOrigin: "left top", transform: "none" },
			],
			timing,
		);
		title.animate(
			[{ transform: `translate(${was.title.left - now.title.left}px, ${was.title.top - now.title.top}px)` }, { transform: "none" }],
			timing,
		);
		const margin = parseFloat(getComputedStyle(headerEl).marginBottom);
		headerEl.animate([{ marginBottom: `${margin + was.height - now.height}px` }, { marginBottom: `${margin}px` }], timing);
	}
	let showCoverPicker = $state(false);
	let showIconPicker = $state(false);
	let loading = $state(false);
	let saving = $state(false);
	let saveError = $state(false);
	let error = $state<string | null>(null);
	let saveTimeout: ReturnType<typeof setTimeout> | null = null;

	// Typing state
	let isTyping = $state(false);
	let typingTimeout: ReturnType<typeof setTimeout> | null = null;

	// Auto-snapshot state: idle timer (5 min) + blur trigger
	const AUTO_SNAPSHOT_IDLE_MS = 5 * 60 * 1000;
	let hasEditsSinceSnapshot = false;
	let autoSnapshotTimeout: ReturnType<typeof setTimeout> | null = null;

	// A block page's tree, bound for real-time sync; none for a page still in
	// markdown. Raw: the binding holds live Yjs objects, never to be proxied.
	let treeDoc = $state.raw<TreeDocument | undefined>(undefined);
	let opened = $state.raw<OpenedPage | null>(null);
	let format = $state<PageFormat>("markdown");
	// Unsubscribe handles for Yjs store subscriptions
	let unsubSynced: (() => void) | null = null;
	let unsubConnected: (() => void) | null = null;
	let unsubRefused: (() => void) | null = null;
	// Why the server will not sync this page with this editor, once it says so.
	let refusedReason = $state<string | null>(null);
	/** The top bar, which the editor's find bar docks in, in the toolbar's place. */
	let topbarEl = $state<HTMLElement | null>(null);
	/** Find is docked in the top bar. */
	let finding = $state(false);
	/** The page has scrolled from its top: the top bar draws its bottom edge. */
	let scrolled = $state(false);
	// Track sync/connection state reactively (subscribed from Yjs stores)
	let isSynced = $state(false);
	let isConnected = $state(false);
	// Grace period: don't show "Offline" during initial connection attempt
	let connectionGracePeriod = $state(true);
	let graceTimerRef: ReturnType<typeof setTimeout> | null = null;
	// Sync fallback: force-show editor if sync hasn't completed after timeout.
	// Prevents permanent black screen if IndexedDB + WebSocket both stall.
	let syncFallbackRef: ReturnType<typeof setTimeout> | null = null;

	// AbortController for cancelling in-flight loadPage() fetches
	let loadAbortController: AbortController | null = null;

	// Track whether there are unsaved changes (for beforeunload warning)
	const hasUnsavedChanges = $derived(!!saveTimeout || saving || isTyping);
	// The editor mounts only once Yjs has synced (from IndexedDB or the
	// server): bound to an empty tree, it would write its empty paragraph.

	// Editor ref for focusing
	let editorContainerEl = $state<HTMLDivElement>();

	// Doc stats from the editor (updated via onDocChange callback)
	let wordCount = $state(0);
	let charCount = $state(0);
	let linkCount = $state(0);

	// References (backlinks) — pages that link to this one. Loaded lazily; the
	// panel is a quiet, summonable right-hand rail, not always-on chrome.
	let showReferences = $state(false);
	let outline = $state<PageHeading[]>([]);
	/** The block editor's outline navigation, while one is mounted. */
	let treeNav = $state<OutlineNav | null>(null);
	/** The scroller's frame and the text column, measured for the rail's gutter. */
	let frameWidth = $state(0);
	let columnWidth = $state(0);
	/** The page's headings on the rail: each keeps its heading, which the nav goes to. */
	const railHeadings = $derived(
		outline.map((h) => ({ id: h.id ?? `at-${h.from}`, label: h.text, level: h.level, heading: h })),
	);
	/**
	 * The headings rail stands in the right gutter when the gutter has room
	 * for it beside the text; otherwise the headings are Contents in the ⋯
	 * menu (PageToolbar).
	 */
	const railShown = $derived(!!treeNav && outline.length > 1 && (frameWidth - columnWidth) / 2 >= 64);
	/**
	 * Flat headings hang their #s in the margin left of the text. A margin
	 * too narrow for a mark and its gap (a phone, a pane beside the sidebar
	 * and References) would clip them, so they lead the line instead
	 * (`prose--marks-inline`, prose.css).
	 */
	const MARK_MARGIN = 64;
	const marksInline = $derived(frameWidth > 0 && (frameWidth - columnWidth) / 2 < MARK_MARGIN);
	/** View as markdown (block pages). */
	let viewingMarkdown = $state(false);
	/** The scroller holding the cover, title and text: what Print prints. */
	let printRootEl = $state<HTMLDivElement>();
	let backlinks = $state<Backlink[]>([]);
	let backlinksLoading = $state(false);
	let backlinksLoadedFor = $state<string | null>(null);

	async function loadBacklinks() {
		if (!pageId) return;
		// Avoid refetching the same page's backlinks on repeat toggles.
		if (backlinksLoadedFor === pageId) return;
		backlinksLoading = true;
		try {
			const refs = await getPageBacklinks(pageId);
			// Guard against a page switch mid-flight.
			if (pageId === lastLoadedPageId) {
				backlinks = refs;
				backlinksLoadedFor = pageId;
			}
		} catch (e) {
			console.error("Failed to load backlinks:", e);
		} finally {
			backlinksLoading = false;
		}
	}

	function toggleReferences() {
		showReferences = !showReferences;
		if (showReferences) loadBacklinks();
	}

	function openReference(refPageId: string, title: string) {
		onNavigate?.(`/page/${refPageId}`);
	}

	// Copy state
	let copied = $state(false);

	// Share: the Share modal (api::publications), and whether a link to this
	// page is working right now, which the toolbar shows.
	let sharing = $state(false);
	let isShared = $state(false);

	async function refreshShared() {
		try {
			const links = await listPublications();
			isShared = links.some(
				(l) =>
					l.producer_kind === 'page' &&
					l.producer_id === pageId &&
					!l.revoked_at &&
					(!l.expires_at || new Date(l.expires_at).getTime() > Date.now())
			);
		} catch {
			// Not knowing reads as "not shared"; the toolbar only marks it.
			isShared = false;
		}
	}

	async function autoSnapshot(description: string, keepalive = false) {
		if (!hasEditsSinceSnapshot || !treeDoc) return;
		// The server reads its own copy of the tree, which every edit reaches first.
		hasEditsSinceSnapshot = false;
		await cutServerVersion(pageId, description, 'auto', { keepalive });
	}

	function resetIdleTimer() {
		if (autoSnapshotTimeout) clearTimeout(autoSnapshotTimeout);
		autoSnapshotTimeout = setTimeout(() => {
			autoSnapshot('Auto-saved (idle)');
		}, AUTO_SNAPSHOT_IDLE_MS);
	}

	/**
	 * The editor's counts changed. `local` is whether any of the change was
	 * typed here: only that is this device's edit to keep a version of, or to
	 * show as typing.
	 */
	function handleDocChange(stats: DocStats, local = true) {
		wordCount = stats.wordCount;
		charCount = stats.charCount;
		linkCount = stats.linkCount;
		if (!local) return;

		// Track edits for auto-snapshot deduplication
		hasEditsSinceSnapshot = true;
		resetIdleTimer();

		// Show typing/syncing indicator
		isTyping = true;
		if (typingTimeout) clearTimeout(typingTimeout);
		typingTimeout = setTimeout(() => {
			isTyping = false;
		}, 1000);
	}

	// Reset copied state after a delay
	$effect(() => {
		if (copied) {
			const timeout = setTimeout(() => {
				copied = false;
			}, 2000);
			return () => clearTimeout(timeout);
		}
	});

	// Track the last loaded pageId to avoid reloading the same page
	let lastLoadedPageId = $state<string | null>(null);

	// Flush a pending debounced save immediately (e.g. on unmount/unload).
	// Without this, closing or switching the in-app tab within the 1s debounce
	// window drops the title change and the recents list shows the stale title.
	function flushSave() {
		if (saveTimeout) {
			clearTimeout(saveTimeout);
			saveTimeout = null;
			save();
		}
	}

	// beforeunload: warn user about unsaved changes
	function handleBeforeUnload(e: BeforeUnloadEvent) {
		// Flush any pending title save before the page goes away.
		flushSave();
		if (hasUnsavedChanges) {
			e.preventDefault();
		}
	}

	// visibilitychange: flush pending saves + auto-snapshot when tab is backgrounded
	function handleVisibilityChange() {
		if (document.hidden) {
			flushSave();
			// Auto-snapshot on blur with keepalive so the request survives tab switch
			autoSnapshot('Auto-saved (background)', true);
		}
	}

	onMount(async () => {
		// Register global handlers for content protection
		window.addEventListener("beforeunload", handleBeforeUnload);
		document.addEventListener("visibilitychange", handleVisibilityChange);

		if (pageId && pageId !== lastLoadedPageId) {
			lastLoadedPageId = pageId;
			await loadPage();
		}
	});

	onDestroy(() => {
		// Remove global handlers
		window.removeEventListener("beforeunload", handleBeforeUnload);
		document.removeEventListener(
			"visibilitychange",
			handleVisibilityChange,
		);
		// Cancel in-flight fetch
		loadAbortController?.abort();
		// Flush any pending title save before tearing down (SPA tab switch/close).
		// The app stays alive, so the fire-and-forget save() completes.
		flushSave();
		// Clear all pending timers
		if (saveTimeout) clearTimeout(saveTimeout);
		if (typingTimeout) clearTimeout(typingTimeout);
		if (graceTimerRef) clearTimeout(graceTimerRef);
		if (syncFallbackRef) clearTimeout(syncFallbackRef);
		if (autoSnapshotTimeout) clearTimeout(autoSnapshotTimeout);
		// Unsubscribe from Yjs stores
		unsubSynced?.();
		unsubConnected?.();
		unsubRefused?.();
		// Clean up Yjs document on component destroy
		closeDocument();
	});

	/**
	 * Let go of the page's document. The editor bound to it unmounts first:
	 * the document is destroyed a tick later, never under a live editor.
	 */
	function closeDocument() {
		const old = opened;
		opened = null;
		treeDoc = undefined;
		treeNav = null;
		outline = [];
		viewingMarkdown = false;
		if (old?.format === "tree") void tick().then(() => old.doc.destroy());
	}

	// Reload only when pageId actually changes to a new value
	// Use untrack() to prevent infinite loops from state updates
	$effect(() => {
		const currentPageId = pageId;
		const isActive = active;

		// Only reload if pageId changed to a different value
		if (currentPageId && isActive) {
			untrack(() => {
				if (currentPageId !== lastLoadedPageId) {
					lastLoadedPageId = currentPageId;
					loadPage();
				}
			});
		}
	});

	async function loadPage() {
		if (!pageId) {
			error = "No page ID provided";
			loading = false;
			return;
		}
		layoutFor = null;

		// Cancel any in-flight fetch
		loadAbortController?.abort();
		loadAbortController = new AbortController();

		loading = true;
		error = null;

		// Reset auto-snapshot state for the new page
		if (autoSnapshotTimeout) clearTimeout(autoSnapshotTimeout);
		autoSnapshotTimeout = null;
		hasEditsSinceSnapshot = false;

		// Clean up previous Yjs document if switching pages
		closeDocument();
		isSynced = false;
		isConnected = false;
		refusedReason = null;

		// Reset references for the new page (refetched on next panel open)
		backlinks = [];
		backlinksLoadedFor = null;
		if (showReferences) loadBacklinks();

		try {
			// Uses the underlying typed `request` (not the getPage wrapper) so we
			// can carry the abort signal that cancels a stale load on page switch.
			const data = await request<PageData>(`/pages/${encodeURIComponent(pageId)}`, {
				signal: loadAbortController.signal,
			});
			pageData = data;
			paper = data.paper ?? "screen";
			columnCount = data.column_count ?? 1;
			masthead = data.masthead ?? null;
			layoutFor = data.id;
			title = data.title;
			icon = data.icon;
			iconColor = data.icon_color ?? null;
			coverMoves = false;
			coverUrl = data.cover_url;
			void tick().then(() => (coverMoves = true));
			// The page as just read is newer than the page list, which may have
			// loaded before an icon was changed in another window. Without this
			// the heading would follow the list's stale icon below.
			pagesStore.updatePageLocally(data.id, {
				icon: data.icon,
				icon_color: data.icon_color ?? null,
			});

			// Update label
			onLabelChange?.(data.title);

			// Unsubscribe from previous doc stores
			unsubSynced?.();
			unsubConnected?.();
			unsubRefused?.();

			void refreshShared();

			// Bind a block page's tree for real-time sync, over the WebSocket
			// at /ws/yjs/{pageId}. A page in markdown binds nothing.
			const page = openPageDocument(pageId, data);
			opened = page;
			format = page.format;
			if (page.format !== "tree") return;
			treeDoc = page.doc;
			const bound = page.doc;

			// Grace period: suppress "Offline" during initial connection
			connectionGracePeriod = true;
			if (graceTimerRef) clearTimeout(graceTimerRef);
			graceTimerRef = setTimeout(() => {
				connectionGracePeriod = false;
			}, 1500);

			// Sync fallback: if neither IndexedDB nor WebSocket sync within 4s,
			// force-show the editor so the user never gets a permanent black screen,
			// on a page the server said this editor reads, from a copy that
			// holds a block: an editor bound to an empty tree writes its empty
			// paragraph into the shared document.
			if (syncFallbackRef) clearTimeout(syncFallbackRef);
			syncFallbackRef = setTimeout(() => {
				if (!isSynced && opened === page && mayShowKeptCopy(page, refusedReason)) {
					console.warn("[PageContent] Sync timeout — force-showing editor");
					isSynced = true;
				}
			}, 4000);

			// Subscribe to sync/connection state (store unsubscribe handles)
			unsubSynced = bound.isSynced.subscribe((synced) => {
				isSynced = synced;
				// Clear fallback timer once synced normally
				if (synced && syncFallbackRef) {
					clearTimeout(syncFallbackRef);
					syncFallbackRef = null;
				}
			});
			unsubRefused = bound.refused.subscribe((reason) => {
				refusedReason = reason;
			});
			unsubConnected = bound.isConnected.subscribe((connected) => {
				isConnected = connected;
				// End grace period early once connected
				if (connected) {
					connectionGracePeriod = false;
					if (graceTimerRef) clearTimeout(graceTimerRef);
				}
			});
		} catch (e) {
			// Ignore aborted fetches (cancelled by a newer loadPage call)
			if (e instanceof DOMException && e.name === "AbortError") return;
			if (e instanceof ApiError && e.status === 404) {
				error = "Page not found";
				return;
			}
			error = e instanceof Error ? e.message : "Failed to load page";
		} finally {
			loading = false;
		}
	}

	function scheduleSave() {
		if (saveTimeout) clearTimeout(saveTimeout);
		saveTimeout = setTimeout(() => {
			save();
		}, 1000);
	}

	// Watch for title changes and sync to stores immediately
	$effect(() => {
		if (pageData && title !== undefined) {
			const currentTitle = title.trim() || untitled("page");

			// Update the tab label at the top
			untrack(() => {
				onLabelChange?.(currentTitle);

				// Update the sidebar tree item locally for instant feedback
				if (pageData) {
					pagesStore.updatePageLocally(pageData.id, {
						title: currentTitle,
					});
				}
			});

			// Schedule the actual database save
			if (pageData && title !== pageData.title) {
				// Set typing state for title changes too
				isTyping = true;
				saveError = false;
				if (typingTimeout) clearTimeout(typingTimeout);
				typingTimeout = setTimeout(() => {
					isTyping = false;
				}, 1000);

				scheduleSave();
			}
		}
	});

	// A rename made elsewhere — the sidebar, a pin, a tab — reaches the open
	// page. Without this the heading kept the old title, and the next save
	// (an icon, a cover) sent it back and undid the rename. An unsaved edit
	// in the heading itself wins: the person is typing there.
	$effect(() => {
		const id = pageData?.id;
		if (!id) return;
		const stored = pagesStore.pages.find((p) => p.id === id)?.title;
		if (stored === undefined) return;
		untrack(() => {
			if (!pageData) return;
			if (stored === (title.trim() || untitled("page"))) return;
			if (title !== pageData.title) return;
			pageData.title = stored;
			title = stored;
		});
	});

	// An icon or color picked elsewhere (a tab, a pin, the sidebar) reaches
	// the heading, so the page, its tab and its pin show one icon. Without
	// this the heading kept the icon it loaded with, and the next title save
	// sent that old icon back over the new one.
	$effect(() => {
		const id = pageData?.id;
		if (!id) return;
		const stored = pagesStore.pages.find((p) => p.id === id);
		if (!stored) return;
		const storedIcon = stored.icon ?? null;
		const storedColor = stored.icon_color ?? null;
		untrack(() => {
			if (icon !== storedIcon) icon = storedIcon;
			if (iconColor !== storedColor) iconColor = storedColor;
		});
	});

	async function save() {
		if (!pageData || saving) return;

		// Clear typing state when saving starts
		isTyping = false;
		if (typingTimeout) clearTimeout(typingTimeout);

		saving = true;
		saveError = false;

		try {
			// Use store method - handles API call, cache invalidation, and sidebar refresh
			// NOTE: Content is NOT sent here - it's synced via Yjs WebSocket
			// The Yjs server handles debounced content persistence
			// The icon is not sent here: it is saved on its own when picked, so a
			// title save can't overwrite an icon changed in another window.
			await pagesStore.savePage(pageData.id, {
				title,
				cover_url: coverUrl,
			});

			// Update internal state to match saved title
			if (pageData) {
				pageData.title = title;
			}
		} catch (err) {
			console.error("Failed to save page:", err);
			saveError = true;
		} finally {
			saving = false;
		}
	}

	async function deletePage() {
		if (!pageData) return;

		try {
			// The store closes every tab showing the page, so there is nowhere
			// left to navigate: the tab beside it comes to the front, as on close.
			await pagesStore.removePage(pageData.id);
		} catch (err) {
			console.error("Failed to delete page:", err);
		}
	}

	function handleBackClick() {
		onNavigate?.("/page");
	}

	function handleTitleKeydown(e: KeyboardEvent) {
		if (e.key === "Enter") {
			e.preventDefault();
			// Focus the actual contenteditable element (not the container)
			const pmEditor = editorContainerEl?.querySelector(
				'[contenteditable="true"]',
			) as HTMLElement;
			pmEditor?.focus();
		}
	}

	async function copyMarkdown() {
		try {
			// Never the API's `content`, which can trail the page by the 2s
			// debounced save: the server's live copy of the page.
			const { markdown } = await getPageMarkdown(pageId);
			await navigator.clipboard.writeText(markdown);
			copied = true;
		} catch (err) {
			console.error("Failed to copy markdown:", err);
			toast.error("Your server couldn't give this page as markdown. Try again.");
		}
	}

	/**
	 * Print the page alone (`lib/document/print.ts`): the marks that set the
	 * rest of the app aside go on at `beforeprint`, which the browser's own
	 * Print fires too, so ⌘P and File > Print print the page as this does.
	 */
	async function printPage() {
		// Menus closing first, so none prints over the page.
		await tick();
		if (printRootEl) printThis(printRootEl);
		else window.print();
	}

	// A block page prints alone however it is printed.
	$effect(() => {
		if (!treeDoc) return;
		return printAlone(() => printRootEl ?? null);
	});
</script>

{#snippet iconPicker(close: () => void)}
	<IconPicker
		value={icon}
		onSelect={(value) => {
			icon = value;
			onIconChange?.(value);
			if (pageData) {
				pagesStore.updatePageLocally(pageData.id, { icon: value });
				void pagesStore.savePage(pageData.id, { icon: value }).catch((err) => {
					console.error("Failed to save page icon:", err);
					saveError = true;
				});
			}
		}}
		{close}
		color={iconColor}
		onColorSelect={(value) => {
			// Saved on its own rather than through `save()`: that path sends
			// the title and cover together, and picking a color shouldn't drag
			// a half-typed title to the server with it.
			iconColor = value;
			if (pageData) {
				pagesStore.updatePageLocally(pageData.id, { icon_color: value });
				void pagesStore.savePage(pageData.id, { icon_color: value });
			}
		}}
		label={identityOf(`/page/${pageId}`).title}
		fallback={kindIcon(`/page/${pageId}`)}
	/>
{/snippet}

{#snippet pageThreads()}
	{#if pageId}
		<PageProjects url={`/page/${pageId}`} bar />
	{/if}
{/snippet}

{#snippet topbar()}
	{#if pageData}
	<!-- Top bar: the projects (left) and the page's actions (right), one row -->
	<div class="page-topbar" class:scrolled={scrolled && !toolbar.inToolbar} class:in-toolbar={toolbar.inToolbar} data-print="hide" bind:this={topbarEl}>
	<!-- The projects this page is in: the page's "where it lives", in
	     the corner a chat says it. -->
	{#if pageId && !phoneTitle.inBar}
		<PageProjects url={`/page/${pageId}`} />
	{/if}
	<PageToolbar
		{finding}
		contents={!railShown && treeNav && outline.length > 1
			? outline.map((h) => ({ label: h.text, go: () => treeNav?.scrollTo(h) }))
			: null}
		{copied}
		{pageId}
		{format}
		{isShared}
		referencesActive={showReferences}
		onToggleReferences={toggleReferences}
		onShare={() => (sharing = true)}
		onCopyMarkdown={copyMarkdown}
		counts={treeDoc ? { words: wordCount, characters: charCount, links: linkCount } : null}
		onViewMarkdown={format === "tree" ? () => (viewingMarkdown = true) : undefined}
		onPrint={format === "tree" && canPrint ? printPage : undefined}
		onDelete={deletePage}
		layout={layoutFor === pageId ? { paper, column_count: columnCount, masthead } : null}
		onLayout={saveLayout}
	/>
	</div>
	{/if}
{/snippet}

<Page padding="none" scrollable={false}>
	{#if loading}
		<div class="flex items-center justify-center h-full">
			<Icon icon="mynaui:spinner" width="20" class="spin" />
		</div>
	{:else if error}
		<div class="mx-auto p-4" style:max-width={width.css}>
			<div
				class="p-4 bg-error-subtle border border-error rounded-lg text-error"
			>
				{error}
			</div>
			<div class="mt-4">
				<Button variant="secondary" onclick={handleBackClick}>Back to Pages</Button>
			</div>
		</div>
	{:else if pageData}
		<div class="page-layout" class:under-phone-bar={phoneTitle.inBar}>
			{#if !toolbar.inToolbar}
				{@render topbar()}
			{/if}

			<!-- Body: scrollable editor + optional References rail -->
			<div class="page-body">
			<!-- The scroller in a frame that holds still, so the headings rail
			     stands beside the column while the page moves. -->
			<div class="page-scroll-frame" bind:clientWidth={frameWidth}>
			<!-- Main Content Area -->
			<div
				class="page-content"
				class:prose--article={pageDisplay.article}
				class:on-sheet={width.width === "sheet" || onPaper}
				bind:this={printRootEl}
				onscroll={(e) => (scrolled = e.currentTarget.scrollTop > 0)}
				style:--prose-family={pageDisplay.fontFamily}
				style:--prose-size={pageDisplay.fontSize}
				style:--prose-lh={pageDisplay.lineHeight}
				style:--prose-scale={pageDisplay.scale}
			>
				<!-- Cover Image - above title, full bleed -->
				{#if coverUrl}
					<PageCoverImage
						{coverUrl}
						moves={coverMoves}
						ongone={settleHeader}
						onChangeCover={() => (showCoverPicker = true)}
						onRemoveCover={() => {
							coverLeaving = coverMoves;
							coverUrl = null;
							save();
						}}
					/>
				{/if}

				<div
					class="page-inner"
					bind:clientWidth={columnWidth}
					class:width-sheet={width.width === "sheet" || onPaper}
					class:paper-letter={paper === "letter"}
					class:two-columns={onPaper && columnCount === 2}
					class:paper-a4={paper === "a4"}
					class:on-paper={onPaper}
					class:has-masthead={!!shownMasthead}
					style:max-width={width.width === "sheet" || onPaper ? undefined : width.css}
					class:prose--marks-inline={marksInline}
				>
					{#if shownMasthead && pageData}
						{#key pageId}
							<PageMasthead masthead={shownMasthead} part="top" writtenAt={pageData.created_at} {onPaper} />
						{/key}
					{/if}
					<!-- Header -->
					<div bind:this={headerEl} class="page-header" class:covered={(!!coverUrl || coverLeaving) && !!icon}>
						<!-- Add an icon or a cover, over the title as the pointer
						     nears it. The cover's picker opens here for a change
						     too (PageCoverImage), so its trigger always renders. -->
						<div class="page-adders" data-print="hide">
							{#if !icon}
								<Popover bind:open={showIconPicker} placement="bottom-start">
									{#snippet trigger({ toggle })}
										<button
											class="page-adder"
											class:is-open={showIconPicker}
											onclick={toggle}
											aria-haspopup="dialog"
											aria-expanded={showIconPicker}
										>
											<Icon icon="mynaui:smile" width="14" />
											Add icon
										</button>
									{/snippet}
									{#snippet children({ close })}
										{@render iconPicker(close)}
									{/snippet}
								</Popover>
							{/if}
							<Popover bind:open={showCoverPicker} placement="bottom-start">
								{#snippet trigger({ toggle })}
									<button
										class="page-adder"
										class:hidden-adder={!!coverUrl}
										class:is-open={showCoverPicker}
										onclick={toggle}
										aria-haspopup="dialog"
										aria-expanded={showCoverPicker}
										tabindex={coverUrl ? -1 : 0}
									>
										<Icon icon="mynaui:image" width="14" />
										Add cover
									</button>
								{/snippet}
								{#snippet children({ close })}
									<CoverImagePicker
										value={coverUrl}
										onSelect={(url) => {
											coverUrl = url;
											save();
										}}
										{close}
									/>
								{/snippet}
							</Popover>
						</div>
						{#if icon}
							<Popover placement="bottom-start">
								{#snippet trigger({ toggle })}
									<button
										onclick={toggle}
										class="page-icon-btn"
										title="Change icon"
									>
										{#if icon && icon.includes(":")}
											<Icon
												{icon}
												width="24"
												style={iconColor ? `color: ${accentCss(iconColor)}` : undefined}
											/>
										{:else if icon}
											<span class="page-icon-emoji"
												>{icon}</span
											>
										{/if}
									</button>
								{/snippet}
								{#snippet children({ close })}
									{@render iconPicker(close)}
								{/snippet}
							</Popover>
						{/if}
						<!-- A default title is shown muted and selected on focus, so the
						     first keystroke names the page. -->
						<textarea
							bind:value={title}
							placeholder="Untitled"
							class:untitled={isUntitled(title, "page")}
							onfocus={(e) => {
								if (isUntitled(title, "page")) e.currentTarget.select();
							}}
							onkeydown={handleTitleKeydown}
							rows="1"
							class="page-title-input"
						></textarea>
					</div>
					{#if shownMasthead && pageData}
						{#key pageId}
							{@const id = pageId}
							<PageMasthead
								masthead={shownMasthead}
								part="below"
								writtenAt={pageData.created_at}
								{onPaper}
								editable={!refusedReason}
								onAbstract={(text) =>
									shownMasthead ? saveLayout({ masthead: { ...shownMasthead, abstract: text || undefined } }, id) : Promise.resolve(false)}
							/>
						{/key}
					{/if}

					<!-- Editor area: overlay pattern to avoid destroying the editor -->
					<div class="page-editor-area" bind:this={editorContainerEl}>
						{#if refusedReason}
							<p class="editor-refused" role="alert" data-print="hide">{refusedReason}</p>
						{/if}
						{#if !opened || stillLoading(opened, isSynced, refusedReason) || (treeDoc && isSynced && !$converterSettled)}
							<div class="editor-loading" data-print="hide">
								<Icon
									icon="mynaui:spinner"
									width="16"
									class="spin"
								/>
								<span>Loading document...</span>
							</div>
						{/if}
						{#if treeDoc && isSynced && $converterSettled}
							{#key pageId}
								<DocumentEditor
									doc={treeDoc}
									{pageId}
									pageTitle={title}
									article={pageData?.kind === "article"}
									editable={!treeDoc.readOnly && !refusedReason}
									sheet={width.width === "sheet"}
									ai={treeAiDriver}
									findHost={topbarEl}
									onFindOpen={(open) => (finding = open)}
									placeholder="Start writing, or press / for commands…"
									onDocChange={handleDocChange}
									onOutline={(h) => (outline = h)}
									onOutlineNav={(nav) => (treeNav = nav)}
								/>
							{/key}
						{:else if opened?.format === "markdown"}
							<p class="editor-refused" role="status">{MARKDOWN_READ_ONLY}</p>
							<MarkdownView {pageId} hint={null} />
						{/if}
					</div>
				</div>
			</div>

			{#if railShown && treeNav}
				{@const nav = treeNav}
				<div class="page-rail" data-print="hide">
					<Rail
						items={railHeadings}
						scroller={nav.scroller}
						topOf={(item) => nav.topOf(item.heading)}
						go={(item) => nav.scrollTo(item.heading)}
						side="right"
						label="Headings on this page"
					/>
				</div>
			{/if}
			</div>

			{#if showReferences}
				<ReferencesPanel
					{backlinks}
					loading={backlinksLoading}
					onOpen={openReference}
					onClose={() => (showReferences = false)}
				/>
			{/if}
			</div>

			<!-- Said only when there is something to act on: a block page's, which is edited here -->
			{#if treeDoc && !status.inToolbar}
			<PageStatusNote {isConnected} {saveError} {connectionGracePeriod} />
			{/if}
		</div>
	{/if}
	{#if pageId && treeDoc}
		<Modal open={viewingMarkdown} onClose={() => (viewingMarkdown = false)} title="Markdown" width="lg">
			<MarkdownView {pageId} ydoc={treeDoc.ydoc} />
		</Modal>
	{/if}
	{#if pageId}
		<ShareSheet
			open={sharing}
			producer={{ kind: "page", id: pageId }}
			onClose={() => {
				sharing = false;
				void refreshShared();
			}}
		/>
	{/if}
</Page>

<style>
	/* Page Layout - flex column to pin status bar at bottom */
	.page-layout {
		position: relative;
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
	}
	/* On the phone the page's bar is the shell's, which floats over the top
	   of the view, so the page starts a little lower to clear it. */
	.page-layout.under-phone-bar {
		padding-top: 20px;
	}

	/* Three columns: the projects, an empty middle, the page's actions (or
	   find, docked in their place). Its bottom edge shows once the page
	   scrolls from its top, so text passing under the bar meets a line
	   instead of being cut mid-line. */
	.page-topbar {
		position: relative;
		display: grid;
		grid-template-columns: 1fr auto 1fr;
		align-items: center;
		z-index: var(--z-sticky);
		border-bottom: 1px solid transparent;
		transition: border-color var(--motion-hover-out) var(--ease-premium);
	}
	/* In the action toolbar: one row at the toolbar's end. */
	.page-topbar.in-toolbar {
		display: flex;
		gap: 8px;
		border-bottom: none;
	}
	.page-topbar.scrolled {
		border-bottom-color: var(--color-border-subtle, var(--color-border));
	}
	/* Each in its column of the one row: with a column alone, the grid
	   places items in source order, and an item asking for a column behind
	   the last one placed falls to a new row. */
	.page-topbar :global(.page-projects) {
		grid-row: 1;
		grid-column: 1;
		justify-self: start;
		max-width: 100%;
	}
	.page-topbar :global(.page-toolbar) {
		grid-row: 1;
		grid-column: 3;
	}

	/* Body - editor + optional references rail, side by side */
	.page-body {
		flex: 1;
		display: flex;
		min-height: 0;
		overflow: hidden;
	}

	.page-scroll-frame {
		position: relative;
		flex: 1;
		display: flex;
		min-width: 0;
	}

	/* The rail places itself against the frame's right edge (Rail.svelte). */
	.page-rail {
		display: contents;
	}

	/* Main Content Area - scrollable */
	/* Room over the title for Add icon and Add cover, clear of the page bar. */
	.page-content {
		flex: 1;
		min-width: 0;
		overflow-y: auto;
		padding: 3rem var(--reading-gutter) 4rem;
	}

	.page-inner {
		margin: 0 auto;
		transition: max-width 0.2s ease-out;
	}

	/* The A4 sheet, title and all: 210 mm wide with 20 mm margins, as it
	   prints. The block editor's own sheet (`.doc-page-view`) folds into it,
	   so the title is not left outside the page it heads. */
	.page-inner.width-sheet {
		box-sizing: border-box;
		max-width: 210mm;
		min-height: 297mm;
		padding: 20mm;
		background: var(--color-page);
		box-shadow:
			0 1px 2px rgba(0, 0, 0, 0.06),
			0 8px 28px rgba(0, 0, 0, 0.06);
	}
	/* The sheet lies on a gray ground, as a page on a desk. */
	.page-content.on-sheet {
		background: var(--color-surface-elevated);
	}

	/* US Letter: 8.5 by 11 inches, with the same margins. */
	.page-inner.width-sheet.paper-letter {
		max-width: 8.5in;
		min-height: 11in;
	}


	/* A report reads as a paper: its text in the article's serif, whatever
	   face this device picked for pages, and its title centered between its
	   running head and byline. */
	/* The editor sets the device's face on its own root, so the report's is
	   set again on the document inside it. */
	.page-inner.has-masthead :global(.ProseMirror) {
		--prose-family: var(--md-article-family);
		--prose-size: var(--md-article-size);
		--prose-lh: var(--md-article-lh);
		font-family: var(--md-article-family);
		font-size: var(--md-article-size);
		line-height: var(--md-article-lh);
	}
	.page-inner.has-masthead .page-title-input {
		text-align: center;
	}
	/* On paper a report's title sits flush left, as a journal sets it. */
	.page-inner.has-masthead.on-paper .page-title-input {
		text-align: left;
	}

	.page-inner.width-sheet :global(.doc-page-view) {
		width: auto;
		min-height: 0;
		padding: 0;
		border: none;
	}

	@media (max-width: 230mm) {
		.page-inner.width-sheet {
			padding: 16px;
			box-shadow: none;
			min-height: 0;
		}
		.page-content.on-sheet {
			background: var(--color-background);
		}
		.page-inner.width-sheet.paper-letter {
			min-height: 0;
		}
	}

	/* Page Header: a step of room under the title, which stays a clear size
	   above the page's own first heading (36px over --md-h1-size, 26px at
	   medium text and 29px at large). */
	.page-header {
		position: relative;
		display: flex;
		align-items: flex-start;
		gap: 12px;
		margin-bottom: 1rem;
	}

	/* Add icon and Add cover: hung above the title, so the title never moves,
	   and shown as the pointer comes over the title, a key reaches them, or
	   their picker is open. The buttons fade, not the row, because each
	   picker opens inside the row and would fade with it. Faded, they take
	   no clicks. On a screen with no hover they stay, faint. */
	.page-adders {
		position: absolute;
		bottom: 100%;
		left: 0;
		display: flex;
		gap: 4px;
		padding-bottom: 4px;
		/* Over a cover, the row takes no clicks until it shows. Its padding
		   then bridges the title to the buttons, so the hover holds. */
		pointer-events: none;
	}

	.page-header:hover .page-adders,
	.page-adders:has(.is-open) {
		pointer-events: auto;
	}

	.page-adder {
		opacity: 0;
		pointer-events: none;
		transition:
			opacity var(--motion-hover-out) var(--ease-premium),
			background var(--motion-hover-out) var(--ease-premium);
	}

	.page-header:hover .page-adder,
	.page-adder:focus-visible,
	.page-adder.is-open {
		opacity: 1;
		pointer-events: auto;
		transition-duration: var(--motion-hover-in);
	}

	@media (hover: none) {
		.page-adder {
			opacity: 0.7;
			pointer-events: auto;
		}
	}

	.page-adder {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: 26px;
		padding: 0 8px;
		border: none;
		border-radius: var(--radius-md);
		background: none;
		font-size: 13px;
		color: var(--color-foreground-subtle);
		cursor: pointer;
	}

	.page-adder:hover {
		background: var(--hover-bg);
		color: var(--color-foreground-muted);
	}

	/* The page has a cover: the button stays only as the anchor its picker
	   opens from when the cover asks for a change. */
	.page-adder.hidden-adder {
		visibility: hidden;
	}

	/* 400, and it must stay equal to the shared copy's title (normal weight,
	   in api/publish_page.rs) or the same page reads differently to its author
	   and its reader.
	   The 500 was never drawn either way: the serif ships one cut and the request
	   resolves back to the regular in silence (agents/build/design.md, "Type"). At
	   36px, the page title's size on the type scale (agents/build/design.md),
	   in full ink above the body the title leads the document. */
	.page-title-input {
		flex: 1;
		font-family: var(--font-serif, Georgia, serif);
		font-size: var(--text-title);
		font-weight: 400;
		line-height: 1.2;
		color: var(--color-foreground);
		background: transparent;
		border: none;
		outline: none;
		/* A textarea clips to its box, and the serif's descenders (the p of
		   "page") and accents reach past a 1.2 line. The padding makes room
		   for them and the margin takes it back, so the title sits where it
		   would with none. */
		padding: 0.1em 0 0.25em;
		margin: -0.1em 0 -0.25em;
		resize: none;
		field-sizing: content;
	}

	.page-title-input::placeholder {
		color: var(--color-foreground-subtle);
	}

	.page-title-input.untitled {
		color: var(--color-foreground-subtle);
	}

	/* Page Icon Button */
	/* The icon is a paper tile, as a thread's is: beside the title, or with a
	   cover half over the cover's bottom edge, ringed in the page's ground. */
	.page-icon-btn {
		display: flex;
		align-items: center;
		justify-content: center;
		flex-shrink: 0;
		width: 44px;
		height: 44px;
		padding: 0;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		background: var(--color-page);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}

	.page-icon-btn:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}

	.page-icon-emoji {
		font-size: 1.5rem;
		line-height: 1;
	}

	.page-header.covered {
		flex-direction: column;
		align-items: flex-start;
	}

	.page-header.covered .page-icon-btn {
		position: relative;
		z-index: 1;
		width: 48px;
		height: 48px;
		margin-top: -24px;
		outline: 3px solid var(--color-page);
	}

	/* With an icon the cover meets the title block, and the tile hangs over its edge. */
	.page-content:has(.page-header.covered) :global(.cover-image-wrapper) {
		margin-bottom: 0;
	}

	/* Bold in a page is a step heavier than in a chat reply (500). Avenir
	   has no 600, so this draws its Bold, 700. */
	.page-content {
		--prose-strong-weight: 600;
	}

	/* Editor Area */
	.page-editor-area {
		min-height: 300px;
		position: relative;
	}

	/* Editor Loading State - shown while Yjs syncs */
	.editor-loading {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 2rem 0;
		color: var(--color-foreground-muted);
		font-size: 13px;
	}

	.editor-refused {
		margin: 0;
		padding: 1rem 0;
		color: var(--color-foreground-muted);
		font-size: 13px;
	}

	/* Print (block pages, `lib/document/print.ts`): the page alone. What is not the page's
	   scroller or a box around it is set aside, and each box around it lets
	   it run onto as many sheets as it needs instead of clipping it to one. */
	@media print {
		[data-print="hide"],
		:global([data-print-off]) {
			display: none !important;
		}

		:global([data-print-chain]),
		.page-content:global([data-print-root]) {
			display: block !important;
			position: static !important;
			overflow: visible !important;
			height: auto !important;
			min-height: 0 !important;
			max-height: none !important;
			width: auto !important;
			max-width: none !important;
			margin: 0 !important;
			padding: 0 !important;
			border: none !important;
			background: none !important;
			transform: none !important;
		}

		.page-title-input {
			color: black;
		}

		/* Each sheet prints on its own size (named pages, document.css). */
		.page-inner.paper-a4 {
			page: a4-sheet;
		}
		.page-inner.paper-letter {
			page: letter-sheet;
		}

		/* Two columns, as a journal sets them: the masthead and title across
		   the sheet, the text in two columns under them. Only on paper, where
		   the sheets break the columns; on screen the sheet has no end, so the
		   text would run down one very tall column first. A figure, a table or
		   a code block is kept whole. */
		.page-inner.two-columns :global(.ProseMirror) {
			column-count: 2;
			column-gap: 8mm;
		}
		.page-inner :global(.ProseMirror > :is(.doc-widget, table, pre, .tableWrapper)) {
			break-inside: avoid;
		}

		/* Paper has its own margins (`@page`, document.css). */
		.page-inner.width-sheet,
		.page-inner.width-sheet.paper-letter {
			max-width: none;
			min-height: 0;
			padding: 0;
			box-shadow: none;
		}
		.page-content.on-sheet {
			background: none;
		}
	}
</style>
