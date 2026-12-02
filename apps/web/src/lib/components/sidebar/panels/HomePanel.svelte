<script lang="ts">
	/**
	 * The Home panel — the sidebar's ground, which is what it shows most of
	 * the time, because talking to the box is what most sessions are. It was
	 * the Chats panel until it held pages, projects and skills too; a user
	 * reads the panel's title as the name of the place, and "Chats" over a
	 * list of projects was the room named after one of its contents.
	 *
	 * Doors first, then groups, and the order is the order of reach:
	 *
	 *   doors     Create, Inbox, Pages, Wiki, Bookmarks. The verb,
	 *             then the places. Each place is one row that opens its
	 *             overview; none of them lists its contents here. Search is
	 *             not a door: it is the ⌘K palette, reached from anywhere.
	 *             Pages carries a `+` on hover: the word is the list, the
	 *             plus is the new one. Tasks and threads are in the Inbox.
	 *   Projects  every active project, in your order. A project row takes a
	 *             dropped row or tab, which files it there.
	 *   Pinned    what you chose to keep (Pin in a row's or tab's menu), in
	 *             the order you pinned it. Hidden while empty.
	 *   Recents   chats in no thread and pages, blended by when they last
	 *             changed or you last opened them, newest first, as many as
	 *             fit (sidebar/recents). Anything pinned is left out.
	 *             When there are more, "See all" ends the list. One group:
	 *             splitting off "Today" cost a heading and a fold for a
	 *             calendar fact nobody navigated by. The head's filter
	 *             narrows it to one kind, and the label says which.
	 *
	 * Every group folds, and its fold is remembered (`sidebarZones`): a folded
	 * group is a statement about how you want the column to look, not a place
	 * you went. A group with nothing in it is not drawn at all.
	 *
	 * Rows reveal their controls on hover rather than carrying them always: a
	 * column of twenty rows with forty buttons is a toolbar, not a list.
	 *
	 * A project cannot hold a project. The server refuses it and the menus
	 * never offer it.
	 */
	import { onMount, tick, untrack } from 'svelte';
	// crossfade has no reduced-motion version; `moving()` below stills it.
	import { crossfade } from 'svelte/transition';
	import { modifierHint } from '$lib/stores/modifierHint.svelte';
	import { isAppleKeyboard } from '$lib/utils/platform';
	import { flip, slide } from '$lib/utils/transitions';
	import { reducedMotion } from '$lib/stores/motion.svelte';
	import { easePremium, motionMs } from '$lib/utils/motion';
	import { chatSessions, type ChatSession } from '$lib/stores/chatSessions.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { pagesStore } from '$lib/stores/pages.svelte';
	import { sidebarDoors, type DoorId } from '$lib/stores/sidebarDoors.svelte';
	import { sidebarState } from '$lib/stores/sidebarState.svelte';
	import { chatActivity } from '$lib/stores/chatActivity.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { prefetchOnHover } from '$lib/tabs/prefetch';
	import { sidebarZones } from '$lib/stores/sidebarZones.svelte';
	import { contextMenu, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { deleteChat, threadState, type PageSummary, type ProjectSummary } from '$lib/api/client';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { newThreadDialog } from '$lib/stores/newThread.svelte';
	import { newTaskDialog } from '$lib/stores/newTask.svelte';
	import { memberIcon, memberName, openProject } from '$lib/utils/projectActions';
	import { renameRef, ownedRef, untitled, isUntitled, identityOf } from '$lib/refs/identity.svelte';
	import {
		loadRecentSources,
		recentRows,
		RECENT_KIND_LABEL,
		type RecentKind,
		type RecentRow,
	} from '$lib/sidebar/recents.svelte';
	import ThinkingMark from '$lib/components/ThinkingMark.svelte';
	import { getProjectMenuItems } from '$lib/utils/contextMenuItems';
	import { pinsStore } from '$lib/stores/pins.svelte';
	import { pinMenuItem } from '$lib/pins/pinAction';
	import type { Pin } from '$lib/api/client';
	import { newPage as makePage, createMenuItems } from '$lib/utils/newActions';
	import { notifyTrashed, routeIfOpen } from '$lib/utils/toasts';
	import { toast } from 'svelte-sonner';
	import {
		droppedRefUrl,
		fileIntoProject,
		isRefDrag,
		openProjects,
		projectRowMenuItems,
		projectMemberUrl,
		startRefDrag,
		setMentionDrag,
	} from '$lib/utils/projectActions';
	import { dndManager, PROJECT_DROP_ATTR } from '$lib/stores/dndManager.svelte';
	import AtlasIcon from '../AtlasIcon.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import { ROW_GLYPH_PX, ROW_GLYPH_STROKE } from '$lib/components/sidebar/AtlasIcon.svelte';
	import { openMenuItems } from '$lib/utils/openMenuItems';

	const RECENTS_CAP = 10;

	// ── what is where ──────────────────────────────────────────────────────

	const projects = $derived(projectStore.projects);

	// ── threads ────────────────────────────────────────────────────────────
	// Every active thread, in your order (sort_order). One opens at a time to
	// show what is in it, newest first. A thread row takes a dropped row or
	// tab: a chat moves there (it lives in one thread), anything else is
	// added, and dragged from another thread's rows it moves unless Alt is
	// held. Threads move by drag or by Alt and an arrow.
	const activeThreads = $derived(projects.filter((p) => threadState(p) === 'active'));
	// While ⌘ is held, each of the first nine threads shows the number that
	// opens it (⌘1 to ⌘9, registered in the app layout): its name slides up
	// and out, the number slides up and in.
	const numbersShown = $derived(modifierHint.visible);
	const modKey = isAppleKeyboard ? '⌘' : 'Ctrl ';
	const THREAD_CHILDREN = 3;
	function readOpenThread(): string | null {
		try {
			return localStorage.getItem('sidebar-open-thread');
		} catch {
			return null;
		}
	}
	let openThreadId = $state<string | null>(readOpenThread());
	/** The thread that was open before this one. Its rows stay in place while it folds shut. */
	let closingThreadId = $state<string | null>(null);
	function toggleThread(id: string) {
		closingThreadId = openThreadId;
		openThreadId = openThreadId === id ? null : id;
		try {
			if (openThreadId) localStorage.setItem('sidebar-open-thread', openThreadId);
			else localStorage.removeItem('sidebar-open-thread');
		} catch {
			// Not kept in a private window; the sidebar still works.
		}
		if (openThreadId) void projectStore.get(openThreadId).catch((e) => console.error('[HomePanel] thread load failed:', e));
	}
	$effect(() => {
		const id = openThreadId;
		if (id && !projectStore.getCached(id)) void projectStore.get(id).catch(() => {});
	});
	/** What an open thread shows: the things in it, most recent first. A chat is as recent as its last message. */
	function threadChildren(id: string): { url: string; title: string; icon: string }[] {
		const d = projectStore.getCached(id);
		if (!d) return [];
		const chats = new Map((d.chats ?? []).map((c) => [`/chat/${c.id}`, c]));
		return d.items
			.map((i) => {
				const chat = chats.get(i.url);
				return {
					url: i.url,
					title: chat ? chat.title || 'Untitled chat' : memberName(i),
					icon: chat ? 'atlas:chats' : memberIcon(i.url),
					at: chat?.last_message_at ?? i.added_at,
				};
			})
			.sort((a, b) => b.at.localeCompare(a.at));
	}
	let draggingThreadId = $state<string | null>(null);
	let threadGap = $state<number | null>(null);
	let threadsInner: HTMLDivElement | undefined = $state();
	// Where each row sat when the drag began. The rows part while you drag,
	// so the gap is read against these places; reading it against the moving
	// rows would chase the cursor.
	let dragSlots: { top: number; height: number }[] = [];
	function captureSlots() {
		const inner = threadsInner;
		if (!inner) return void (dragSlots = []);
		const box = inner.getBoundingClientRect();
		dragSlots = [...inner.querySelectorAll<HTMLElement>(':scope > .row-slot')].map((el) => {
			const r = el.getBoundingClientRect();
			return { top: r.top - box.top + inner.scrollTop, height: r.height };
		});
	}
	function gapAt(clientY: number): number {
		const inner = threadsInner;
		if (!inner) return 0;
		const y = clientY - inner.getBoundingClientRect().top + inner.scrollTop;
		return dragSlots.filter((s) => s.top + s.height / 2 < y).length;
	}
	/** How far row `i` stands aside so the row in hand shows where it will land. */
	function partShift(i: number): number {
		if (draggingThreadId === null || threadGap === null || !dragSlots.length) return 0;
		const from = activeThreads.findIndex((x) => x.id === draggingThreadId);
		if (from < 0) return 0;
		const to = from < threadGap ? threadGap - 1 : threadGap;
		const h = (k: number) => dragSlots[k]?.height ?? 0;
		if (i === from) {
			let d = 0;
			for (let k = from + 1; k <= to; k++) d += h(k);
			for (let k = to; k < from; k++) d -= h(k);
			return d;
		}
		if (from < i && i <= to) return -h(from);
		if (to <= i && i < from) return h(from);
		return 0;
	}
	function dropThread(e: DragEvent) {
		if (draggingThreadId === null) return;
		e.preventDefault();
		const from = activeThreads.findIndex((x) => x.id === draggingThreadId);
		const gap = threadGap;
		draggingThreadId = null;
		threadGap = null;
		if (from >= 0 && gap !== null) moveThread(from, from < gap ? gap - 1 : gap);
	}
	let threadDropTarget = $state<string | null>(null);
	/** A child row in the air: which thread it came from, so a drop elsewhere moves it. */
	let childFrom: { thread: string; url: string } | null = null;
	function moveThread(from: number, to: number) {
		const ids = activeThreads.map((t) => t.id);
		if (from < 0 || from >= ids.length || to < 0 || to >= ids.length) return;
		const [id] = ids.splice(from, 1);
		ids.splice(to, 0, id);
		projectStore.reorder(ids).catch(() => toast.error("Your server couldn't move that project. Try again"));
	}
	async function dropOnThread(e: DragEvent, t: ProjectSummary) {
		threadDropTarget = null;
		const url = droppedRefUrl(e);
		if (!url) return;
		e.preventDefault();
		const from = childFrom;
		childFrom = null;
		await fileIntoProject(t, url);
		if (from && from.thread !== t.id && from.url === url && !e.altKey && !url.startsWith('/chat/')) {
			await projectStore.removeItem(from.thread, url).catch((err) => console.error('[HomePanel] move failed:', err));
		}
	}

	// A Recent row in the air, dimmed in its place like a door.
	let draggingRecent = $state<string | null>(null);

	// ── one drag at a time ─────────────────────────────────────────────────
	// The browser takes its picture of a dragged row after dragstart returns.
	// The row wears its lifted look for that moment (liftRow), and the next
	// task takes it off so the dimmed source shows instead.
	let dragSource: HTMLElement | null = null;
	let liftTimer: ReturnType<typeof setTimeout> | undefined;
	// The browser keeps the row's :hover from when the drag began until the
	// pointer next moves, which can be well after the drop. Rows ignore hover
	// until then (`.stale-hover`).
	let staleHover = $state(false);

	function liftRow(e: DragEvent) {
		const row = e.currentTarget as HTMLElement;
		clearTimeout(liftTimer);
		dragSource?.classList.remove('lifting');
		dragSource = row;
		row.classList.add('lifting');
		staleHover = true;
		liftTimer = setTimeout(() => row.classList.remove('lifting'));
	}

	/** Every mark a drag left: the line, the tint, the dimming. */
	function endDrag() {
		clearTimeout(liftTimer);
		cancelAnimationFrame(doorLeaveFrame);
		if (dragSource) {
			dragSource.classList.remove('lifting');
			// Pressing a row to drag it focused it, and a focused row shows its
			// controls. A pointer's focus is not worth keeping; a keyboard's is.
			if (dragSource.matches(':focus:not(:focus-visible)')) dragSource.blur();
		}
		dragSource = null;
		draggingDoorId = null;
		draggingRecent = null;
		doorGap = null;
	}

	$effect(() => {
		const start = (e: DragEvent) => {
			if (!isRefDrag(e)) return;
			dragSource ??= e.target instanceof HTMLElement ? e.target : null;
		};
		// A source row that unmounted mid-drag gets its dragend, if the browser
		// sends one at all, outside the document. No pointer events fire during
		// a native drag, so the first one after it ends clears what was left.
		const moved = () => {
			if (staleHover) staleHover = false;
			if (dragSource && !dragSource.isConnected) endDrag();
		};
		document.addEventListener('dragstart', start);
		document.addEventListener('dragend', endDrag);
		document.addEventListener('drop', endDrag);
		document.addEventListener('pointermove', moved, { passive: true });
		document.addEventListener('pointerdown', moved, { passive: true });
		return () => {
			document.removeEventListener('dragstart', start);
			document.removeEventListener('dragend', endDrag);
			document.removeEventListener('drop', endDrag);
			document.removeEventListener('pointermove', moved);
			document.removeEventListener('pointerdown', moved);
			endDrag();
		};
	});

	// Leaving the doors takes the line away a frame later, unless a dragover
	// inside them comes first. dragleave fires on every child boundary, and
	// WebKit can report its relatedTarget as null even then, so clearing at
	// once made the line blink between rows.
	let doorLeaveFrame = 0;
	// The page list is loaded by the rooms that show pages; this panel is
	// mounted before any of them, so it asks once. The store dedupes nothing,
	// hence the guard on both the list and the in-flight flag.
	if (!pagesStore.pages.length && !pagesStore.pagesLoading) pagesStore.loadPages();

	// Recent: chats, pages, projects and skills, newest first
	// (sidebar/recents).
	loadRecentSources();
	const recentsLive = $derived(recentRows({ sidebar: true }));

	// While the pointer or the keyboard is in the sidebar, Recent keeps the
	// order it had when you arrived: opening a row moves it to the top a few
	// seconds later, and a list that reorders while you click down it moves
	// the row you were reaching for. Something new still joins at the top.
	// Leave the sidebar and the order catches up, with the rows sliding.
	let heldOrder = $state<Map<string, number> | null>(null);
	const recents = $derived.by(() => {
		const held = heldOrder;
		if (!held) return recentsLive;
		return [...recentsLive].sort((a, b) => (held.get(a.url) ?? -1) - (held.get(b.url) ?? -1));
	});

	$effect(() => {
		const column = spacerEl?.closest<HTMLElement>('.sidebar-column');
		if (!column) return;
		const hold = () => {
			if (!heldOrder) heldOrder = new Map(untrack(() => recentsLive).map((r, i) => [r.url, i]));
		};
		const release = () => {
			// focusout fires before focus lands on its next element.
			setTimeout(() => {
				if (!column.matches(':hover') && !column.contains(document.activeElement)) heldOrder = null;
			});
		};
		column.addEventListener('pointerenter', hold);
		column.addEventListener('pointerleave', release);
		column.addEventListener('focusin', hold);
		column.addEventListener('focusout', release);
		return () => {
			column.removeEventListener('pointerenter', hold);
			column.removeEventListener('pointerleave', release);
			column.removeEventListener('focusin', hold);
			column.removeEventListener('focusout', release);
		};
	});

	// What Recent shows: every kind, or one. Remembered per browser, like a
	// fold, because it says how you want the column to look.
	type RecentFilter = 'all' | RecentKind;
	const RECENT_FILTERS: { id: RecentFilter; label: string; plural: string; seeAll: () => void }[] = [
		{ id: 'all', label: 'Everything', plural: 'things', seeAll: () => openAllChats() },
		{ id: 'chat', label: 'Chats', plural: 'chats', seeAll: () => openAllChats() },
		{ id: 'page', label: 'Pages', plural: 'pages', seeAll: () => openPages() },
	];
	const RECENT_FILTER_KEY = 'virtues-sidebar-recent-filter';
	let recentFilter = $state<RecentFilter>(readRecentFilter());
	const filterDef = $derived(RECENT_FILTERS.find((f) => f.id === recentFilter) ?? RECENT_FILTERS[0]);

	function readRecentFilter(): RecentFilter {
		try {
			const v = localStorage.getItem(RECENT_FILTER_KEY);
			return RECENT_FILTERS.some((f) => f.id === v) ? (v as RecentFilter) : 'all';
		} catch {
			return 'all';
		}
	}

	function setRecentFilter(next: RecentFilter) {
		// A different set of rows, not a change to this one: swap without motion.
		holdMotion();
		recentFilter = next;
		try {
			localStorage.setItem(RECENT_FILTER_KEY, next);
		} catch {
			// Storage can be blocked; the filter still applies until reload.
		}
	}

	// Sites are out of the sidebar for now, Recent included.
	const recentsFiltered = $derived(
		recentFilter === 'all' ? recents.filter((r) => r.kind !== 'skill') : recents.filter((r) => r.kind === recentFilter),
	);
	// The sidebar does not scroll. Recent shows as many whole rows as fit
	// below the doors and threads, up to RECENTS_CAP, and "See all" takes a row
	// when some are left out. A shorter window shows fewer recents.
	let recentZoneEl: HTMLDivElement | undefined = $state();
	let recentRoom = $state(Infinity);
	const recentFit = $derived.by(() => {
		const all = Math.min(RECENTS_CAP, recentsFiltered.length);
		if (recentRoom >= all) return all;
		// "See all" stands where the last row would.
		return Math.max(0, recentRoom - 1);
	});
	const recentsShown = $derived(recentsFiltered.slice(0, recentFit));
	const recentsMore = $derived(recentsFiltered.length > recentFit);

	/** Gap between two rows (UnifiedSidebar `.sidebar-expandable-inner`). */
	const ROW_GAP_PX = 2;
	$effect(() => {
		const zone = recentZoneEl;
		const body = zone?.closest<HTMLElement>('.panel-body');
		if (!zone || !body) return;
		const measure = () => {
			const rows = zone.querySelector<HTMLElement>('.sidebar-expandable-inner');
			if (!rows) return;
			const row = parseFloat(getComputedStyle(body).getPropertyValue('--sidebar-interactive-height')) || 32;
			const bottom = body.getBoundingClientRect().bottom - parseFloat(getComputedStyle(body).paddingBottom);
			const room = bottom - rows.getBoundingClientRect().top;
			recentRoom = Math.max(0, Math.floor((room + ROW_GAP_PX) / (row + ROW_GAP_PX)));
		};
		const observer = new ResizeObserver(measure);
		observer.observe(body);
		// The doors and threads above Recent move it down when they grow, and
		// they share its parent. Recent's own rows change the parent's height
		// too, but not where its rows start, so the count settles.
		if (zone.parentElement) observer.observe(zone.parentElement);
		measure();
		return () => observer.disconnect();
	});
	const recentLabel = $derived(recentFilter === 'all' ? 'Recents' : `Recent ${filterDef.plural}`);

	function recentFilterMenu(): ContextMenuItem[] {
		return RECENT_FILTERS.map((f) => ({
			id: `recent-${f.id}`,
			label: f.label,
			role: 'menuitemradio',
			checked: recentFilter === f.id,
			action: () => setRecentFilter(f.id),
		}));
	}

	function openAllChats() {
		windowShellStore.openTabFromRoute('/chat-history', { label: 'All chats', focusExisting: true });
	}

	// ── motion ─────────────────────────────────────────────────────────────
	// Rows move only when you did something: a new chat or page slides in at
	// the top. The lists arriving on load, and a change of filter, swap in
	// place.

	// Rows that move on a change slide on --motion-state and --ease-premium,
	// like everything else in the shell that changes state.
	const MOVE_MS = motionMs('--motion-state', 150);
	let motionOn = $state(false);
	let motionTimer: ReturnType<typeof setTimeout> | undefined;
	// Read on every move, so turning reduced motion on or off applies at once.
	const moving = () => motionOn && !reducedMotion();

	/** Hold motion off until the lists settle. */
	function holdMotion(ms = 400) {
		motionOn = false;
		clearTimeout(motionTimer);
		motionTimer = setTimeout(() => (motionOn = true), ms);
	}
	// The stores fill over the first second or so, one after another.
	holdMotion(1500);

	const [sendRow, receiveRow] = crossfade({
		duration: MOVE_MS,
		easing: easePremium,
		// A row with no partner (a new chat, one past Recent's ten) opens its
		// own height instead of crossing the column.
		fallback: (node) => slide(node, { duration: moving() ? MOVE_MS : 0, easing: easePremium }),
	});

	const rowOut = (node: Element, key: string) =>
		moving() ? sendRow(node, { key }) : { duration: 0 };
	const rowIn = (node: Element, key: string) =>
		moving() ? receiveRow(node, { key }) : { duration: 0 };
	const rowFlip = (node: Element, rects: { from: DOMRect; to: DOMRect }) =>
		flip(node, rects, { duration: moving() ? MOVE_MS : 0, easing: easePremium });

	/** Fold state, keyed so a future group costs one string. */
	const zoneId = (id: string) => `chats.${id}`;
	const folded = (id: string) => sidebarZones.isCollapsed(zoneId(id));

	/* The fold's duration scales with the group's height, clamped. At one
	   fixed duration a 20-row group moved four times as fast as a 5-row one
	   and its first frames jumped 100px+, which reads as strobing, not motion.
	   Head and body take the same value so chevron and fold start and stop
	   together. */
	const foldStyle = (rows: number) =>
		`--fold-ms: ${Math.min(280, Math.max(180, 140 + rows * 8))}ms`;

	/* Folding near the foot of a scrolled column shortens the content under the
	   scroll position, and the browser clamps scrollTop down every frame to
	   match. Everything above — including the head just clicked — slid down
	   under the pointer while the group folded. The spacer takes up the lost
	   height so the head stays where the click was, and gives it back as the
	   user scrolls up, where giving it back cannot move anything on screen. */
	let foldSpacer = $state(0);
	let spacerEl: HTMLDivElement | undefined = $state();
	const scroller = () => spacerEl?.closest<HTMLElement>('.panel-body') ?? null;

	function toggleGroup(id: string, head: HTMLElement) {
		const el = scroller();
		const body = head.nextElementSibling as HTMLElement | null;
		if (el && body && !folded(id)) {
			const lost = body.offsetHeight;
			const needed = el.scrollTop + el.clientHeight - (el.scrollHeight - foldSpacer - lost);
			foldSpacer = Math.max(foldSpacer, needed);
		}
		sidebarZones.toggle(zoneId(id));
	}

	/** Shrink the spacer to what the current scroll position still stands on. */
	function releaseSpacer() {
		const el = scroller();
		if (!el || foldSpacer === 0) return;
		const needed = el.scrollTop + el.clientHeight - (el.scrollHeight - foldSpacer);
		foldSpacer = Math.max(0, Math.min(foldSpacer, needed));
	}

	$effect(() => {
		const el = scroller();
		if (!el) return;
		el.addEventListener('scroll', releaseSpacer, { passive: true });
		return () => el.removeEventListener('scroll', releaseSpacer);
	});

	const activeRoute = $derived.by(() => {
		const pane = windowShellStore.activePane;
		const tab = pane?.tabs.find((t) => t.id === pane.activeTabId);
		return tab?.route ?? null;
	});

	function titleOf(s: ChatSession): string {
		return s.title?.trim() || untitled('chat');
	}

	function chatRoute(s: ChatSession): string {
		return `/chat/${s.conversation_id}`;
	}

	function pageTitle(p: PageSummary): string {
		return p.title?.trim() || untitled('page');
	}

	function pageRoute(p: PageSummary): string {
		return `/page/${p.id}`;
	}

	function isExternal(url: string): boolean {
		return /^https?:\/\//i.test(url);
	}

	// ── doors ──────────────────────────────────────────────────────────────

	/**
	 * The Create door opens a menu of everything you can make, each with its
	 * shortcut, under the row (beside it when the sidebar is a rail). Things
	 * open in the tab you are on, as the shortcuts do.
	 */
	let createRow = $state<HTMLElement | null>(null);
	// Lit while its menu is up, as a pressed button stays down.
	let createShown = $state(false);
	const createOpen = $derived(createShown && contextMenu.visible);
	$effect(() => {
		if (!contextMenu.visible) createShown = false;
	});
	function openCreateMenu() {
		const row = createRow;
		if (!row) return;
		const r = row.getBoundingClientRect();
		contextMenu.show(
			{ x: r.left, y: r.bottom },
			createMenuItems((route, label) => windowShellStore.openTabFromRoute(route, { label })),
			{ anchor: { x: r.left, y: r.top, width: r.width, height: r.height }, placement: railed ? 'right-start' : 'bottom-start' },
		);
		createShown = true;
	}

	function openPages() {
		windowShellStore.openTabFromRoute('/page', { label: 'Pages', focusExisting: true });
	}

	async function newPage(e: MouseEvent) {
		e.preventDefault();
		e.stopPropagation();
		await makePage((route, label) => windowShellStore.openTabFromRoute(route, { label }));
	}

	function openInbox() {
		windowShellStore.openTabFromRoute('/inbox', { label: 'Inbox', focusExisting: true });
	}

	function openTasks() {
		windowShellStore.openTabFromRoute('/tasks', { label: 'Tasks', focusExisting: true });
	}

	function openWiki() {
		windowShellStore.openTabFromRoute('/wiki', { label: 'Wiki', focusExisting: true });
	}

	function openBookmarks() {
		windowShellStore.openTabFromRoute('/bookmarks', { label: 'Bookmarks', focusExisting: true });
	}

	/**
	 * What each door does. Pages and Tasks carry a + on hover: the word
	 * is the list, the plus is a new one. Neither the Inbox nor Tasks shows a
	 * count: what is on their pages does not nag from the sidebar. The Wiki
	 * opens its front page, whose links reach its sections.
	 */
	const doorActions: Record<DoorId, { open: () => void; add?: { label: string; key?: string; run: (e: MouseEvent) => void } }> = {
		'new-chat': { open: openCreateMenu },
		pages: { open: openPages, add: { label: 'New page', key: 'mod+shift+n', run: newPage } },
		threads: { open: openInbox },
		tasks: {
			open: openTasks,
			add: {
				label: 'New task',
				key: 'mod+shift+e',
				run: (e) => {
					e.preventDefault();
					e.stopPropagation();
					newTaskDialog.open();
				},
			},
		},
		wiki: { open: openWiki },
		storage: { open: openBookmarks },
	};

	// ── arranging the doors ────────────────────────────────────────────────

	const doors = $derived(sidebarDoors.visible);

	// Closed, the sidebar narrows to its glyphs: the same rows, with the words
	// faded and clipped (UnifiedSidebar). Rows with no glyph go out of reach,
	// the doors name themselves in a tooltip, and a
	// row's hover controls stay hidden: they would float over the glyph.
	const railed = $derived(sidebarState.collapsed);
	onMount(() => void sidebarDoors.load());
	// A door being dragged, and the gap it would land in among the doors.
	let draggingDoorId = $state<DoorId | null>(null);
	let doorGap = $state<number | null>(null);
	// Beside the dragged door itself a drop changes nothing, so no line there.
	const doorLine = $derived.by(() => {
		const from = doors.findIndex((d) => d.id === draggingDoorId);
		return doorGap !== null && from >= 0 && (doorGap === from || doorGap === from + 1) ? null : doorGap;
	});
	// A door carries its id under its own type. In text/plain, a door dropped
	// in the composer or a text field would type its label there.
	const DOOR_DRAG_TYPE = 'application/x-virtues-door';

	function moveDoor(from: number, to: number) {
		sidebarDoors.move(from, to).catch(() => toast.error("Couldn't move that. Try again."));
	}

	function setDoorHidden(id: DoorId, hide: boolean) {
		sidebarDoors.setHidden(id, hide).catch(() => toast.error("Couldn't change the sidebar. Try again."));
	}

	/**
	 * Every door with a check beside the shown ones: the way back to a hidden
	 * door. The last shown door cannot be unchecked, so a door, and this menu
	 * on it, is always there.
	 */
	function customizeSidebarItem(divider = true): ContextMenuItem {
		const lastShown = sidebarDoors.visible.length === 1;
		return {
			id: 'customize-sidebar',
			label: 'Customize sidebar',
			icon: 'mynaui:panel-left',
			dividerBefore: divider,
			submenu: [
				...sidebarDoors.all.map((d): ContextMenuItem => {
					const shown = !sidebarDoors.hidden.has(d.id);
					return {
						id: `door-${d.id}`,
						label: d.label,
						role: 'menuitemcheckbox',
						checked: shown,
						disabled: shown && lastShown,
						action: () => setDoorHidden(d.id, shown),
					};
				}),
				{
					id: 'doors-reset',
					label: 'Reset to default',
					dividerBefore: true,
					disabled: !sidebarDoors.customized,
					action: () => {
						sidebarDoors.reset().catch(() => toast.error("Couldn't change the sidebar. Try again."));
					},
				},
			],
		};
	}

	function doorMenu(id: DoorId, index: number): ContextMenuItem[] {
		const items: ContextMenuItem[] = [];
		if (index > 0) {
			items.push({ id: 'door-up', label: 'Move up', icon: 'mynaui:arrow-up', shortcut: '⌥↑', action: () => moveDoor(index, index - 1) });
		}
		if (index < doors.length - 1) {
			items.push({ id: 'door-down', label: 'Move down', icon: 'mynaui:arrow-down', shortcut: '⌥↓', action: () => moveDoor(index, index + 1) });
		}
		items.push({
			id: 'door-hide',
			label: 'Hide',
			icon: 'mynaui:eye-off',
			dividerBefore: items.length > 0,
			disabled: doors.length === 1,
			action: () => setDoorHidden(id, true),
		});
		items.push(customizeSidebarItem());
		return items;
	}

// ── opening rows ───────────────────────────────────────────────────────

	function leaveDoors(e: DragEvent) {
		const area = e.currentTarget as HTMLElement;
		if (e.relatedTarget && area.contains(e.relatedTarget as Node)) return;
		cancelAnimationFrame(doorLeaveFrame);
		doorLeaveFrame = requestAnimationFrame(() => (doorGap = null));
	}

// ── the verbs, per kind ────────────────────────────────────────────────

	/** One rename for anything with a url: the thing and its tabs (refs/identity). */
	// Rename happens in the row: its title becomes a field. Enter or leaving
	// the field saves, Escape puts the old name back. A stand-in name starts
	// the field empty, so typing does not have to delete "Untitled" first.
	let renaming = $state<{ url: string; draft: string; original: string } | null>(null);

	function startRename(url: string, current: string, kind = '') {
		renaming = { url, draft: isUntitled(current, kind) ? '' : current, original: current };
	}

	async function commitRename() {
		const r = renaming;
		renaming = null;
		const title = r?.draft.trim();
		if (!r || !title || title === r.original) return;
		await renameRef(r.url, title);
	}

	/** Chats, pages and threads own their names; nothing else here has one to change. */
	function canRename(url: string): boolean {
		return !!ownedRef(url);
	}

	/** A row's open: ⌘-click (Ctrl on Windows and Linux) opens it in a new tab. */
	function openFromRow(e: MouseEvent, url: string, title: string, open: () => void) {
		if (renaming?.url === url) return;
		// ⌘-click opens it side by side, keeping what you were looking at. On a
		// Mac, Ctrl-click is a right-click and opens the row's menu instead.
		if ((isAppleKeyboard ? e.metaKey : e.ctrlKey) && !isExternal(url)) windowShellStore.openRouteBeside(url, title);
		else open();
	}

	/** Double-click or F2 renames, where the thing has a name to change. */
	function renameFromRow(e: Event, url: string, title: string, kind = '') {
		if (!canRename(url)) return;
		e.preventDefault();
		startRename(url, title, kind);
	}

	function focusAndSelect(node: HTMLInputElement) {
		node.focus();
		node.select();
	}

	function renameChat(s: ChatSession) {
		startRename(chatRoute(s), titleOf(s), 'chat');
	}

	function renamePage(p: PageSummary) {
		startRename(pageRoute(p), pageTitle(p), 'page');
	}

	// The three deletes below ask nothing. Each is a trip to Recently deleted
	// and each toast carries the Undo, so a dialog here only stands between you
	// and a reversible act.
	async function removePage(p: PageSummary) {
		// Before the delete: `removePage` closes the tabs, so this is the only
		// moment we can tell whether Undo has a tab to put back.
		const reopen = routeIfOpen(pageRoute(p));
		try {
			await pagesStore.removePage(p.id);
			notifyTrashed({ kind: 'page', id: p.id, name: pageTitle(p), reopen });
		} catch (e) {
			console.error('[HomePanel] Failed to delete page:', e);
			toast.error(`Your server couldn't delete "${pageTitle(p)}"`, {
				description: "It's still here. Try again",
			});
		}
	}

	async function removeChat(s: ChatSession) {
		const reopen = routeIfOpen(chatRoute(s));
		try {
			windowShellStore.closeTabsByRoute(chatRoute(s));
			await deleteChat(s.conversation_id);
			chatSessions.remove(s.conversation_id);
			windowShellStore.invalidateViewCache('chat');
			notifyTrashed({
				kind: 'chat',
				id: s.conversation_id,
				name: titleOf(s),
				reopen,
			});
		} catch (e) {
			console.error('[HomePanel] Failed to delete chat:', e);
			toast.error(`Your server couldn't delete "${titleOf(s)}"`, {
				description: "It's still here. Try again",
			});
		}
	}


	function chatMenu(s: ChatSession): ContextMenuItem[] {
		const url = chatRoute(s);
		const label = titleOf(s);
		return [
			...openMenuItems(url, label),
			{ id: 'rename', label: 'Rename', icon: 'mynaui:edit', action: () => renameChat(s) },
			...[pinMenuItem({ url, label })].filter((i) => i !== null),
			...getProjectMenuItems(url, label),
			{
				id: 'delete',
				label: 'Delete',
				icon: 'mynaui:trash',
				variant: 'destructive',
				dividerBefore: true,
				action: () => removeChat(s),
			},
		];
	}

	function pageMenu(p: PageSummary): ContextMenuItem[] {
		const url = pageRoute(p);
		const label = pageTitle(p);
		return [
			...openMenuItems(url, label),
			{ id: 'rename', label: 'Rename', icon: 'mynaui:edit', action: () => renamePage(p) },
			...[pinMenuItem({ url, label })].filter((i) => i !== null),
			...getProjectMenuItems(url, label),
			{
				id: 'delete',
				label: 'Delete',
				icon: 'mynaui:trash',
				variant: 'destructive',
				dividerBefore: true,
				action: () => removePage(p),
			},
		];
	}

	/** A pin's name and glyph: the thing's own, as your server and the stores have them. */
	function pinLook(pin: Pin): { title: string; icon: string } {
		const look = identityOf(pin.url, { kind: pin.kind, title: pin.title ?? pin.label, icon: pin.icon, color: pin.color });
		const icon = ownedRef(pin.url) || !pin.icon ? memberIcon(pin.url) : pin.icon;
		return { title: look.title, icon };
	}

	function openPin(pin: Pin) {
		const { title } = pinLook(pin);
		if (isExternal(pin.url)) window.open(pin.url, '_blank', 'noopener');
		else windowShellStore.openTabFromRoute(pin.url, { label: title, focusExisting: true });
	}

	/** A pin's menu: open it, and Unpin. */
	function pinMenu(pin: Pin): ContextMenuItem[] {
		const { title } = pinLook(pin);
		const items: ContextMenuItem[] = isExternal(pin.url) ? [] : openMenuItems(pin.url, title);
		const unpin = pinMenuItem({ url: pin.url }, { dividerBefore: items.length > 0 });
		return unpin ? [...items, unpin] : items;
	}

	/** Alt and an arrow move a pin, as they move a thread. */
	function movePin(from: number, to: number) {
		void pinsStore.reorder(from, to).catch(() => {
			toast.error("Your server couldn't move that pin", { description: 'It is back where it was. Try again' });
		});
	}

	/** A Recent row opens its thing, in the tab already showing it if there is one. */
	function openRecent(row: RecentRow) {
		windowShellStore.openTabFromRoute(row.url, { label: row.title, focusExisting: true });
	}

	/** A Recent row's menu is its thing's menu; a task or skill gets the shared verbs. */
	function recentMenu(row: RecentRow): ContextMenuItem[] {
		if (row.kind === 'chat') return chatMenu(row.session);
		if (row.kind === 'page') return pageMenu(row.page);
		if (row.kind === 'project') {
			return projectRowMenuItems(row.project, { rename: () => startRename(row.url, row.title, 'project') });
		}
		return openMenuItems(row.url, row.title);
	}

	/** The ⋯ button and the right-click share one menu per row. */
	function showMenu(e: MouseEvent, items: ContextMenuItem[]) {
		e.preventDefault();
		e.stopPropagation();
		contextMenu.show({ x: e.clientX, y: e.clientY }, items);
	}

	function showMenuFromButton(e: MouseEvent, items: ContextMenuItem[]) {
		e.preventDefault();
		e.stopPropagation();
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show(
			{ x: r.left, y: r.bottom },
			items,
			{ anchor: { x: r.left, y: r.top, width: r.width, height: r.height }, placement: 'bottom-end' },
		);
	}
</script>

<!-- The doors sit in the flow above the groups, told apart from them by air,
     not a rule. They wear Atlas like every nav door in the shell. Search
     has no door here: it is the ⌘K palette, which has the room for results
     across chats, pages and projects. -->
<div
	class="panel-doors"
	role="group"
	aria-label="Doors"
	ondragleave={leaveDoors}
	oncontextmenu={(e) => {
		// Between the rows, or under them when every door is hidden: the
		// way back to a hidden door.
		if (e.target === e.currentTarget) showMenu(e, [customizeSidebarItem(false)]);
	}}
>
	{#each doors as door, index (door.id)}
		{@const act = doorActions[door.id]}
		<!-- The slot moves as one when doors are reordered, so the Projects
		     door carries its tree with it. -->
		<div class="door-slot" class:create-slot={door.id === 'new-chat'} animate:rowFlip>
		<!-- A div, not a button, so a door's + can be a real button inside it. -->
		<!-- The role is a link or, for Create, a button; svelte-check cannot read it. -->
		<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
		<div
			class="panel-row panel-door drop-slot"
			class:panel-row-has-actions={!!act.add && !railed}
			class:drop-before={doorLine === index}
			class:drop-after={doorLine === doors.length && index === doors.length - 1}
			class:dragging={draggingDoorId === door.id}
			class:stale-hover={staleHover}
			class:open={door.id === 'new-chat' && createOpen}
			role={door.id === 'new-chat' ? 'button' : 'link'}
			aria-haspopup={door.id === 'new-chat' ? 'menu' : undefined}
			tabindex="0"
			data-tip={railed ? door.label : undefined}
			data-tip-side="right"
			aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
			draggable="true"
			ondragstart={(e) => {
				liftRow(e);
				draggingDoorId = door.id;
				e.dataTransfer?.setData(DOOR_DRAG_TYPE, door.id);
				if (e.dataTransfer) e.dataTransfer.effectAllowed = 'move';
			}}
			ondragend={endDrag}
			ondragover={(e) => {
				if (draggingDoorId === null) return;
				e.preventDefault();
				cancelAnimationFrame(doorLeaveFrame);
				const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
				doorGap = e.clientY - box.top < box.height / 2 ? index : index + 1;
				if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
			}}
			ondrop={(e) => {
				const from = doors.findIndex((d) => d.id === draggingDoorId);
				const gap = doorGap;
				if (from < 0 || gap === null) return;
				e.preventDefault();
				endDrag();
				moveDoor(from, from < gap ? gap - 1 : gap);
			}}
			onclick={act.open}
			onkeydown={(e) => {
				// The row's own keys only: Enter on its + presses the +.
				if ((e.key === 'Enter' || e.key === ' ') && e.target === e.currentTarget) {
					e.preventDefault();
					act.open();
					return;
				}
				// The keyboard's drag, as on a thread.
				if (e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
					e.preventDefault();
					const to = index + (e.key === 'ArrowUp' ? -1 : 1);
					if (to < 0 || to >= doors.length) return;
					const row = e.currentTarget as HTMLElement;
					moveDoor(index, to);
					void tick().then(() => row.focus());
				}
			}}
			oncontextmenu={(e) => showMenu(e, doorMenu(door.id, index))}
			{@attach (el) => {
				if (door.id !== 'new-chat') return;
				createRow = el;
				return () => (createRow = null);
			}}
		>
			<AtlasIcon name={door.glyph} size={ROW_GLYPH_PX} stroke={ROW_GLYPH_STROKE} bare fillable />
			<span class="panel-row-text">{door.label}</span>
			{#if act.add}
				{@const add = act.add}
				<span class="row-actions">
					<button type="button" class="row-action" aria-label={add.label} data-tip={add.label} data-tip-key={add.key} onclick={add.run}>
						<AtlasIcon name="plus" size={14} bare />
					</button>
				</span>
			{/if}
		</div>
		</div>
	{/each}
</div>

<!-- A group's head is a row, the size of the rows under it. Pressing it
     folds the group; the chevron says so on approach and stays while the
     group is shut, because a folded group has to be able to say so. Absence
     reads as missing data, not a decision.
     A head given `open` is a place of its own: the row opens that page and
     its chevron, a button of its own, folds the group. Projects is the one
     such head, since the projects listed under it have no door. -->
{#snippet groupHead(id: string, label: string, rows: number, action?: import('svelte').Snippet, actionShown = false, open?: () => void)}
	<div class="group-head" class:folded={folded(id)} style={foldStyle(rows)}>
		{#if open}
			<button type="button" class="group-label" onclick={open}>
				<span>{label}</span>
			</button>
			<button
				type="button"
				class="group-label group-toggle group-fold"
				aria-expanded={!folded(id)}
				aria-label={folded(id) ? `Show ${label.toLowerCase()}` : `Hide ${label.toLowerCase()}`}
				onclick={(e) => toggleGroup(id, e.currentTarget.parentElement as HTMLElement)}
			>
				<svg class="chev" width="9" height="6" viewBox="0 0 10 6" fill="none" aria-hidden="true">
					<path d="M1 1l4 4 4-4" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" />
				</svg>
			</button>
			<!-- The rest of the row opens the page too, for the pointer. The
			     label is the one a keyboard reaches. -->
			<button type="button" class="group-rest" tabindex="-1" aria-hidden="true" onclick={open}></button>
		{:else}
			<button
				type="button"
				class="group-label group-toggle group-whole"
				aria-expanded={!folded(id)}
				onclick={(e) => toggleGroup(id, e.currentTarget.parentElement as HTMLElement)}
			>
				<span>{label}</span>
				<svg class="chev" width="9" height="6" viewBox="0 0 10 6" fill="none" aria-hidden="true">
					<path d="M1 1l4 4 4-4" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" />
				</svg>
			</button>
		{/if}
		{#if action}
			<span class="group-actions" class:shown={actionShown}>{@render action()}</span>
		{/if}
	</div>
{/snippet}

<!-- The filter stays in view while it is narrowing the list, so a short
     Recent never looks like missing data. -->
{#snippet recentHeadActions()}
	<button
		type="button"
		class="row-action"
		class:on={recentFilter !== 'all'}
		aria-label="Filter recents"
		data-tip="Filter recents"
		onclick={(e) => showMenuFromButton(e, recentFilterMenu())}
	>
		<AtlasIcon name="filter" size={14} bare />
	</button>
{/snippet}

<!-- One row for every kind. No glyph: Recent is a list of titles, and they
     start under the group's label. Ten repeated marks would make it a second
     block of doors. When a title is cut off, its tooltip gives it in full
     and says what kind of thing it is. -->
{#snippet recentRow(row: RecentRow)}
	{@const chatId = row.kind === 'chat' ? row.session.conversation_id : null}
	{@const home = row.kind === 'chat' && row.session.project_id ? projectStore.byId(row.session.project_id) : undefined}
	<div
		class="panel-row panel-row-has-actions"
		class:active={activeRoute === row.url}
		class:dragging={draggingRecent === row.url}
		class:renaming={renaming?.url === row.url}
		class:stale-hover={staleHover}
		role="link"
		tabindex="0"
		data-tip={`${row.title} · ${home ? home.name : RECENT_KIND_LABEL[row.kind]}`}
		data-tip-clipped
		data-tip-side="right"
		draggable={renaming?.url !== row.url}
		ondragstart={(e) => {
			liftRow(e);
			draggingRecent = row.url;
			if (projectMemberUrl(row.url)) startRefDrag(e, row.url, row.title);
			else e.dataTransfer?.setData('text/plain', row.title);
			setMentionDrag(e, row.url, row.title);
		}}
		ondragend={endDrag}
		onclick={(e) => openFromRow(e, row.url, row.title, () => openRecent(row))}
		{@attach prefetchOnHover(row.url)}
		ondblclick={(e) => renameFromRow(e, row.url, row.title, row.kind)}
		onkeydown={(e) => {
			// The row's own keys only: Enter on More presses that button.
			if ((e.key === 'Enter' || e.key === ' ') && e.target === e.currentTarget) {
				e.preventDefault();
				openRecent(row);
			} else if (e.key === 'F2') {
				renameFromRow(e, row.url, row.title, row.kind);
			}
		}}
		oncontextmenu={(e) => showMenu(e, recentMenu(row))}
	>
		{@render rowTitle(row.url, row.title, row.untitled)}
		{#if chatId && chatActivity.running(chatId)}
			<span class="row-running" role="img" aria-label="Replying">
				<ThinkingMark depth={3} size={14} />
			</span>
		{:else}
			{@render unreadDot(chatId)}
		{/if}
		<span class="row-actions">
			<button
				type="button"
				class="row-action"
				aria-label="More"
				onclick={(e) => showMenuFromButton(e, recentMenu(row))}
			>
				<AtlasIcon name="more" size={14} bare />
			</button>
		</span>
	</div>
{/snippet}

<!-- A row's title, or the field that renames it. The field keeps every key
     to itself: the row's own Enter and Space would open the thing. -->
{#snippet rowTitle(url: string, title: string, untitledTitle: boolean)}
	{#if renaming?.url === url}
		<input
			class="rename-input"
			aria-label="Name"
			bind:value={renaming.draft}
			placeholder={title}
			use:focusAndSelect
			onclick={(e) => e.stopPropagation()}
			ondblclick={(e) => e.stopPropagation()}
			onkeydown={(e) => {
				e.stopPropagation();
				if (e.key === 'Enter') {
					e.preventDefault();
					void commitRename();
				} else if (e.key === 'Escape') {
					e.preventDefault();
					renaming = null;
				}
			}}
			onblur={() => void commitRename()}
		/>
	{:else}
		<span class="panel-row-text" class:untitled={untitledTitle} data-tip-text>{title}</span>
	{/if}
{/snippet}

<!-- A reply landed while the chat was off screen. It sits where the row's
     controls appear, and gives way to them on hover. -->
{#snippet unreadDot(chatId: string | null)}
	{#if chatId && chatActivity.unread(chatId)}
		<span class="row-unread" role="img" aria-label="New reply"></span>
	{/if}
{/snippet}

{#if activeThreads.length > 0}
<!-- Threads: every active thread, in your order. A row takes a dropped row
     or tab; one thread opens at a time to show what is in it. -->
<div class="threads-zone" role="group" aria-label="Projects">
	{@render groupHead('threads', 'Projects', Math.max(1, activeThreads.length), threadHeadActions, false, openProjects)}
	<div class="sidebar-expandable fold threads-scroll" class:expanded={!folded('threads')}>
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<div
			class="sidebar-expandable-inner"
			class:parting={draggingThreadId !== null && moving()}
			bind:this={threadsInner}
			ondragover={(e) => {
				if (draggingThreadId === null) return;
				e.preventDefault();
				threadGap = gapAt(e.clientY);
				if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
			}}
			ondrop={dropThread}
		>
			{#each activeThreads as t, index (t.id)}
				{@const open = openThreadId === t.id}
				{@const shift = partShift(index)}
				<div class="row-slot" animate:rowFlip style:transform={shift ? `translateY(${shift}px)` : null}>
					<!-- In the rail a thread is its tile: no hover controls, which
					     would sit over the tile and take its hover and click. -->
					<div
						class="panel-row thread-row"
						class:panel-row-has-actions={!railed}
						class:active={activeRoute === `/project/${t.id}`}
						class:drop-target={threadDropTarget === t.id || dndManager.projectTarget === t.id}
						class:dragging={draggingThreadId === t.id}
						class:stale-hover={staleHover}
						{...{ [PROJECT_DROP_ATTR]: t.id }}
						role="link"
						tabindex="0"
						data-tip={t.name}
						data-tip-clipped={railed ? undefined : true}
						data-tip-side="right"
						aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
						draggable="true"
						ondragstart={(e) => {
							liftRow(e);
							captureSlots();
							draggingThreadId = t.id;
							if (e.dataTransfer) {
								e.dataTransfer.setData('text/plain', t.name);
								e.dataTransfer.effectAllowed = 'move';
							}
							setMentionDrag(e, `/project/${t.id}`, t.name);
						}}
						ondragend={() => {
							draggingThreadId = null;
							threadGap = null;
							endDrag();
						}}
						ondragover={(e) => {
							// A thread in hand is placed by the list around it.
							if (draggingThreadId !== null) return;
							if (isRefDrag(e)) {
								e.preventDefault();
								threadDropTarget = t.id;
								if (e.dataTransfer) e.dataTransfer.dropEffect = e.altKey ? 'copy' : 'link';
							}
						}}
						ondragleave={() => {
							if (threadDropTarget === t.id) threadDropTarget = null;
						}}
						ondrop={(e) => {
							if (draggingThreadId !== null) return;
							void dropOnThread(e, t);
						}}
						onclick={(e) => openFromRow(e, `/project/${t.id}`, t.name, () => openProject(t))}
						{@attach prefetchOnHover(`/project/${t.id}`)}
						onkeydown={(e) => {
							if ((e.key === 'Enter' || e.key === ' ') && e.target === e.currentTarget) {
								e.preventDefault();
								openProject(t);
							} else if (e.key === 'ArrowRight' && !open) {
								toggleThread(t.id);
							} else if (e.key === 'ArrowLeft' && open) {
								toggleThread(t.id);
							} else if (e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
								e.preventDefault();
								const row = e.currentTarget as HTMLElement;
								moveThread(index, index + (e.key === 'ArrowUp' ? -1 : 1));
								void tick().then(() => row.focus());
							}
						}}
						oncontextmenu={(e) => showMenu(e, projectRowMenuItems(t, { rename: () => startRename(`/project/${t.id}`, t.name, 'project') }))}
					>
						<!-- The tile stands where a door's glyph does. Under the
						     pointer, or with the keyboard on it, the chevron that
						     opens the thread takes its place. -->
						<span class="thread-lead">
							<span class="thread-tile" style={`--tile: ${projectColor(t)}`}><ProjectGlyph project={t} size={12} inherit /></span>
							<button
								type="button"
								class="thread-chev"
								aria-expanded={open}
								aria-label={open ? `Close ${t.name}` : `Open ${t.name}`}
								onclick={(e) => {
									e.stopPropagation();
									toggleThread(t.id);
								}}
							>
								<svg width="9" height="6" viewBox="0 0 10 6" fill="none" aria-hidden="true" class:turned={open}>
									<path d="M1 1l4 4 4-4" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" />
								</svg>
							</button>
						</span>
						{#if index < 9 && renaming?.url !== `/project/${t.id}`}
							<span class="panel-row-text thread-name" class:flipping={numbersShown} data-tip-text>
								<span class="thread-name-text">{t.name}</span>
								<span class="thread-name-key" aria-hidden="true">{modKey}{index + 1}</span>
							</span>
						{:else}
							{@render rowTitle(`/project/${t.id}`, t.name, false)}
						{/if}
						<span class="row-actions">
							<button
								type="button"
								class="row-action"
								aria-label="More"
								onclick={(e) => showMenuFromButton(e, projectRowMenuItems(t, { rename: () => startRename(`/project/${t.id}`, t.name, 'project') }))}
							>
								<AtlasIcon name="more" size={14} bare />
							</button>
						</span>
					</div>
					<!-- A thread opens and shuts as a group does (.fold). A shut
					     thread's rows are out of reach, and only the open thread
					     and the one folding shut have rows at all. -->
					<div class="sidebar-expandable fold" class:expanded={open} inert={!open} style={foldStyle(THREAD_CHILDREN + 1)}>
						<div class="sidebar-expandable-inner">
					{#if open || closingThreadId === t.id}
						{@const kids = threadChildren(t.id)}
						<div class="thread-kids" role="group" aria-label={`In ${t.name}`}>
							{#each kids.slice(0, THREAD_CHILDREN) as kid (kid.url)}
								<div
									class="panel-row thread-kid"
									class:active={activeRoute === kid.url}
									role="link"
									tabindex="0"
									data-tip={kid.title}
									data-tip-clipped
									data-tip-side="right"
									draggable="true"
									ondragstart={(e) => {
										liftRow(e);
										childFrom = { thread: t.id, url: kid.url };
										startRefDrag(e, kid.url, kid.title);
										setMentionDrag(e, kid.url, kid.title);
										if (e.dataTransfer) e.dataTransfer.effectAllowed = 'all';
									}}
									ondragend={() => {
										childFrom = null;
										endDrag();
									}}
									onclick={(e) => openFromRow(e, kid.url, kid.title, () => windowShellStore.openTabFromRoute(kid.url, { label: kid.title, focusExisting: true }))}
									{@attach prefetchOnHover(kid.url)}
									onkeydown={(e) => {
										if ((e.key === 'Enter' || e.key === ' ') && e.target === e.currentTarget) {
											e.preventDefault();
											windowShellStore.openTabFromRoute(kid.url, { label: kid.title, focusExisting: true });
										}
									}}
								>
									<Icon icon={kid.icon} width="14" />
									<span class="panel-row-text" data-tip-text>{kid.title}</span>
								</div>
							{/each}
							{#if kids.length === 0}
								<div class="panel-row panel-empty thread-kid">Nothing in it yet</div>
							{:else if kids.length > THREAD_CHILDREN}
								<button type="button" class="panel-row panel-more thread-kid" onclick={() => openProject(t)}>See all</button>
							{/if}
						</div>
					{/if}
						</div>
					</div>
				</div>
			{/each}
		</div>
	</div>
</div>
{/if}

{#if pinsStore.pins.length > 0}
<!-- Pinned: what you chose to keep, under your projects. -->
<div class="pinned-zone" role="group" aria-label="Pinned">
	{@render groupHead('pinned', 'Pinned', pinsStore.pins.length)}
	<div class="sidebar-expandable fold" class:expanded={!folded('pinned')} style={foldStyle(pinsStore.pins.length)}>
		<div class="sidebar-expandable-inner">
			{#each pinsStore.pins as pin, index (pin.id)}
				{@const look = pinLook(pin)}
				<div class="row-slot" animate:rowFlip>
					<div
						class="panel-row pin-row"
						class:panel-row-has-actions={!railed}
						class:active={activeRoute === pin.url}
						class:stale-hover={staleHover}
						role="link"
						tabindex="0"
						data-tip={look.title}
						data-tip-clipped={railed ? undefined : true}
						data-tip-side="right"
						aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
						onclick={(e) => openFromRow(e, pin.url, look.title, () => openPin(pin))}
						{@attach prefetchOnHover(pin.url)}
						onkeydown={(e) => {
							if ((e.key === 'Enter' || e.key === ' ') && e.target === e.currentTarget) {
								e.preventDefault();
								openPin(pin);
							} else if (e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
								e.preventDefault();
								const row = e.currentTarget as HTMLElement;
								movePin(index, index + (e.key === 'ArrowUp' ? -1 : 1));
								void tick().then(() => row.focus());
							}
						}}
						oncontextmenu={(e) => showMenu(e, pinMenu(pin))}
					>
						<Icon icon={look.icon} width="14" />
						<span class="panel-row-text" data-tip-text>{look.title}</span>
						<span class="row-actions">
							<button type="button" class="row-action" aria-label="More" onclick={(e) => showMenuFromButton(e, pinMenu(pin))}>
								<AtlasIcon name="more" size={14} bare />
							</button>
						</span>
					</div>
				</div>
			{/each}
		</div>
	</div>
</div>
{/if}

{#snippet threadHeadActions()}
	<button type="button" class="row-action" aria-label="New project" data-tip="New project" onclick={() => newThreadDialog.open()}>
		<AtlasIcon name="plus" size={14} bare />
	</button>
{/snippet}

{#if recents.length > 0}
<div class="recent-zone" inert={railed} bind:this={recentZoneEl}>
	{@render groupHead('recent', recentLabel, Math.max(1, recentsShown.length), recentHeadActions, recentFilter !== 'all')}
	<div class="sidebar-expandable fold" class:expanded={!folded('recent')} style={foldStyle(recentsShown.length)}>
		<div class="sidebar-expandable-inner">
			{#if recentsShown.length === 0}
				<div class="panel-row panel-empty">No recent {filterDef.plural}</div>
			{/if}
			{#each recentsShown as row (row.url)}
				<div class="row-slot" in:rowIn={row.url} out:rowOut={row.url} animate:rowFlip>
					{@render recentRow(row)}
				</div>
			{/each}
		</div>
	</div>
	<!-- Hidden while Recent is folded: "See all" under a closed heading would
	     point at nothing on screen. -->
	{#if recentsMore && !folded('recent')}
		<button type="button" class="panel-row panel-more" onclick={() => filterDef.seeAll()}>See all</button>
	{/if}
</div>
{/if}

<div bind:this={spacerEl} class="fold-spacer" style="height: {foldSpacer}px" aria-hidden="true"></div>

<style>
	/* Threads: the tile in the thread's color, a chevron that opens it, and
	   its contents indented under it. The section scrolls on its own so
	   Recent keeps its room. The scroll is on the inner box, with its rows
	   at the top: a fold pins its rows to the bottom of the clip, so a height
	   limit on the fold itself cut the first rows off above the label. The
	   limit and the alignment hold while folded too, or the box changes size
	   on the fold's first frame and the rows jump instead of folding. */
	.threads-scroll > :global(.sidebar-expandable-inner) {
		justify-content: flex-start;
		max-height: 40vh;
		overflow-y: hidden;
	}
	.threads-scroll.expanded > :global(.sidebar-expandable-inner) {
		overflow-y: auto;
		overscroll-behavior: contain;
		scrollbar-width: thin;
	}
	.thread-lead {
		position: relative;
		display: grid;
		place-items: center;
		flex: none;
		width: 16px;
		height: 16px;
	}
	.thread-tile {
		display: grid;
		place-items: center;
		width: 16px;
		height: 16px;
		border-radius: var(--radius-sm);
		background: color-mix(in srgb, var(--tile) 16%, transparent);
		color: var(--tile);
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}
	.thread-chev {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		padding: 0;
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--color-foreground-muted);
		cursor: pointer;
		opacity: 0;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}
	.thread-chev svg {
		transform: rotate(-90deg);
		transition: transform var(--motion-hover-out) var(--ease-premium);
	}
	.thread-chev svg.turned {
		transform: none;
	}
	/* In the rail a thread is its glyph alone, in the rail's grey and as
	   large as a door's: no colored tile. The color comes back as the
	   sidebar opens. */
	:global(.sidebar-column.railed) .thread-tile {
		background: transparent;
		color: inherit;
	}
	:global(.sidebar-column.railed) .thread-tile :global(svg) {
		width: 16px;
		height: 16px;
	}
	/* The swap, in the open sidebar only: the rail has no room to open a thread. */
	:global(.sidebar-column:not(.railed)) .thread-row:not(.stale-hover):hover .thread-tile,
	:global(.sidebar-column:not(.railed)) .thread-row:has(.thread-chev:focus-visible) .thread-tile {
		opacity: 0;
	}
	:global(.sidebar-column:not(.railed)) .thread-row:not(.stale-hover):hover .thread-chev,
	:global(.sidebar-column:not(.railed)) .thread-chev:focus-visible {
		opacity: 1;
	}
	.thread-chev:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}
	/* What is in an open thread starts under the thread's name. */
	/* The name and its number share one line; holding ⌘ swaps them. */
	.thread-name {
		position: relative;
		overflow: hidden;
	}
	.thread-name-text,
	.thread-name-key {
		display: block;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
		transition: transform var(--motion-state) var(--ease-premium);
	}
	.thread-name-key {
		position: absolute;
		inset: 0;
		transform: translateY(100%);
		color: var(--color-foreground-muted);
	}
	.thread-name.flipping .thread-name-text {
		transform: translateY(-100%);
	}
	.thread-name.flipping .thread-name-key {
		transform: translateY(0);
	}
	@media (prefers-reduced-motion: reduce) {
		.thread-name-text,
		.thread-name-key {
			transition: none;
		}
	}
	.thread-kids {
		padding-left: calc(16px + var(--sidebar-interactive-gap));
	}
	.thread-kid {
		color: var(--color-foreground-muted);
	}
	.thread-kid :global(svg) {
		flex: none;
	}
	@media (prefers-reduced-motion: reduce) {
		.thread-tile,
		.thread-chev,
		.thread-chev svg {
			transition: none;
		}
	}
	/* A group's head is a row: the height, corner and type size of the rows
	   under it, so the pointer meets the same target on a head as on an item.
	   It is told from its rows by quieter ink and the air above it. Sentence
	   case, no tracking: design.md forbids uppercase with wide tracking. */
	.group-head {
		display: flex;
		align-items: center;
		height: var(--sidebar-interactive-height);
		/* More air above the head than below it, so it reads as the head of
		   the rows under it and not the tail of the ones above. */
		margin-top: 12px;
		padding-right: var(--row-action-inset);
		border-radius: var(--sidebar-interactive-radius);
		color: var(--color-foreground-subtle);
		user-select: none;
		-webkit-user-select: none;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium);
	}

	/* The ink comes up a step under the pointer and for the keyboard, and
	   stays quieter than a row's. A click leaves no mark once the pointer
	   has gone. */
	.group-head:hover,
	.group-head:has(:focus-visible) {
		color: var(--color-foreground-muted);
		transition-duration: var(--motion-hover-in);
	}

	.group-label {
		display: flex;
		align-items: center;
		gap: 6px;
		height: 100%;
		/* 8px, the row's own inset, so a label starts where its rows do. */
		padding: 0 0 0 8px;
		border: none;
		background: none;
		cursor: pointer;
		font-size: var(--chrome-label-font-size);
		color: inherit;
		border-radius: var(--sidebar-interactive-radius);
	}

	/* A head that only folds is one button the width of the row. */
	.group-whole {
		flex: 1;
		min-width: 0;
	}

	/* A head whose row opens a page folds from its chevron alone, which
	   sits right after the label. */
	.group-fold {
		padding: 0 6px;
		margin-left: 0;
	}

	.group-rest {
		flex: 1;
		min-width: 0;
		height: 100%;
		padding: 0;
		border: none;
		background: none;
		cursor: pointer;
	}

	/* ONE MOTION for the fold: chevron and body share a duration (--fold-ms,
	   set per group) and a curve, so they start and stop on the same frame.
	   Closing runs at 0.85x — what leaves should get out of the way.
	   The curve eases in slightly and decelerates without a long tail. The
	   old --ease-premium over 150ms put 88% of the travel in the first 75ms,
	   so the move strobed in a few big jumps and then crept for another 75ms. */
	.group-head,
	.fold {
		--fold-open: var(--fold-ms, 200ms);
		--fold-close: calc(var(--fold-ms, 200ms) * 0.85);
		--fold-ease: cubic-bezier(0.3, 0.1, 0.2, 1);
	}

	/* At rest the chevron takes no room, so the rule starts right after the
	   label. Pointing at the head opens its slot, and the rule shortens to
	   make way for it. The negative margin cancels the label's gap. */
	.group-head .chev {
		width: 0;
		margin-left: -6px;
		opacity: 0;
		transform: rotate(0deg);
		transition:
			width 180ms var(--fold-ease),
			margin-left 180ms var(--fold-ease),
			opacity 150ms ease,
			transform var(--fold-open) var(--fold-ease);
	}

	.group-head.folded .chev {
		transition:
			width 180ms var(--fold-ease),
			margin-left 180ms var(--fold-ease),
			opacity 150ms ease,
			transform var(--fold-close) var(--fold-ease);
	}

	.group-head:hover .chev,
	.group-toggle:focus-visible .chev,
	.group-head.folded .chev {
		width: 9px;
		margin-left: 0;
		opacity: 0.8;
	}

	/* Shut: the chevron stays put, pointing at the group it would reopen. */
	.group-head.folded .chev {
		transform: rotate(-90deg);
	}

	/* The head's actions sit at its right end and open their slot from there. */
	.group-actions {
		margin-left: auto;
		display: flex;
		align-items: center;
		max-width: 0;
		overflow: hidden;
		opacity: 0;
		transition:
			max-width 180ms var(--fold-ease),
			opacity 150ms ease;
	}

	.group-head:hover .group-actions,
	.group-actions:focus-within,
	.group-actions.shown {
		max-width: var(--row-action-size);
		opacity: 1;
	}

	/* A fold, not a blind. The shared .sidebar-expandable wipes a clipping edge
	   over rows that stand still, slicing text mid-glyph every frame. Here the
	   rows are pinned to the bottom of the clip (flex-end overflows upward), so
	   they travel with the edge and tuck away under their head while fading.
	   A transition takes the rule of the state it is heading to: .expanded
	   carries the opening timings, the base rule the closing ones. */
	.fold {
		transition: grid-template-rows var(--fold-close) var(--fold-ease);
	}

	.fold.expanded {
		transition-duration: var(--fold-open);
	}

	.fold > :global(.sidebar-expandable-inner) {
		justify-content: flex-end;
		opacity: 0;
		/* Out over the first 40%, so nothing is legible by the time it is cut. */
		transition: opacity calc(var(--fold-close) * 0.4) ease-out;
	}

	.fold.expanded > :global(.sidebar-expandable-inner) {
		opacity: 1;
		/* In a beat late, once there is room for the rows to be read. */
		transition: opacity calc(var(--fold-open) * 0.6) ease-in calc(var(--fold-open) * 0.15);
	}

	/* Rows are flex items in a box the fold squeezes: without this they shrank
	   toward their text height mid-fold, so each row visibly compressed on top
	   of the move. A fold should move rows, never resize them. */
	.fold > :global(.sidebar-expandable-inner) > :global(*) {
		flex-shrink: 0;
	}

	@media (prefers-reduced-motion: reduce) {
		.chev,
		.group-head.folded .chev,
		.fold,
		.fold > :global(.sidebar-expandable-inner),
		.fold.expanded > :global(.sidebar-expandable-inner) {
			transition: none;
		}
	}

	/* The doors sit in the flow above the list, told apart from it by air,
	   not a rule — the same way the groups are told from their rows. */
	.panel-doors {
		display: flex;
		flex-direction: column;
	}

	.panel-door {
		gap: var(--sidebar-interactive-gap);
		color: var(--color-foreground);
	}

	/* A door's glyph wears the row's ink, so every glyph in the rail is the
	   same grey (--sidebar-ink, UnifiedSidebar); pointing at the door brings
	   it up to the stronger ink with the word. */
	.panel-door > :global(.atlas-icon) {
		flex: none;
	}

	/* Create is an action, the doors after it are places: 12px more air
	   below it. In the rail a short rule stands in that air, and another
	   in the 16px the threads' folded label leaves above them. */
	.create-slot {
		margin-bottom: 12px;
	}

	.create-slot,
	.threads-zone,
	.pinned-zone {
		position: relative;
	}

	.pin-row {
		color: var(--color-foreground-muted);
	}
	.pin-row :global(svg) {
		flex: none;
	}

	:global(.sidebar-column.railed) :is(.create-slot, .pinned-zone, .threads-zone)::before {
		content: "";
		position: absolute;
		top: -10px;
		left: 8px;
		width: 16px;
		height: 1px;
		background: var(--sidebar-rule);
	}

	:global(.sidebar-column.railed) .create-slot::before {
		top: calc(100% + 7px);
	}

	.panel-row {
		position: relative;
		display: flex;
		align-items: center;
		gap: var(--sidebar-interactive-gap);
		width: 100%;
		height: var(--sidebar-interactive-height);
		/* 8px, as in the rail, so a glyph keeps its place when the sidebar
		   opens or closes (UnifiedSidebar). */
		padding: 0 8px;
		border: none;
		border-radius: var(--sidebar-interactive-radius);
		background: none;
		cursor: pointer;
		text-align: left;
		font-size: var(--chrome-label-font-size);
		/* The sidebar's grey at rest, so the pointer can bring it up. */
		color: var(--sidebar-ink);
		/* A drag starts from a row, so a press-and-move must not select its
		   text instead, which WebKit tries first. */
		user-select: none;
		-webkit-user-select: none;
		/* The scale's motion (design.md, "Motion"), as on the tab strip:
		   hover in fast and out slow. */
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			opacity var(--motion-hover-out) var(--ease-premium);
	}

	/* Under the pointer a row's ink comes up to full and its icon fills in
	   (AtlasIcon's `fillable`); the row you are on keeps it filled. */
	.panel-row:not(.stale-hover):hover {
		color: var(--sidebar-ink-strong);
		transition-duration: var(--motion-hover-in);
	}

	/* The open sidebar also fills the row under the pointer, heads and items
	   alike, so the whole row reads as the target. The rail takes no fill: a
	   box behind a lone icon looked boxy there. */
	:global(.sidebar-column:not(.railed)) .panel-row:not(.stale-hover):not(.active):hover,
	:global(.sidebar-column:not(.railed)) .group-head:hover {
		background: var(--hover-bg);
	}

	.panel-row:is(:not(.stale-hover):hover, .active) :global(.glyph-solid) {
		opacity: 1;
	}

	.panel-row:is(:not(.stale-hover):hover, .active) :global(.glyph-outline) {
		opacity: 0;
	}

	/* Where you are: a flat tint inside the glass. A second pane of glass
	   with its own rim and shadow would stack one surface on another. */
	.panel-row.active,
	.panel-row.active:hover {
		background: var(--lq-row-selected);
		color: var(--sidebar-ink-strong);
	}

	/* Pressed, a row takes the tint it will have once you are there, at once
	   (design.md: rows take a press fill and never shrink). Let go on
	   another row and it fades off like a hover. */
	.panel-row:active:not(.active) {
		background: var(--lq-row-selected);
		color: var(--sidebar-ink-strong);
		transition-duration: var(--motion-press);
	}

	/* A thread with something held over it: the row takes the drop
	   tint, the same one a pane shows for a tab it will take. It outranks
	   the active row's fill, which would otherwise hide it. */
	.panel-row.drop-target,
	.panel-row.drop-target:hover {
		background: var(--drop-tint);
		transition-duration: var(--motion-hover-in);
	}

	/* Where a dragged door or thread will land: a line in the gap above or
	   below the row it is over. It is drawn inside the row, along its top or
	   bottom edge, because a fold clips anything outside its rows. Both lines
	   are always there, at zero opacity, so they fade. */
	.drop-slot::before,
	.drop-slot::after {
		content: '';
		position: absolute;
		left: 6px;
		right: 6px;
		height: var(--drop-line-width);
		border-radius: calc(var(--drop-line-width) / 2);
		background: var(--drop-line);
		pointer-events: none;
		opacity: 0;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}
	.drop-slot::before {
		top: 0;
	}
	.drop-slot::after {
		bottom: 0;
	}
	.drop-slot.drop-before::before,
	.drop-slot.drop-after::after {
		opacity: 1;
		transition-duration: var(--motion-hover-in);
	}

	/* While a thread is in hand the other rows part to show where it will
	   land, and the row in hand, dimmed, moves into that place. */
	.parting > .row-slot {
		transition: transform var(--motion-state) var(--ease-premium);
	}

	/* The row in hand stays dimmed until it lands. */
	.panel-row.dragging {
		opacity: var(--drag-source-opacity);
	}

	/* The row as the browser pictures it when a drag starts: the whole pill
	   in the page's fill, with no hover wash, no controls and no fade on its
	   title. liftRow sets it during dragstart and takes it off in the next
	   task. The browser still holds the row's :hover and :focus-within while
	   it takes the picture, hence !important. */
	.panel-row:global(.lifting) {
		background: var(--color-page) !important;
		color: var(--color-foreground) !important;
		opacity: 1 !important;
		border-radius: var(--card-radius);
		box-shadow: none !important;
		outline: 1px solid var(--card-edge) !important;
		outline-offset: -1px;
		transition: none !important;
	}
	.panel-row:global(.lifting) .row-actions {
		visibility: hidden;
	}
	.panel-row:global(.lifting) .panel-row-text {
		mask-image: none !important;
	}
	.panel-row:global(.lifting) :is(.row-unread, .row-running) {
		opacity: 1 !important;
		transition: none;
	}

	.panel-row-text {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		/* Dates stack: "13" sits over "11". */
		font-variant-numeric: tabular-nums;
	}

	/* Renaming: the row is the field (app.css). More and the unread dot
	   step aside, since neither can be used while you type. The edge sits
	   inside the row because a fold clips past it. */
	.panel-row.renaming,
	.panel-row.renaming:hover {
		background: var(--rename-fill);
		color: var(--color-foreground);
		outline: 1px solid var(--rename-edge);
		outline-offset: -1px;
		cursor: text;
	}

	.panel-row.renaming :is(.row-actions, .row-unread) {
		display: none;
	}

	/* A stand-in name ("Untitled", "New chat") looks unnamed. */
	.panel-row-text.untitled {
		color: var(--color-foreground-subtle);
	}

	/* Recent's rows sit in a slot that carries their motion. */
	.row-slot {
		display: flex;
		flex-direction: column;
	}





	.row-running {
		display: flex;
		flex: none;
		color: var(--color-foreground-muted);
	}

	/* It arrives once, and then holds still: a dot that kept pulsing would
	   say something is still happening. */
	.row-unread {
		width: 7px;
		height: 7px;
		margin-right: 2px;
		flex: none;
		border-radius: var(--radius-full);
		/* The accent, as on the header mark's inbox dot: "something new" has
		   one color everywhere. Green would say something succeeded. */
		background: var(--color-primary);
		animation: unread-in 180ms var(--ease-premium);
	}

	@keyframes unread-in {
		from {
			transform: scale(0.6);
			opacity: 0;
		}
	}

	/* The marks keep their place under the controls, so the title's width
	   does not change on hover. */
	.row-unread,
	.row-running {
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}

	.panel-row-has-actions:not(.stale-hover):is(:hover, :focus-within) :is(.row-unread, .row-running) {
		opacity: 0;
	}

	/* The controls appear where the pointer is and nowhere else. They float
	   over the end of the row, and the title fades out under them, so the
	   title never moves: reflowing it to make room shortened it and jumped its
	   ellipsis on every hover. */
	.row-actions {
		position: absolute;
		top: 50%;
		right: var(--row-action-inset);
		display: flex;
		align-items: center;
		gap: 2px;
		transform: translateY(-50%);
		opacity: 0;
		pointer-events: none;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}

	.panel-row-has-actions:not(.stale-hover):is(:hover, :focus-within) .row-actions {
		opacity: 1;
		pointer-events: auto;
		transition-duration: var(--motion-hover-in);
	}

	/* Two controls take the last 57px of the row. The title fades out over
	   20px and is gone 50px from the row's end, under the controls. */
	.panel-row-has-actions:not(.stale-hover):is(:hover, :focus-within) .panel-row-text {
		mask-image: linear-gradient(to left, transparent 50px, #000 70px);
	}

	/* A control is as tall as the row allows: it sits 3px inside the row's
	   edge and its corner runs parallel to the row's, so the hover fill reads
	   as part of the row's outline and the target is as large as it can be. */
	.panel-row,
	.group-head {
		--row-action-inset: 3px;
		--row-action-size: calc(var(--sidebar-interactive-height) - 2 * var(--row-action-inset));
		--row-action-radius: calc(var(--sidebar-interactive-radius) - var(--row-action-inset));
	}

	.row-action {
		display: flex;
		align-items: center;
		justify-content: center;
		width: var(--row-action-size);
		height: var(--row-action-size);
		padding: 0;
		border: none;
		border-radius: var(--row-action-radius);
		background: transparent;
		color: var(--color-foreground-subtle);
		cursor: pointer;
	}

	/* A control inside a hovered row takes the next step up, the active
	   fill, so the ladder has two rungs and no in-between. */
	.row-action:hover {
		background: var(--active-bg);
		color: var(--color-foreground);
	}

	.row-action:active {
		background: var(--press-bg);
	}

	.row-action.on {
		color: var(--color-foreground);
	}

	.panel-more {
		color: var(--color-foreground-muted);
	}

	.panel-empty {
		cursor: default;
		color: var(--color-foreground-subtle);
	}

	.panel-row.panel-empty:hover {
		background: none;
	}

	/* Avenir's regular is thin at row size on a 1x display; its medium holds up. */
	@media (max-resolution: 1.5dppx) {
		.panel-row {
			font-weight: 500;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.row-unread {
			animation: none;
		}
	}

</style>
