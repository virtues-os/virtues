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
	 *   doors     The Inbox, and Wiki and Skills if you show them (Customize
	 *             sidebar). Each place is one row that opens its overview;
	 *             none lists its contents here. Tasks are in the Inbox, with
	 *             their Table, Calendar and Map; pages are under Recents.
	 *   Create    Chat, Page, Task, Project, and Web page in the Mac app.
	 *   Go to     every place with no row of its own: Wiki and Projects with
	 *             what is in them one level down, Skills, Pages, Bookmarks,
	 *             Today and Yesterday. Both rows open their menu beside them
	 *             when the pointer rests there, and when pressed. Search is
	 *             an icon in the top row (WindowHeader).
	 *   Pinned    your pins (Pin in a row's or tab's menu), of any kind, in
	 *             your order. Each starts with its kind's glyph and has a pin
	 *             over the end of its title, which fades under the pin.
	 *   Projects  every active project, in your order. A project row takes a
	 *             dropped row or tab, which files it there. Projects fold
	 *             while Earlier is open.
	 *   Recents   chats in no
	 *             project or in the main item's project, and pages, sorted
	 *             for the main item: what is related to it first, then the
	 *             rest by when they last changed or you last opened them, as
	 *             many as fit
	 *             (sidebar/recents, sidebar/earlier). A pinned thing is
	 *             listed once, under Pinned. The head names what it sorts for,
	 *             the main item's project or Today. Its filter narrows it to
	 *             one kind, and the label says which. What went quiet folds
	 *             into Earlier, the last row, which opens in place grouped by
	 *             day and ends in Show all.
	 *
	 * Every group folds, and its fold is remembered (`sidebarZones`): a folded
	 * group is a statement about how you want the column to look, not a place
	 * you went. A group with nothing in it is not drawn at all.
	 *
	 * Rows reveal their controls on hover rather than carrying them always: a
	 * column of twenty rows with forty buttons is a toolbar, not a list. That
	 * hover also says how long ago the row was, in minutes, hours or days.
	 *
	 * A project cannot hold a project. The server refuses it and the menus
	 * never offer it.
	 */
	import { onMount, tick, untrack } from 'svelte';
	// crossfade has no reduced-motion version; `moving()` below stills it.
	import { crossfade } from 'svelte/transition';
	import { modifierHint } from '$lib/stores/modifierHint.svelte';
	import { isAppleKeyboard } from '$lib/utils/platform';
	import { fade, flip, slide } from '$lib/utils/transitions';
	import { SNAPPY_CURVE } from '$lib/utils/springEasing';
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
	import { deleteChat, getRelated, type PageSummary, type ProjectSummary } from '$lib/api/client';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import { SIDEBAR_PROJECTS } from '$lib/sidebar/projects';
	import { inboxDot } from '$lib/stores/inboxDot.svelte';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { newProjectDialog } from '$lib/stores/newProject.svelte';
	import { memberIcon, memberName, openProject } from '$lib/utils/projectActions';
	import { renameRef, ownedRef, untitled, isUntitled, identityOf } from '$lib/refs/identity.svelte';
	import {
		loadRecentSources,
		recentRows,
		RECENT_KIND_LABEL,
		type RecentKind,
		type RecentRow,
	} from '$lib/sidebar/recents.svelte';
	import { webPages } from '$lib/stores/webPages.svelte';
	import ThinkingMark from '$lib/components/ThinkingMark.svelte';
	import { getProjectMenuItems } from '$lib/utils/contextMenuItems';
	import { pinsStore } from '$lib/stores/pins.svelte';
	import { canPin, pinMenuItem } from '$lib/pins/pinAction';
	import type { Pin } from '$lib/api/client';
	import { shortcuts } from '$lib/shortcuts/registry.svelte';
	import { SKILLS_ROUTE } from '$lib/skills/routes';
	import { compactAge, formatDateTime } from '$lib/utils/dateUtils';
	import { visits, visitOf } from '$lib/stores/visits.svelte';
	import { parseRef } from '$lib/utils/refRoutes';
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
	import { showSidebarMenu } from '$lib/utils/newActions';
	import { isNewChat, isTemporaryRoute } from '$lib/components/chat/state/chatRoute';
	import { arrange, earlierDays, placeAll, placeNew, type PlaceContext, type Placement } from '$lib/sidebar/earlier';
	import { hasRelated, relatedRoutes } from '$lib/sidebar/related';
	import { projectOfTab } from '$lib/tabs/itemProject';

	const RECENTS_CAP = 10;
	/** The most rows Earlier lists before Show all. */
	const EARLIER_CAP = 10;

	// ── what is where ──────────────────────────────────────────────────────

	const projects = $derived(projectStore.projects);

	// ── projects ────────────────────────────────────────────────────────────
	// Your first seven active projects, in your order (sort_order)
	// ($lib/sidebar/projects). One opens at a time to
	// show what is in it, newest first. A project row takes a dropped row or
	// tab: a chat moves there (it lives in one project), anything else is
	// added, and dragged from another project's rows it moves unless Alt is
	// held. Projects move by drag or by Alt and an arrow.
	const activeProjects = $derived(projects.filter((p) => !p.archived_at));
	const sidebarProjects = $derived(activeProjects.slice(0, SIDEBAR_PROJECTS));
	// While ⌘ is held, each project shows the number that opens it (⌘1 to
	// ⌘7, registered in the app layout): its name slides up
	// and out, the number slides up and in.
	const numbersShown = $derived(modifierHint.visible);
	const modKey = isAppleKeyboard ? '⌘' : 'Ctrl ';
	const PROJECT_CHILDREN = 3;
	function readOpenProject(): string | null {
		try {
			return localStorage.getItem('sidebar-open-thread');
		} catch {
			return null;
		}
	}
	let openProjectId = $state<string | null>(readOpenProject());
	/** The project that was open before this one. Its rows stay in place while it folds shut. */
	let closingProjectId = $state<string | null>(null);
	function toggleProject(id: string) {
		closingProjectId = openProjectId;
		openProjectId = openProjectId === id ? null : id;
		try {
			if (openProjectId) localStorage.setItem('sidebar-open-thread', openProjectId);
			else localStorage.removeItem('sidebar-open-thread');
		} catch {
			// Not kept in a private window; the sidebar still works.
		}
		if (openProjectId) void projectStore.get(openProjectId).catch((e) => console.error('[HomePanel] project load failed:', e));
	}
	$effect(() => {
		const id = openProjectId;
		if (id && !projectStore.getCached(id)) void projectStore.get(id).catch(() => {});
	});
	/** What an open project shows: the things in it, most recent first. A chat is as recent as its last message. */
	function projectChildren(id: string): { url: string; title: string; icon: string }[] {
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
	let draggingProjectId = $state<string | null>(null);
	let projectGap = $state<number | null>(null);
	let projectsInner: HTMLDivElement | undefined = $state();
	// Where each row sat when the drag began. The rows part while you drag,
	// so the gap is read against these places; reading it against the moving
	// rows would chase the cursor.
	let dragSlots: { top: number; height: number }[] = [];
	function captureSlots() {
		const inner = projectsInner;
		if (!inner) return void (dragSlots = []);
		const box = inner.getBoundingClientRect();
		dragSlots = [...inner.querySelectorAll<HTMLElement>(':scope > .row-slot')].map((el) => {
			const r = el.getBoundingClientRect();
			return { top: r.top - box.top + inner.scrollTop, height: r.height };
		});
	}
	function gapAt(clientY: number): number {
		const inner = projectsInner;
		if (!inner) return 0;
		const y = clientY - inner.getBoundingClientRect().top + inner.scrollTop;
		return dragSlots.filter((s) => s.top + s.height / 2 < y).length;
	}
	/** How far row `i` stands aside so the row in hand shows where it will land. */
	function partShift(i: number): number {
		if (draggingProjectId === null || projectGap === null || !dragSlots.length) return 0;
		const from = activeProjects.findIndex((x) => x.id === draggingProjectId);
		if (from < 0) return 0;
		const to = from < projectGap ? projectGap - 1 : projectGap;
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
	function dropProject(e: DragEvent) {
		if (draggingProjectId === null) return;
		e.preventDefault();
		const from = activeProjects.findIndex((x) => x.id === draggingProjectId);
		const gap = projectGap;
		draggingProjectId = null;
		projectGap = null;
		if (from >= 0 && gap !== null) moveProject(from, from < gap ? gap - 1 : gap);
	}
	let projectDropTarget = $state<string | null>(null);
	/** A child row in the air: which project it came from, so a drop elsewhere moves it. */
	let childFrom: { project: string; url: string } | null = null;
	function moveProject(from: number, to: number) {
		const ids = activeProjects.map((t) => t.id);
		if (from < 0 || from >= ids.length || to < 0 || to >= ids.length) return;
		const [id] = ids.splice(from, 1);
		ids.splice(to, 0, id);
		projectStore.reorder(ids).catch(() => toast.error("Your server couldn't move that project. Try again"));
	}
	async function dropOnProject(e: DragEvent, t: ProjectSummary) {
		projectDropTarget = null;
		const url = droppedRefUrl(e);
		if (!url) return;
		e.preventDefault();
		const from = childFrom;
		childFrom = null;
		await fileIntoProject(t, url);
		if (from && from.project !== t.id && from.url === url && !e.altKey && !url.startsWith('/chat/')) {
			await projectStore.removeItem(from.project, url).catch((err) => console.error('[HomePanel] move failed:', err));
		}
	}

	// A Recent row in the air, dimmed in its place like a door.
	let draggingRecent = $state<string | null>(null);

	// ── drags between the lists ────────────────────────────────────────────
	// A Recent row dropped among the pins, or on the Pinned row, is pinned
	// where the line shows. A pin dragged among the pins moves; dropped in
	// Recents it is unpinned, and is listed again by its own date. A row or
	// a pin dropped on the Projects row starts a project with it. With no
	// pins there is no Pinned group to drop on, so the first pin is made
	// from a row's menu.
	let draggingPin = $state<string | null>(null);
	let pinGap = $state<number | null>(null);
	/** The section row a drop would land on: its tint. */
	let headDrop = $state<'threads' | 'recent' | 'pins' | null>(null);
	let pinLeaveFrame = 0;
	let headLeaveFrame = 0;
	// Beside the dragged pin itself a drop changes nothing, so no line there.
	const pinLine = $derived.by(() => {
		const from = pinsStore.pins.findIndex((p) => p.id === draggingPin);
		return pinGap !== null && from >= 0 && (pinGap === from || pinGap === from + 1) ? null : pinGap;
	});
	/** Whether what is in the air can land among the pins. */
	const pinnable = () => draggingPin !== null || (draggingRecent !== null && canPin(draggingRecent));

	function overPin(e: DragEvent, index: number) {
		if (!pinnable()) return;
		e.preventDefault();
		// Over a pin the drop moves or pins, so the Pinned row's own tint
		// does not show.
		e.stopPropagation();
		cancelAnimationFrame(headLeaveFrame);
		headDrop = null;
		cancelAnimationFrame(pinLeaveFrame);
		const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
		pinGap = e.clientY - box.top < box.height / 2 ? index : index + 1;
		if (e.dataTransfer) e.dataTransfer.dropEffect = draggingPin !== null ? 'move' : 'link';
	}
	function leavePins(e: DragEvent) {
		const area = e.currentTarget as HTMLElement;
		if (e.relatedTarget && area.contains(e.relatedTarget as Node)) return;
		cancelAnimationFrame(pinLeaveFrame);
		pinLeaveFrame = requestAnimationFrame(() => (pinGap = null));
	}
	/** Land what is in the air among the pins, at `gap`. */
	async function dropAmongPins(e: DragEvent, gap: number | null) {
		const pinId = draggingPin;
		const url = draggingRecent;
		if (pinId === null && !(url && canPin(url))) return;
		e.preventDefault();
		e.stopPropagation();
		endDrag();
		const to = gap ?? pinsStore.pins.length;
		if (pinId !== null) {
			const from = pinsStore.pins.findIndex((p) => p.id === pinId);
			const at = from < to ? to - 1 : to;
			if (from >= 0 && at !== from) movePin(from, at);
			return;
		}
		let pin: Pin;
		try {
			pin = await pinsStore.add(url!);
		} catch {
			toast.error("Your server couldn't pin that", { description: 'Nothing changed. Try again' });
			return;
		}
		// Pinned, at the end. If the move fails, the place is the only part that did.
		const from = pinsStore.pins.findIndex((p) => p.id === pin.id);
		if (from >= 0 && to < from) movePin(from, to);
	}
	async function unpinDropped(e: DragEvent) {
		const pinId = draggingPin;
		if (pinId === null) return;
		e.preventDefault();
		endDrag();
		await pinsStore.remove(pinId).catch(() => toast.error("Your server couldn't unpin that", { description: 'Nothing changed. Try again' }));
	}

	/** A section takes a drop: Projects a row to start a project with, Recents a pin to unpin, Pinned a row to pin. */
	function headTakes(e: DragEvent, id: string): boolean {
		if (id === 'threads') return draggingProjectId === null && isRefDrag(e);
		if (id === 'recent') return draggingPin !== null;
		if (id === 'pins') return draggingRecent !== null && canPin(draggingRecent);
		return false;
	}
	function overHead(e: DragEvent, id: string) {
		if (!headTakes(e, id)) return;
		e.preventDefault();
		cancelAnimationFrame(headLeaveFrame);
		headDrop = id as typeof headDrop;
		if (e.dataTransfer) e.dataTransfer.dropEffect = id === 'recent' ? 'move' : 'link';
	}
	// Leaving takes the tint away a frame later, unless a dragover comes
	// first: dragleave fires on every child boundary (see the doors' line).
	function leaveHead(id: string) {
		cancelAnimationFrame(headLeaveFrame);
		headLeaveFrame = requestAnimationFrame(() => {
			if (headDrop === id) headDrop = null;
		});
	}
	function dropOnHead(e: DragEvent, id: string) {
		if (!headTakes(e, id)) return;
		if (id === 'recent') return void unpinDropped(e);
		if (id === 'pins') return void dropAmongPins(e, null);
		const url = droppedRefUrl(e);
		if (!url) return;
		e.preventDefault();
		const from = childFrom;
		childFrom = null;
		const copy = e.altKey;
		endDrag();
		// As Add to project's New project does: the thing is filed and you
		// stay where you are. Dragged out of a project it moves, as it does
		// onto another project's row.
		newProjectDialog.open({
			onOpen: () => {},
			onMade: async (project) => {
				await fileIntoProject(project, url);
				if (from && from.url === url && !copy && !url.startsWith('/chat/')) {
					await projectStore.removeItem(from.project, url).catch((err) => console.error('[HomePanel] move failed:', err));
				}
			},
		});
	}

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
		cancelAnimationFrame(pinLeaveFrame);
		cancelAnimationFrame(headLeaveFrame);
		draggingPin = null;
		pinGap = null;
		headDrop = null;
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

	// ── Recents and Earlier ────────────────────────────────────────────────
	// Recents sorts for the main item (sidebar/earlier): what is related to
	// it first, then the rest by when they last changed or you last opened
	// them. Rows are placed when the main item changes and keep their places
	// until it changes again. A row nobody opened or changed for a day folds
	// into Earlier, unless it is pinned, related or on screen.
	loadRecentSources();
	const main = $derived(windowShellStore.main);
	/** The main item's project, which Recents names and sorts for. */
	const mainProject = $derived(main ? projectOfTab(main) : null);
	$effect(() => {
		const id = mainProject?.id;
		if (id && !projectStore.getCached(id)) void projectStore.get(id).catch(() => {});
	});
	const recentsLive = $derived(recentRows({ sidebar: true, project: mainProject?.id ?? null }));
	// What the server relates to the main item: links either way, and people
	// both name (`getRelated`). One read per main item, and the next aborts it.
	const mainRoute = $derived(main?.route ?? '');
	let linked = $state.raw<{ route: string; routes: readonly string[] }>({ route: '', routes: [] });
	$effect(() => {
		const route = mainRoute;
		if (!hasRelated(route)) return;
		const ask = new AbortController();
		getRelated(route, ask.signal).then(
			(answer) => {
				if (!ask.signal.aborted) linked = { route, routes: answer.routes };
			},
			// A server older than the read answers 404, and one out of reach
			// fails. Recents then sorts by the project alone.
			() => {},
		);
		return () => ask.abort();
	});
	const related = $derived(relatedRoutes(mainProject?.id ?? null, linked.route === mainRoute ? linked.routes : []));

	function stamp(iso: string | null | undefined): number {
		if (!iso) return 0;
		const t = Date.parse(iso);
		return Number.isNaN(t) ? 0 : t;
	}

	/**
	 * When a pinned thing last changed or was opened, so its row can say
	 * "12m". A pin with neither uses when it was pinned.
	 */
	function touchedAt(url: string, pinnedAt: string | null | undefined): number {
		const ref = parseRef(url);
		let changed = 0;
		if (ref?.kind === 'chat') {
			const s = chatSessions.sessions.find((s) => s.conversation_id === ref.id);
			changed = stamp(s?.last_message_at || s?.last_updated);
		} else if (ref?.kind === 'page') {
			changed = stamp(pagesStore.pages.find((p) => p.id === ref.id)?.updated_at);
		} else if (ref?.kind === 'project') {
			changed = stamp(projectStore.projects.find((p) => p.id === ref.id)?.updated_at);
		}
		const visit = visitOf(url);
		const visited = visit ? visits.lastVisit(visit.kind, visit.id) : 0;
		return Math.max(changed, visited) || stamp(pinnedAt);
	}

	/** What a placing reads, at the moment it places. A page beside the main item is on screen too. */
	function placeContext(): PlaceContext {
		return untrack(() => ({
			now: Date.now(),
			related,
			onScreen: new Set(windowShellStore.shownTabs.map((t) => t.route)),
		}));
	}
	let placed = $state.raw<ReadonlyMap<string, Placement>>(new Map());
	// The stores fill over the first second or so, and the visits that date
	// most rows come last. Until then every change places the rows again.
	let settled = $state(false);
	onMount(() => {
		let gone = false;
		const wait = new Promise((done) => setTimeout(done, 1500));
		void Promise.all([visits.loadRecent(), wait]).then(() => {
			if (gone) return;
			settled = true;
			placeAgain();
		});
		return () => (gone = true);
	});
	// A row the list has not seen is placed when it appears; a new chat or
	// page joins at the top.
	$effect.pre(() => {
		const rows = recentsLive;
		const all = !settled;
		untrack(() => {
			const next = all ? placeAll(rows, placeContext()) : placeNew(rows, placed, placeContext());
			if (next !== placed) placed = next;
		});
	});

	// While the pointer or the keyboard is in the sidebar, Recent keeps its
	// places: opening a row changes the main item, and a list that reorders
	// while you click down it moves the row you were reaching for. Something
	// new still joins at the top. Leave the sidebar and the rows move to
	// their new places.
	let holding = false;
	let placeOnRelease = false;
	// A re-sort glides on the snappy spring (about 425 ms) and a row that
	// joins without a partner fades in. Rows that move for anything else keep
	// MOVE_MS. The motion below reads this while the re-sort plays.
	let resorting = false;
	let resortTimer: ReturnType<typeof setTimeout> | undefined;
	function placeAgain() {
		if (holding) {
			placeOnRelease = true;
			return;
		}
		resorting = true;
		clearTimeout(resortTimer);
		resortTimer = setTimeout(() => (resorting = false), SNAPPY_CURVE.duration);
		placed = placeAll(untrack(() => recentsLive), placeContext());
	}
	/** What the places are for: the main item and what is related to it. */
	const placeKey = $derived(`${main?.route ?? ''}\n${[...related].sort().join(' ')}`);
	// The main item, its project's detail and the server's read arrive a
	// moment apart. Waiting until they stop changing moves the rows once.
	const SETTLE_MS = 150;
	$effect(() => {
		void placeKey;
		const wait = setTimeout(() => untrack(placeAgain), SETTLE_MS);
		return () => clearTimeout(wait);
	});

	$effect(() => {
		const column = spacerEl?.closest<HTMLElement>('.sidebar-column');
		if (!column) return;
		// A row clicked with the mouse keeps focus, so only keyboard focus
		// (`:focus-visible`) holds; otherwise the rows would wait for a click
		// somewhere else.
		const keyed = (el: Element | null) => !!el && column.contains(el) && el.matches(':focus-visible');
		const hold = () => {
			holding = true;
		};
		const holdKeyed = (event: FocusEvent) => {
			if (keyed(event.target as Element)) holding = true;
		};
		const release = () => {
			// focusout fires before focus lands on its next element.
			setTimeout(() => {
				if (column.matches(':hover') || keyed(document.activeElement)) return;
				holding = false;
				if (!placeOnRelease) return;
				placeOnRelease = false;
				placeAgain();
			});
		};
		column.addEventListener('pointerenter', hold);
		column.addEventListener('pointerleave', release);
		column.addEventListener('focusin', holdKeyed);
		column.addEventListener('focusout', release);
		return () => {
			column.removeEventListener('pointerenter', hold);
			column.removeEventListener('pointerleave', release);
			column.removeEventListener('focusin', holdKeyed);
			column.removeEventListener('focusout', release);
		};
	});

	// What Recent shows: every kind, or one. Remembered per browser, like a
	// fold, because it says how you want the column to look.
	type RecentFilter = 'all' | RecentKind;
	const RECENT_FILTERS: { id: RecentFilter; label: string; plural: string; seeAll: () => void }[] = [
		{ id: 'all', label: 'Everything', plural: 'things', seeAll: () => openRecents() },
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
		recentFilter === 'all' ? recentsLive.filter((r) => r.kind !== 'skill') : recentsLive.filter((r) => r.kind === recentFilter),
	);
	// The sidebar does not scroll. Recents is the last group and shows as
	// many whole rows as fit under it, up to RECENTS_CAP. A shorter window
	// shows fewer, and Earlier holds the rest.
	let recentZoneEl: HTMLDivElement | undefined = $state();
	let recentRoom = $state(Infinity);
	// Pinned is a group of its own, so Recents' filter does not narrow it.
	const pinsShown = $derived(pinsStore.pins);
	const arranged = $derived(arrange(recentsFiltered, placed));
	const recentFit = $derived(Math.min(RECENTS_CAP, arranged.recent.length, recentRoom));
	const recentsShown = $derived(arranged.recent.slice(0, recentFit));
	/** Earlier: the quiet rows, and any Recents had no room for. */
	const earlierRows = $derived([...arranged.recent.slice(recentFit), ...arranged.earlier]);
	// Earlier's own row and Show all take two rows of the room.
	const earlierRoom = $derived(Math.min(EARLIER_CAP, recentRoom - recentsShown.length - 2));
	const earlier = $derived(earlierDays(earlierRows, placed, earlierRoom, Date.now()));

	/** Earlier opens in place under Recents. Projects, above it, fold while it is open to give it room. */
	let earlierOpen = $state(false);
	// Its rows stay through the fold shut, so they fold instead of vanishing.
	let earlierDrawn = $state(false);
	$effect(() => {
		if (earlierOpen) return void (earlierDrawn = true);
		const timer = setTimeout(() => (earlierDrawn = false), 320);
		return () => clearTimeout(timer);
	});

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
		// The doors, Pinned and Projects above Recents move it down when
		// they grow, and they share its parent. Recents' own rows change the
		// parent's height too, but not where its rows start, so the count
		// settles.
		if (zone.parentElement) observer.observe(zone.parentElement);
		measure();
		return () => observer.disconnect();
	});
	const recentLabel = $derived(recentFilter === 'all' ? 'Recents' : `Recent ${filterDef.plural}`);
	/** What Recents sorts for, named after its label: the main item's project, or today. */
	const recentFor = $derived(mainProject?.label ?? 'Today');

	function recentFilterMenu(): ContextMenuItem[] {
		return RECENT_FILTERS.map((f) => ({
			id: `recent-${f.id}`,
			label: f.label,
			role: 'menuitemradio',
			checked: recentFilter === f.id,
			action: () => setRecentFilter(f.id),
		}));
	}

	function openRecents() {
		windowShellStore.open('/recents', { label: 'Recents', focusExisting: true });
	}

	function openAllChats() {
		windowShellStore.open('/chat-history', { label: 'All chats', focusExisting: true });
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
		// own height instead of crossing the column. In a re-sort it fades, and
		// the rows around it glide to make room.
		fallback: (node) =>
			resorting
				? fade(node, { duration: moving() ? SNAPPY_CURVE.duration : 0 })
				: slide(node, { duration: moving() ? MOVE_MS : 0, easing: easePremium }),
	});

	/** How a moving row travels: on the spring in a re-sort, else on MOVE_MS. */
	const travel = () =>
		resorting
			? { duration: moving() ? SNAPPY_CURVE.duration : 0, easing: SNAPPY_CURVE.ease }
			: { duration: moving() ? MOVE_MS : 0, easing: easePremium };
	const rowOut = (node: Element, key: string) =>
		moving() ? sendRow(node, { key, ...travel() }) : { duration: 0 };
	const rowIn = (node: Element, key: string) =>
		moving() ? receiveRow(node, { key, ...travel() }) : { duration: 0 };
	const rowFlip = (node: Element, rects: { from: DOMRect; to: DOMRect }) => flip(node, rects, travel());

	/** Fold state, keyed so a future group costs one string. */
	const zoneId = (id: string) => `chats.${id}`;
	const folded = (id: string) => sidebarZones.isCollapsed(zoneId(id));
	/** Shut as drawn: folded, or Projects while Earlier is open. Earlier does not change the remembered fold. */
	const shut = (id: string) => folded(id) || (id === 'threads' && earlierOpen);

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
		// Projects shut by an open Earlier: the press closes Earlier and
		// shows them, whatever their remembered fold.
		if (id === 'threads' && earlierOpen) {
			earlierOpen = false;
			if (!folded(id)) return;
		}
		if (id === 'recent' && !folded(id)) earlierOpen = false;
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

	const activeRoute = $derived(windowShellStore.main?.route ?? null);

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

	function openPages() {
		windowShellStore.open('/page', { label: 'Pages', focusExisting: true });
	}

	function openInbox() {
		windowShellStore.open('/inbox', { label: 'Inbox', focusExisting: true });
	}

	function openWiki() {
		windowShellStore.open('/wiki', { label: 'Wiki', focusExisting: true });
	}

	function openSkills() {
		windowShellStore.open(SKILLS_ROUTE, { label: 'Skills', focusExisting: true });
	}

	/**
	 * What each door does: the Inbox, the Wiki and Skills open their front
	 * pages. No door shows a count: what is on a page does not nag from the
	 * sidebar. A door is the selected row while the main view is its front
	 * page; the Inbox's tabs and views are still the Inbox.
	 */
	const doorActions: Record<DoorId, { open: () => void; route: string; key?: string }> = {
		threads: { open: openInbox, route: '/inbox' },
		wiki: { open: openWiki, route: '/wiki' },
		skills: { open: openSkills, route: SKILLS_ROUTE },
	};
	const activePath = $derived(activeRoute?.split('?')[0] ?? null);

	// ── Create and Go to ───────────────────────────────────────────────────
	// The two rows under the doors. Each opens its menu beside it when the
	// pointer rests there, and the menu goes when the pointer leaves both
	// (`contextMenu.hoverOwned`). Pressed, by pointer, touch or Enter, the
	// menu stays until a choice or a press elsewhere.
	type Verb = 'create' | 'go-to';
	const VERBS: { id: Verb; label: string; glyph: string }[] = [
		{ id: 'create', label: 'Create', glyph: 'plus' },
		{ id: 'go-to', label: 'Go to', glyph: 'go-to' },
	];
	/** How long the pointer rests on a row before its menu opens, so crossing the row opens nothing. */
	const VERB_REST_MS = 120;
	let verbTimer: ReturnType<typeof setTimeout> | undefined;
	let verbOpen = $state<Verb | null>(null);
	/** The items this panel last showed, to tell its menu from any other that opened since. */
	let verbItems: ContextMenuItem[] | null = null;
	const verbShown = $derived(contextMenu.visible && contextMenu.items === verbItems ? verbOpen : null);

	function showVerb(row: HTMLElement, verb: Verb, hover: boolean) {
		clearTimeout(verbTimer);
		// The sidebar can be hidden while the pointer was resting on the row.
		if (!row.isConnected) return;
		const r = row.getBoundingClientRect();
		showSidebarMenu(verb, { x: r.left, y: r.top, width: r.width, height: r.height }, { hover, inbox: sidebarDoors.hidden.has('threads') });
		verbItems = contextMenu.items;
		verbOpen = verb;
	}

	function restOnVerb(e: PointerEvent, verb: Verb) {
		// A pointer with a button down is selecting or dragging across the row.
		if (e.pointerType !== 'mouse' || e.buttons !== 0 || staleHover) return;
		// A menu that was pressed open is not replaced by a passing pointer.
		if (contextMenu.visible && !contextMenu.hoverOwned) return;
		if (verbShown === verb) return;
		const row = e.currentTarget as HTMLElement;
		clearTimeout(verbTimer);
		// From one row's open menu to the other's there is nothing to wait for.
		verbTimer = setTimeout(() => showVerb(row, verb, true), verbShown ? 0 : VERB_REST_MS);
	}

	/** The main view is a new chat, empty and not temporary. No Recents row stands for it, so Create does. */
	const onNewChat = $derived(!!activeRoute && isNewChat(activeRoute) && !isTemporaryRoute(activeRoute));

	// ── arranging the doors ────────────────────────────────────────────────

	const doors = $derived(sidebarDoors.visible);

	// The age on a row ("12m") is read from the clock, so it moves on without
	// a store change. Half a minute is finer than the label, which counts minutes.
	let now = $state(Date.now());
	onMount(() => {
		void sidebarDoors.load();
		inboxDot.start();
		const clock = setInterval(() => (now = Date.now()), 30_000);
		return () => clearInterval(clock);
	});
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

	/** Chats, pages and projects own their names; nothing else here has one to change. */
	function canRename(url: string): boolean {
		return !!ownedRef(url);
	}

	/** A row's open: ⌘-click (Ctrl on Windows and Linux) opens it in a new tab. */
	function openFromRow(e: MouseEvent, url: string, title: string, open: () => void) {
		if (renaming?.url === url) return;
		// ⌘-click opens it side by side, keeping what you were looking at. On a
		// Mac, Ctrl-click is a right-click and opens the row's menu instead.
		if ((isAppleKeyboard ? e.metaKey : e.ctrlKey) && !isExternal(url)) windowShellStore.openBeside(url, { label: title });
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

	/** A pin's name: the thing's own, as your server and the stores have it. */
	function pinTitle(pin: Pin): string {
		return identityOf(pin.url, { kind: pin.kind, title: pin.title ?? pin.label, icon: pin.icon, color: pin.color }).title;
	}

	/** The glyph a pin starts with, so a chat, a page and a wiki entry can be told apart in one list. */
	function pinIcon(pin: Pin): string {
		const kind = parseRef(pin.url)?.kind;
		if (kind === 'project') return 'atlas:projects';
		return identityOf(pin.url, { kind: pin.kind, title: pin.title ?? pin.label, icon: pin.icon, color: pin.color }).icon ?? memberIcon(pin.url);
	}

	function openPin(pin: Pin) {
		const title = pinTitle(pin);
		if (isExternal(pin.url)) window.open(pin.url, '_blank', 'noopener');
		else windowShellStore.open(pin.url, { label: title, focusExisting: true });
	}

	/** A pin's menu: open it, and Unpin. */
	function pinMenu(pin: Pin): ContextMenuItem[] {
		const title = pinTitle(pin);
		const items: ContextMenuItem[] = isExternal(pin.url) ? [] : openMenuItems(pin.url, title);
		const unpin = pinMenuItem({ url: pin.url }, { dividerBefore: items.length > 0 });
		return unpin ? [...items, unpin] : items;
	}

	/** Alt and an arrow move a pin, as they move a project. */
	function movePin(from: number, to: number) {
		void pinsStore.reorder(from, to).catch(() => {
			toast.error("Your server couldn't move that pin", { description: 'It is back where it was. Try again' });
		});
	}

	/** A Recent row opens its thing, in the tab already showing it if there is one. */
	function openRecent(row: RecentRow) {
		windowShellStore.open(row.url, { label: row.title, focusExisting: true });
	}

	/** A Recent row's menu is its thing's menu; a task or skill gets the shared verbs. */
	function recentMenu(row: RecentRow): ContextMenuItem[] {
		if (row.kind === 'chat') return chatMenu(row.session);
		if (row.kind === 'page') return pageMenu(row.page);
		if (row.kind === 'project') {
			return projectRowMenuItems(row.project, { rename: () => startRename(row.url, row.title, 'project') });
		}
		// One web page is one native view, shown in one place, so it does
		// not open beside.
		if (row.kind === 'web') {
			return [{ id: 'close', label: 'Close page', icon: 'mynaui:x', action: () => webPages.close(row.web.id) }];
		}
		return openMenuItems(row.url, row.title);
	}

	/** The ⋯ button and the right-click share one menu per row. */
	function showMenu(e: MouseEvent, items: ContextMenuItem[]) {
		e.preventDefault();
		e.stopPropagation();
		contextMenu.show({ x: e.clientX, y: e.clientY }, items);
	}

	/** The pin at a pinned row's end unpins it, so it takes one click. */
	function unpinFromRow(e: MouseEvent, pin: Pin) {
		e.preventDefault();
		e.stopPropagation();
		pinsStore.remove(pin.id).catch(() => toast.error("Your server couldn't unpin that", { description: 'Nothing changed. Try again' }));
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
     not a rule. They wear Atlas like every nav door in the shell. -->
<div
	class="panel-doors"
	class:behind-menu={sidebarState.headMenuOpen}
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
		<!-- The slot moves as one when doors are reordered. -->
		<div class="door-slot" animate:rowFlip>
		<!-- A div, not a button, so a door's + can be a real button inside it. -->
		<div
			class="panel-row panel-door drop-slot"
			class:active={activePath === act.route}
			class:drop-before={doorLine === index}
			class:drop-after={doorLine === doors.length && index === doors.length - 1}
			class:dragging={draggingDoorId === door.id}
			class:stale-hover={staleHover}
			role="link"
			tabindex="0"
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
				// The keyboard's drag, as on a project.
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
		>
			<!-- The same icon as the hidden sidebar's (SidebarRail): it moves between them. -->
			<span class="door-glyph" data-rail-key={`door:${door.id}`}><AtlasIcon name={door.glyph} size={ROW_GLYPH_PX} stroke={ROW_GLYPH_STROKE} bare fillable /></span>
			<span class="panel-row-text">{door.label}</span>
			{#if door.id === 'threads' && inboxDot.shown}
				{@render newDot()}
			{/if}
			{#if act.key}
				<span class="door-key" aria-hidden="true">{shortcuts.format(act.key)}</span>
			{/if}
		</div>
		</div>
	{/each}
	<!-- Create and Go to: each row's menu opens beside it, on hover and on a
	     press. The chevron says so as the pointer arrives. -->
	{#each VERBS as verb (verb.id)}
		<div class="door-slot">
			<button
				type="button"
				class="panel-row panel-door verb-row"
				class:active={verb.id === 'create' && onNewChat}
				class:open={verbShown === verb.id}
				class:stale-hover={staleHover}
				aria-haspopup="menu"
				aria-expanded={verbShown === verb.id}
				onpointerenter={(e) => restOnVerb(e, verb.id)}
				onpointerleave={() => clearTimeout(verbTimer)}
				onclick={(e) => showVerb(e.currentTarget, verb.id, false)}
			>
				<span class="door-glyph" data-rail-key={verb.id === 'go-to' ? 'verb:go-to' : undefined}><AtlasIcon name={verb.glyph} size={ROW_GLYPH_PX} stroke={ROW_GLYPH_STROKE} bare /></span>
				<span class="panel-row-text">{verb.label}</span>
				<svg class="verb-chev" width="9" height="6" viewBox="0 0 10 6" fill="none" aria-hidden="true">
					<path d="M1 1l4 4 4-4" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" />
				</svg>
			</button>
		</div>
	{/each}
</div>

<!-- A group's head is a row, the size of the rows under it. Pressing it
     folds the group; the chevron says so on approach and stays while the
     group is shut, because a folded group has to be able to say so. Absence
     reads as missing data, not a decision.
     A head given `open` is a place of its own: the row opens that page and
     its chevron, a button of its own, folds the group. Projects and Recents
     are such heads: each has a page that lists all of them. -->
{#snippet groupHead(id: string, label: string, rows: number, action?: import('svelte').Snippet, actionShown = false, open?: () => void, sortsFor?: string)}
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div
		class="group-head"
		class:folded={shut(id)}
		class:drop-target={headDrop === id}
		style={foldStyle(rows)}
		ondragover={(e) => overHead(e, id)}
		ondragleave={() => leaveHead(id)}
		ondrop={(e) => dropOnHead(e, id)}
	>
		{#if open}
			<button type="button" class="group-label" onclick={open}>
				<span>{label}</span>
				{#if sortsFor}
					<span class="group-for">{sortsFor}</span>
				{/if}
			</button>
			<button
				type="button"
				class="group-label group-toggle group-fold"
				aria-expanded={!shut(id)}
				aria-label={shut(id) ? `Show ${label.toLowerCase()}` : `Hide ${label.toLowerCase()}`}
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
				aria-expanded={!shut(id)}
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

<!-- How long ago, beside the controls that appear under the pointer: "12m", "3h", "2d". -->
{#snippet rowAge(at: number)}
	{@const age = compactAge(at, now)}
	{#if age}
		<span class="row-age" aria-label={age.words}>{age.short}</span>
	{/if}
{/snippet}

<!-- One row for every kind. No glyph: Recent is a list of titles, and they
     start under the group's label. Ten repeated marks would make it a second
     block of doors. When a title is cut off, its tooltip gives it in full
     and says what kind of thing it is. Under Earlier (`at`) the row starts
     under Earlier's label and ends in the time it was last opened or
     changed, which gives way to its controls on hover. -->
{#snippet recentRow(row: RecentRow, at?: number)}
	{@const chatId = row.kind === 'chat' ? row.session.conversation_id : null}
	{@const home = row.kind === 'chat' && row.session.project_id ? projectStore.byId(row.session.project_id) : undefined}
	<div
		class="panel-row panel-row-has-actions"
		class:earlier-item={at !== undefined}
		class:has-age={row.ts > 0}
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
		{#if at !== undefined}
			<span class="row-when">{formatDateTime(at, { hour: 'numeric', minute: '2-digit' })}</span>
		{/if}
		<span class="row-actions">
			{@render rowAge(row.ts)}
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

<!-- Your server put something new in the Inbox, or filed something into a
     tracked project, since you last opened it. One mark, no number: it
     says there is news, never how much. -->
{#snippet newDot()}
	<span class="row-unread new-dot" role="img" aria-label="Something new"></span>
{/snippet}

<!-- A reply landed while the chat was off screen. It sits where the row's
     controls appear, and gives way to them on hover. -->
{#snippet unreadDot(chatId: string | null)}
	{#if chatId && chatActivity.unread(chatId)}
		<span class="row-unread" role="img" aria-label="New reply"></span>
	{/if}
{/snippet}

{#if pinsShown.length > 0}
<!-- Pinned: what you keep at hand, of any kind, in your order. A Recent row
     dropped on the head or among the rows is pinned. -->
<div class="pinned-zone" role="group" aria-label="Pinned">
	{@render groupHead('pins', 'Pinned', pinsShown.length)}
	<div class="sidebar-expandable fold" class:expanded={!folded('pins')} inert={folded('pins')} style={foldStyle(pinsShown.length)}>
		<div class="sidebar-expandable-inner">
			<!-- svelte-ignore a11y_no_static_element_interactions -->
			<div class="pins" ondragleave={leavePins}>
				{#each pinsShown as pin, index (pin.id)}
					{@const title = pinTitle(pin)}
					{@const at = touchedAt(pin.url, pin.pinned_at)}
					{@const ref = parseRef(pin.url)}
					{@const project = ref?.kind === 'project' ? projectStore.byId(ref.id) : undefined}
					<div class="row-slot" animate:rowFlip>
						<div
							class="panel-row panel-row-has-actions pin-row drop-slot"
							class:has-age={at > 0}
							class:active={activeRoute === pin.url}
							class:drop-before={pinLine === index}
							class:drop-after={pinLine === pinsShown.length && index === pinsShown.length - 1}
							class:dragging={draggingPin === pin.id}
							class:stale-hover={staleHover}
							draggable="true"
							ondragstart={(e) => {
								liftRow(e);
								draggingPin = pin.id;
								// A pin of something a project can hold also drops on a
								// project, and on the Projects row.
								if (projectMemberUrl(pin.url)) startRefDrag(e, pin.url, title);
								else e.dataTransfer?.setData('text/plain', title);
								if (e.dataTransfer) e.dataTransfer.effectAllowed = 'all';
								setMentionDrag(e, pin.url, title);
							}}
							ondragend={endDrag}
							ondragover={(e) => overPin(e, index)}
							ondrop={(e) => void dropAmongPins(e, pinGap)}
							role="link"
							tabindex="0"
							data-tip={title}
							data-tip-clipped
							data-tip-side="right"
							aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
							onclick={(e) => openFromRow(e, pin.url, title, () => openPin(pin))}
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
							{#if project}
								<span class="pin-glyph" style={`color: ${projectColor(project)}`}><ProjectGlyph {project} size={14} inherit /></span>
							{:else}
								<span class="pin-glyph"><Icon icon={pinIcon(pin)} width="16" style="color: inherit" /></span>
							{/if}
							<span class="panel-row-text" data-tip-text>{title}</span>
							<span class="pin-mark" role="img" aria-label="Pinned"><Icon icon="mynaui:pin-solid" width="12" style="color: inherit" /></span>
							<span class="row-actions">
								{@render rowAge(at)}
								<button type="button" class="row-action" aria-label="More" onclick={(e) => showMenuFromButton(e, pinMenu(pin))}>
									<AtlasIcon name="more" size={14} bare />
								</button>
								<button type="button" class="row-action" aria-label="Unpin" data-tip="Unpin" onclick={(e) => unpinFromRow(e, pin)}>
									<Icon icon="mynaui:pin-solid" width="12" style="color: inherit" />
								</button>
							</span>
						</div>
					</div>
				{/each}
			</div>
		</div>
	</div>
</div>
{/if}

{#if activeProjects.length > 0}
<!-- Projects: every active project, in your order. A row takes a dropped row
     or tab; one project opens at a time to show what is in it. -->
<div class="projects-zone" role="group" aria-label="Projects">
	{@render groupHead('threads', 'Projects', Math.max(1, sidebarProjects.length), projectHeadActions, false, openProjects)}
	<div class="sidebar-expandable fold" class:expanded={!shut('threads')} inert={shut('threads')}>
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<div
			class="sidebar-expandable-inner"
			class:parting={draggingProjectId !== null && moving()}
			bind:this={projectsInner}
			ondragover={(e) => {
				if (draggingProjectId === null) return;
				e.preventDefault();
				projectGap = gapAt(e.clientY);
				if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
			}}
			ondrop={dropProject}
		>
			{#each sidebarProjects as t, index (t.id)}
				{@const open = openProjectId === t.id}
				{@const shift = partShift(index)}
				<div class="row-slot" animate:rowFlip style:transform={shift ? `translateY(${shift}px)` : null}>
					<div
						class="panel-row project-row panel-row-has-actions"
						class:active={activeRoute === `/project/${t.id}`}
						class:drop-target={projectDropTarget === t.id || dndManager.projectTarget === t.id}
						class:dragging={draggingProjectId === t.id}
						class:stale-hover={staleHover}
						{...{ [PROJECT_DROP_ATTR]: t.id }}
						role="link"
						tabindex="0"
						data-tip={t.name}
						data-tip-clipped
						data-tip-side="right"
						aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
						draggable="true"
						ondragstart={(e) => {
							liftRow(e);
							captureSlots();
							draggingProjectId = t.id;
							if (e.dataTransfer) {
								e.dataTransfer.setData('text/plain', t.name);
								e.dataTransfer.effectAllowed = 'move';
							}
							setMentionDrag(e, `/project/${t.id}`, t.name);
						}}
						ondragend={() => {
							draggingProjectId = null;
							projectGap = null;
							endDrag();
						}}
						ondragover={(e) => {
							// A project in hand is placed by the list around it.
							if (draggingProjectId !== null) return;
							if (isRefDrag(e)) {
								e.preventDefault();
								projectDropTarget = t.id;
								if (e.dataTransfer) e.dataTransfer.dropEffect = e.altKey ? 'copy' : 'link';
							}
						}}
						ondragleave={() => {
							if (projectDropTarget === t.id) projectDropTarget = null;
						}}
						ondrop={(e) => {
							if (draggingProjectId !== null) return;
							void dropOnProject(e, t);
						}}
						onclick={(e) => openFromRow(e, `/project/${t.id}`, t.name, () => openProject(t))}
						{@attach prefetchOnHover(`/project/${t.id}`)}
						onkeydown={(e) => {
							if ((e.key === 'Enter' || e.key === ' ') && e.target === e.currentTarget) {
								e.preventDefault();
								openProject(t);
							} else if (e.key === 'ArrowRight' && !open) {
								toggleProject(t.id);
							} else if (e.key === 'ArrowLeft' && open) {
								toggleProject(t.id);
							} else if (e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
								e.preventDefault();
								const row = e.currentTarget as HTMLElement;
								// Down from the last one shown would move it out of sight.
								const to = index + (e.key === 'ArrowUp' ? -1 : 1);
								if (to < sidebarProjects.length) moveProject(index, to);
								void tick().then(() => row.focus());
							}
						}}
						oncontextmenu={(e) => showMenu(e, projectRowMenuItems(t, { rename: () => startRename(`/project/${t.id}`, t.name, 'project') }))}
					>
						<!-- The glyph stands where a door's glyph does. Under the
						     pointer, or with the keyboard on it, the chevron that
						     opens the project takes its place. -->
						<span class="project-lead">
							<span class="project-glyph" data-rail-key={`project:${t.id}`} style={`--project-color: ${projectColor(t)}`}><ProjectGlyph project={t} size={14} inherit /></span>
							<button
								type="button"
								class="project-chev"
								aria-expanded={open}
								aria-label={open ? `Close ${t.name}` : `Open ${t.name}`}
								onclick={(e) => {
									e.stopPropagation();
									toggleProject(t.id);
								}}
							>
								<svg width="9" height="6" viewBox="0 0 10 6" fill="none" aria-hidden="true" class:turned={open}>
									<path d="M1 1l4 4 4-4" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" />
								</svg>
							</button>
						</span>
						{#if renaming?.url !== `/project/${t.id}`}
							<span class="panel-row-text project-name" class:flipping={numbersShown} data-tip-text>
								<span class="project-name-text">{t.name}</span>
								<span class="project-name-key" aria-hidden="true">{modKey}{index + 1}</span>
							</span>
						{:else}
							{@render rowTitle(`/project/${t.id}`, t.name, false)}
						{/if}
						{#if t.has_unseen}
							{@render newDot()}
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
					<!-- A project opens and shuts as a group does (.fold). A shut
					     project's rows are out of reach, and only the open project
					     and the one folding shut have rows at all. -->
					<div class="sidebar-expandable fold" class:expanded={open} inert={!open} style={foldStyle(PROJECT_CHILDREN)}>
						<div class="sidebar-expandable-inner">
					{#if open || closingProjectId === t.id}
						{@const kids = projectChildren(t.id)}
						<div class="project-kids" role="group" aria-label={`In ${t.name}`}>
							{#each kids.slice(0, PROJECT_CHILDREN) as kid (kid.url)}
								<div
									class="panel-row project-kid"
									class:active={activeRoute === kid.url}
									role="link"
									tabindex="0"
									data-tip={kid.title}
									data-tip-clipped
									data-tip-side="right"
									draggable="true"
									ondragstart={(e) => {
										liftRow(e);
										childFrom = { project: t.id, url: kid.url };
										startRefDrag(e, kid.url, kid.title);
										setMentionDrag(e, kid.url, kid.title);
										if (e.dataTransfer) e.dataTransfer.effectAllowed = 'all';
									}}
									ondragend={() => {
										childFrom = null;
										endDrag();
									}}
									onclick={(e) => openFromRow(e, kid.url, kid.title, () => windowShellStore.open(kid.url, { label: kid.title, focusExisting: true }))}
									{@attach prefetchOnHover(kid.url)}
									onkeydown={(e) => {
										if ((e.key === 'Enter' || e.key === ' ') && e.target === e.currentTarget) {
											e.preventDefault();
											windowShellStore.open(kid.url, { label: kid.title, focusExisting: true });
										}
									}}
								>
									<Icon icon={kid.icon} width="14" />
									<span class="panel-row-text" data-tip-text>{kid.title}</span>
								</div>
							{/each}
							<!-- The project's own row opens its page, which lists the rest. -->
							{#if kids.length === 0}
								<div class="panel-row panel-empty project-kid">Nothing in it yet</div>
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

<!-- Shown while there is a project too: with every chat filed, the Recents
     row is still the way to all of them. -->
{#if recentsLive.length > 0 || pinsStore.pins.length > 0 || activeProjects.length > 0}
<!-- A pin dropped in Recents is unpinned: the Recents row shows the tint. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
	class="recent-zone"
	bind:this={recentZoneEl}
	ondragover={(e) => overHead(e, 'recent')}
	ondragleave={() => leaveHead('recent')}
	ondrop={(e) => dropOnHead(e, 'recent')}
>
	{@render groupHead('recent', recentLabel, Math.max(1, recentsShown.length), recentHeadActions, recentFilter !== 'all', () => filterDef.seeAll(), recentFor)}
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
			<!-- Earlier: what went quiet, as the last row. It opens in place,
			     grouped by the day each was last opened or changed, and ends in
			     Show all. No counts: a day's label says when, never how many. -->
			{#if earlierRows.length > 0}
				<button
					type="button"
					class="panel-row earlier-row"
					aria-expanded={earlierOpen}
					onclick={() => (earlierOpen = !earlierOpen)}
					onkeydown={(e) => {
						if (e.key === 'ArrowRight' && !earlierOpen) earlierOpen = true;
						else if (e.key === 'ArrowLeft' && earlierOpen) earlierOpen = false;
					}}
				>
					<AtlasIcon name="earlier" size={ROW_GLYPH_PX} stroke={ROW_GLYPH_STROKE} bare />
					<span class="panel-row-text">Earlier</span>
					<svg class="earlier-chev" class:turned={earlierOpen} width="9" height="6" viewBox="0 0 10 6" fill="none" aria-hidden="true">
						<path d="M1 1l4 4 4-4" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" />
					</svg>
				</button>
				<div class="sidebar-expandable fold" class:expanded={earlierOpen} inert={!earlierOpen} style={foldStyle(EARLIER_CAP)}>
					<div class="sidebar-expandable-inner" role="group" aria-label="Earlier">
						{#if earlierDrawn}
							{#each earlier as day (day.label)}
								<div class="earlier-day">{day.label}</div>
								{#each day.rows as { row, at } (row.url)}
									<div class="row-slot" in:rowIn={row.url} out:rowOut={row.url}>
										{@render recentRow(row, at)}
									</div>
								{/each}
							{/each}
							<button type="button" class="panel-row earlier-item earlier-all" onclick={() => filterDef.seeAll()}>
								<span class="panel-row-text">Show all</span>
							</button>
						{/if}
					</div>
				</div>
			{/if}
		</div>
	</div>
</div>
{/if}

{#snippet projectHeadActions()}
	<button type="button" class="row-action" aria-label="New project" data-tip="New project" onclick={() => newProjectDialog.open()}>
		<AtlasIcon name="plus" size={14} bare />
	</button>
{/snippet}

<div bind:this={spacerEl} class="fold-spacer" style="height: {foldSpacer}px" aria-hidden="true"></div>

<style>
	/* Projects: the glyph in the project's color, and a chevron that opens
	   it with its contents indented under it. */
	.project-lead {
		position: relative;
		display: grid;
		place-items: center;
		flex: none;
		width: 16px;
		height: 16px;
	}
	/* A project is its glyph in its own color, with no tile behind it, so
	   its row draws like the doors' and Recents' rows. */
	.project-glyph {
		display: grid;
		place-items: center;
		width: 16px;
		height: 16px;
		color: var(--project-color);
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}
	.project-chev {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		padding: 0;
		border: 0;
		/* A circle, like the fold chevrons beside Projects and Recents. */
		border-radius: 50%;
		background: transparent;
		color: var(--color-foreground-muted);
		opacity: 0;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}
	.project-chev svg {
		transform: rotate(-90deg);
		transition: transform var(--motion-hover-out) var(--ease-premium);
	}
	.project-chev svg.turned {
		transform: none;
	}
	.project-row:not(.stale-hover):hover .project-glyph,
	.project-row:has(.project-chev:focus-visible) .project-glyph {
		opacity: 0;
	}
	.project-row:not(.stale-hover):hover .project-chev,
	.project-chev:focus-visible {
		opacity: 1;
	}
	.project-chev:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}
	/* What is in an open project starts under the project's name. */
	/* The name and its number share one line; holding ⌘ swaps them. */
	.project-name {
		position: relative;
		overflow: hidden;
	}
	.project-name-text,
	.project-name-key {
		display: block;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
		transition: transform var(--motion-state) var(--ease-premium);
	}
	.project-name-key {
		position: absolute;
		inset: 0;
		transform: translateY(100%);
		color: var(--color-foreground-muted);
	}
	.project-name.flipping .project-name-text {
		transform: translateY(-100%);
	}
	.project-name.flipping .project-name-key {
		transform: translateY(0);
	}
	@media (prefers-reduced-motion: reduce) {
		.project-name-text,
		.project-name-key {
			transition: none;
		}
	}
	.project-kids {
		padding-left: calc(16px + var(--sidebar-interactive-gap));
	}

	/* Earlier is a row like a door: its glyph, its label, and a chevron
	   that turns as it opens. What it holds starts under its label, in the
	   quieter ink of a project's contents. */
	.earlier-row {
		color: var(--sidebar-ink);
	}
	.earlier-row > :global(.atlas-icon) {
		flex: none;
	}
	.earlier-chev {
		flex: none;
		margin-left: auto;
		margin-right: 8px;
		color: var(--color-foreground-subtle);
		transform: rotate(-90deg);
		transition: transform var(--motion-hover-out) var(--ease-premium);
	}
	.earlier-chev.turned {
		transform: none;
	}
	.panel-row.earlier-item {
		padding-left: calc(8px + 16px + var(--sidebar-interactive-gap));
		color: var(--color-foreground-muted);
	}
	.earlier-all {
		color: var(--color-foreground-subtle);
	}
	/* A day's label: quieter and shorter than a row, set on the rows'
	   column, with its air above it. */
	.earlier-day {
		display: flex;
		align-items: flex-end;
		height: 24px;
		padding: 0 8px 4px calc(8px + 16px + var(--sidebar-interactive-gap));
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
		user-select: none;
		-webkit-user-select: none;
	}
	/* The time a quiet row was last opened or changed, at its end. It gives
	   way to the row's controls on hover, as the unread dot does. */
	.row-when {
		flex: none;
		margin-left: 4px;
		font-size: var(--text-caption);
		font-variant-numeric: tabular-nums;
		color: var(--color-foreground-subtle);
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}
	.panel-row-has-actions:not(.stale-hover):is(:hover, :focus-within) .row-when {
		opacity: 0;
	}
	@media (prefers-reduced-motion: reduce) {
		.earlier-chev,
		.row-when {
			transition: none;
		}
	}
	.project-kid {
		color: var(--color-foreground-muted);
	}
	.project-kid :global(svg) {
		flex: none;
	}
	@media (prefers-reduced-motion: reduce) {
		.project-glyph,
		.project-chev,
		.project-chev svg {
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
		font-size: var(--chrome-label-font-size);
		color: inherit;
		border-radius: var(--sidebar-interactive-radius);
	}

	/* A label can shrink, so a long project name in it ends in an ellipsis
	   before the head's controls. */
	.group-label {
		min-width: 0;
	}

	.group-label > span {
		flex: none;
	}

	/* What Recents sorts for, after its label in fainter ink. */
	.group-label > .group-for {
		flex: 0 1 auto;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--color-foreground-disabled);
	}

	.group-for::before {
		content: '·';
		margin-right: 6px;
	}

	/* A head that only folds is one button the width of the row. */
	.group-whole {
		flex: 1;
		min-width: 0;
	}

	/* A head whose row opens a page folds from its chevron alone, which
	   sits right after the label. */
	.group-fold {
		align-self: center;
		justify-content: center;
		width: var(--row-action-size);
		height: var(--row-action-size);
		margin-left: 2px;
		padding: 0;
		/* A circle: the chevron is a lone glyph beside a label, and a round
		   fill reads as a toggle on it rather than a second row. */
		border-radius: 50%;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}

	/* The chevron's square fills under the pointer, as the head's other
	   controls do (.row-action). */
	.group-fold:hover {
		background: var(--active-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}

	.group-fold:active {
		background: var(--press-bg);
	}

	/* Its square is always there, so the chevron only fades in. */
	.group-head .group-fold .chev {
		width: 9px;
		margin-left: 0;
	}

	.group-rest {
		flex: 1;
		min-width: 0;
		height: 100%;
		padding: 0;
		border: none;
		background: none;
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

	/* A door's glyph wears the row's ink, so every glyph in the sidebar is
	   the same grey (--sidebar-ink, themes.css); pointing at the door brings
	   it up to the stronger ink with the word. */
	.panel-door > :global(.atlas-icon) {
		flex: none;
	}

	/* While a menu from the top row is open, the server menu (HeaderMark)
	   or the New menu (WindowHeader), the rest of the sidebar steps back, so
	   the menu is the only sharp thing in the column. The fade does the
	   work; the blur is slight, since this is a menu and not the search
	   palette. */
	.panel-doors .door-slot,
	.pinned-zone,
	.projects-zone,
	.recent-zone {
		transition:
			opacity var(--motion-exit) var(--ease-premium),
			filter var(--motion-exit) var(--ease-premium);
	}

	.panel-doors.behind-menu .door-slot,
	.panel-doors.behind-menu ~ :is(.pinned-zone, .projects-zone, .recent-zone) {
		opacity: 0.42;
		filter: blur(1px);
		transition-duration: var(--motion-enter);
	}

	@media (prefers-reduced-motion: reduce) {
		.panel-doors .door-slot,
		.pinned-zone,
		.projects-zone,
		.recent-zone {
			transition: none;
		}
		.panel-doors.behind-menu .door-slot,
		.panel-doors.behind-menu ~ :is(.pinned-zone, .projects-zone, .recent-zone) {
			filter: none;
		}
	}

	.projects-zone {
		position: relative;
	}

	/* The pins take part in the list's column as rows do: the box around
	   them is only there to hear a drag leave. */
	.pins {
		display: contents;
	}
	.pin-row :global(svg) {
		flex: none;
	}
	/* A pin starts with its kind's glyph, where a door's glyph stands: a
	   project's in its own color, the rest in the row's ink. */
	.pin-glyph {
		display: grid;
		place-items: center;
		flex: none;
		width: 16px;
		height: 16px;
	}

	/* Create and Go to keep the pointer's fill while their menu is open, and
	   show a chevron toward it as the pointer arrives. */
	.verb-row.open {
		background: var(--hover-bg);
		color: var(--sidebar-ink-strong);
	}
	.verb-chev {
		flex: none;
		margin-left: auto;
		margin-right: 2px;
		color: var(--color-foreground-subtle);
		opacity: 0;
		transform: rotate(-90deg);
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}
	.verb-row:is(:not(.stale-hover):hover, :focus-visible, .open) .verb-chev {
		opacity: 1;
		transition-duration: var(--motion-hover-in);
	}
	@media (prefers-reduced-motion: reduce) {
		.verb-chev {
			transition: none;
		}
	}

	/* The pin floats over the title's end, in the faintest ink, so it marks
	   the row without drawing the eye. The title fades under the pin
	   the way a hover fades a title under its controls. Under the pointer the
	   Unpin control takes the pin's place, centered on the same spot so the
	   pin does not move, with the age and More to its left. */
	.pin-mark {
		position: absolute;
		top: 50%;
		right: var(--row-action-inset);
		display: grid;
		place-items: center;
		width: var(--row-action-size);
		height: var(--row-action-size);
		color: var(--color-foreground-disabled);
		transform: translateY(-50%);
		pointer-events: none;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}
	.pin-row:not(.stale-hover):is(:hover, :focus-within) .pin-mark,
	.pin-row:global(.lifting) .pin-mark {
		opacity: 0;
	}

	/* A door's key command, shown under the pointer. */
	.door-key {
		margin-left: auto;
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
		opacity: 0;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}

	.panel-row:hover .door-key {
		opacity: 1;
		transition-duration: var(--motion-hover-in);
	}

	.panel-row {
		position: relative;
		display: flex;
		align-items: center;
		gap: var(--sidebar-interactive-gap);
		width: 100%;
		height: var(--sidebar-interactive-height);
		/* 8px, so a glyph stands on the ∴'s column (HeaderMark). */
		padding: 0 8px;
		border: none;
		border-radius: var(--sidebar-interactive-radius);
		background: none;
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

	/* The sidebar fills the row under the pointer, heads and items alike,
	   with one fill that glides between rows (glide, on
	   UnifiedSidebar's .panel-body). */

	.panel-row:is(:not(.stale-hover):hover, .active) :global(.glyph-solid) {
		opacity: 1;
	}

	.panel-row:is(:not(.stale-hover):hover, .active) :global(.glyph-outline) {
		opacity: 0;
	}

	/* Where you are: the selected fill and the full ink. It is the only
	   bright row: the rest stay in the sidebar's mid grey until the pointer
	   finds them. */
	.door-glyph {
		display: inline-flex;
		flex: none;
	}

	.panel-row.active,
	.panel-row.active:hover {
		background: var(--active-bg);
		color: var(--sidebar-ink-strong);
	}

	/* Pressed, a row takes the tint it will have once you are there, at once
	   (design.md: rows take a press fill and never shrink). Let go on
	   another row and it fades off like a hover. */
	.panel-row:active:not(.active) {
		background: var(--active-bg);
		color: var(--sidebar-ink-strong);
		transition-duration: var(--motion-press);
	}

	/* The row keeps its size; its glyph sinks under the press, as the ∴ and
	   the header's corner buttons do, and springs back on release. */
	.panel-row :global(.atlas-icon),
	.panel-row .project-glyph {
		transition:
			transform var(--motion-release) var(--ease-glass),
			opacity var(--motion-hover-out) var(--ease-premium);
	}

	.panel-row:active :global(.atlas-icon),
	.panel-row:active .project-glyph {
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press);
	}

	/* A project with something held over it: the row takes the drop
	   tint, the same one a pane shows for a tab it will take. It outranks
	   the active row's fill, which would otherwise hide it. */
	.group-head.drop-target,
	.group-head.drop-target:hover,
	.panel-row.drop-target,
	.panel-row.drop-target:hover {
		background: var(--drop-tint);
		transition-duration: var(--motion-hover-in);
	}

	/* Where a dragged door or project will land: a line in the gap above or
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

	/* While a project is in hand the other rows part to show where it will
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
		-webkit-mask-image: none !important;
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

	/* At a row's end, where a chat's unread dot sits. */
	.new-dot {
		margin-left: auto;
	}

	/* The controls appear where the pointer is and nowhere else. They float
	   over the end of the row, and the title fades out under them, so the
	   title never moves: reflowing it to make room shortened it and jumped its
	   ellipsis on every hover. The age sits at their left, in a fixed slot
	   so "9m" and "10m" take the same room. */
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

	/* The age is a fixed slot, so the fade can leave room for it without
	   measuring the label. Set only when the row has one. */
	.panel-row.has-age {
		--age-room: calc(2.75em + 2px);
	}

	.row-age {
		flex: none;
		width: 2.75em;
		overflow: hidden;
		text-align: right;
		font-variant-numeric: tabular-nums;
		color: var(--color-foreground-subtle);
	}

	/* A pin sits on the title. The title dissolves under it, gone across the
	   mark and fading over the stretch before that, the same dissolve a
	   hover uses for its controls. */
	.pin-row:not(.renaming) .panel-row-text {
		-webkit-mask-image: linear-gradient(to left, transparent 22px, black64px);
		mask-image: linear-gradient(to left, transparent 22px, black64px);
	}

	/* The row's control takes the end of the row. The title fades out over
	   20px and is gone 50px from its end, under the control. With an age,
	   the fade stops just before that age: the controls hang a few pixels
	   past the title, and the age is the part that sits on the words. */
	.panel-row-has-actions:not(.stale-hover):is(:hover, :focus-within) .panel-row-text {
		-webkit-mask-image: linear-gradient(to left, transparent 50px, black70px);
		mask-image: linear-gradient(to left, transparent 50px, black70px);
	}
	.panel-row-has-actions.has-age:not(.pin-row):not(.stale-hover):is(:hover, :focus-within) .panel-row-text {
		-webkit-mask-image: linear-gradient(to left, transparent calc(24px + var(--age-room)), blackcalc(44px + var(--age-room)));
		mask-image: linear-gradient(to left, transparent calc(24px + var(--age-room)), blackcalc(44px + var(--age-room)));
	}
	/* A pinned row has two controls, More and Unpin, so its title fades
	   one control further from the end. */
	.pin-row.panel-row-has-actions:not(.stale-hover):is(:hover, :focus-within) .panel-row-text {
		-webkit-mask-image: linear-gradient(to left, transparent 76px, black96px);
		mask-image: linear-gradient(to left, transparent 76px, black96px);
	}
	.pin-row.panel-row-has-actions.has-age:not(.stale-hover):is(:hover, :focus-within) .panel-row-text {
		-webkit-mask-image: linear-gradient(to left, transparent calc(52px + var(--age-room)), blackcalc(72px + var(--age-room)));
		mask-image: linear-gradient(to left, transparent calc(52px + var(--age-room)), blackcalc(72px + var(--age-room)));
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
			font-weight: 400;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.row-unread {
			animation: none;
		}
	}

</style>
