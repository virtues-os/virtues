<script lang="ts">
	/**
	 * The split page that two homes share: the Inbox and the Projects page's
	 * Graph (`home`). Each home shows only its own views:
	 *
	 *   Inbox    List, Table, Calendar, Map and Graph. Tasks live here
	 *   Projects  Graph. The Projects page draws its own List.
	 *
	 * The page is always split. The left side is how you find a thing, and
	 * the right side is the thing itself: a task's page, an insight's page or
	 * a project. The views:
	 *
	 *   List     one row each, under three tabs: Now (what waits on you now,
	 *            with kind pills: All, Tasks, Messages, Email, Invites and
	 *            Virtues), Later (the tasks set for later or for a day to
	 *            come), and Done. The page opens on Now.
	 *   Table    every task of yours in one table, sorted by a column
	 *   Calendar the List on the left and the week (or day, or month) on the
	 *            right; choosing a thing opens a popover beside it, Open
	 *            shows its page there, and Escape brings back the calendar.
	 *            A task drags from the List onto a day or an hour
	 *   Map      the List on the left by place, and the map on the right
	 *   Graph    a field of points, laid out by projects, time, people or places
	 *
	 * The view and the List's filter are in the route (`/inbox?view=table`,
	 * `/inbox?filter=later`), so a link can open any of them. J and K walk the things shown, Enter opens the chosen one on
	 * its own page, and Escape lets go.
	 *
	 * The sidebar's Inbox row opens it; ProjectsView draws this view with
	 * `home` set to its Graph.
	 */
	import { onMount, tick, untrack } from 'svelte';
	import { inboxDot } from '$lib/stores/inboxDot.svelte';
	import { toast } from 'svelte-sonner';
	import type { Tab } from '$lib/tabs/types';
	import type { AttentionItem, Note, ProjectSummary, Suggestion, Task } from '$lib/api/client';
	import { SNAPPY } from '$lib/utils/springEasing';
	import { getAssistantProfile, updateUiPreferences } from '$lib/api/client';
	import { Button, IconButton, Page, TextAction } from '$lib';
	import Icon from '$lib/components/Icon.svelte';
	import PillTabs from '$lib/components/PillTabs.svelte';
	import { usePageActions } from '$lib/stores/paneActions.svelte';
	import { fade, slide } from '$lib/utils/transitions';
	import { readCapture } from '$lib/tasks/capture';
	import { inComposition } from '$lib/utils/ime';
	import { taskWhen } from '$lib/tasks/due';
	import ProjectPreview from '$lib/components/projects/ProjectPreview.svelte';
	import InsightDetail from '$lib/components/projects/InsightDetail.svelte';
	import TaskDetail from '$lib/components/tasks/TaskDetail.svelte';
	import CommandDock, { type NextStep } from '$lib/components/inbox/CommandDock.svelte';
	import { askVirtues } from '$lib/stores/pendingPrompt.svelte';
	import RemindChoices from '$lib/components/tasks/RemindChoices.svelte';
	import InboxTable from '$lib/components/inbox/InboxTable.svelte';
	import InboxList from '$lib/components/inbox/InboxList.svelte';
	import InboxGraph from '$lib/components/inbox/InboxGraph.svelte';
	import InboxMap from '$lib/components/inbox/InboxMap.svelte';
	import QuestionDetail from '$lib/components/inbox/QuestionDetail.svelte';
	import ChangeDetail from '$lib/components/inbox/ChangeDetail.svelte';
	import InboxCalendar from '$lib/components/inbox/InboxCalendar.svelte';
	import CalendarPopover from '$lib/components/inbox/CalendarPopover.svelte';
	import { calendarState } from '$lib/inbox/calendar-state.svelte';
	import PaneDivider from '$lib/components/PaneDivider.svelte';
	import {
		ARRANGEMENTS,
		buildItems,
		capSections,
		WAITING_OPEN,
		questionItem,
		changeItem,
		waitingItem,
		inboxItems,
		earlierStart,
		goneStart,
		laterItems,
		DONE_DAYS,
		reorderValues,
		doneItem,
		FILTERS,
		FILTER_LABEL,
		PILLS,
		PILL_LABEL,
		pillOf,
		type Arrangement,
		type InboxFilter,
		type InboxItem,
		type InboxPill,
		type RowAct,
	} from '$lib/inbox/items';
	import { SvelteSet } from 'svelte/reactivity';
	import type { PlaceAnswer } from '$lib/inbox/questions';
	import { attention } from '$lib/stores/attention.svelte';
	import { contextMenu, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { dialogStore } from '$lib/stores/dialog.svelte';
	import { newTaskDialog } from '$lib/stores/newTask.svelte';
	import { newProjectDialog } from '$lib/stores/newProject.svelte';
	import { notesStore } from '$lib/stores/notes.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { questionsStore } from '$lib/stores/questions.svelte';
	import { suggestionsStore } from '$lib/stores/suggestions.svelte';
	import { waitingStore } from '$lib/stores/waiting.svelte';
	import { openExternal } from '$lib/tauri/bridge';
	import { dontBringChoices } from '$lib/inbox/rules';
	import WaitingDetail from '$lib/components/inbox/WaitingDetail.svelte';
	import PagePeek from '$lib/components/inbox/PagePeek.svelte';
	import { tasksStore } from '$lib/stores/tasks.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { insightRoute } from '$lib/components/projects/NoteBox.svelte';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import { subjectName, subjectUrl } from '$lib/tasks/homes';
	import { deleteTaskWithUndo, archiveTask, isClosed, toggleTaskDone } from '$lib/tasks/actions';
	import { remindChoices, remindLabel, remindPhrase, reminderState } from '$lib/tasks/reminders';
	import { reducedMotion } from '$lib/stores/motion.svelte';
	import { newProject, openProject } from '$lib/utils/projectActions';

	type Home = 'inbox' | 'threads';
	let { tab, active = false, home = 'inbox' }: { tab: Tab; active?: boolean; home?: Home } = $props();

	type View = 'list' | 'table' | 'calendar' | 'graph' | 'map';
	const ALL_VIEWS: { id: View; label: string }[] = [
		{ id: 'list', label: 'List' },
		{ id: 'table', label: 'Table' },
		{ id: 'calendar', label: 'Calendar' },
		{ id: 'graph', label: 'Graph' },
		{ id: 'map', label: 'Map' },
	];
	const HOME_VIEWS: Record<Home, View[]> = {
		inbox: ['list', 'table', 'calendar', 'map', 'graph'],
		threads: ['graph'],
	};
	const VIEW_ICON: Record<View, string> = {
		list: 'mynaui:list',
		table: 'mynaui:table',
		calendar: 'mynaui:calendar',
		graph: 'mynaui:git-branch',
		map: 'mynaui:map',
	};
	/** The home a view draws never changes once it is drawn. */
	const at = untrack(() => home);
	const VIEWS = ALL_VIEWS.filter((v) => HOME_VIEWS[at].includes(v.id));
	/** A home with one view has no view menu. On the phone the Projects page's menu also holds its List. */
	const pickView = at === 'threads' || VIEWS.length > 1;
	/**
	 * The Inbox's views sit side by side in the list's head, each an icon.
	 * The phone keeps the menu.
	 */
	const viewOptions = VIEWS.map((v) => ({ value: v.id, label: v.label, icon: VIEW_ICON[v.id] }));
	const homeRoute = `/${at}`;
	/** Where this home keeps a choice on your server: `inbox_arrange`, `threads_arrange`, and so on. */
	const pref = (name: string) => `${at}_${name}`;
	/**
	 * The view a home opens on when its link names none: its first view until
	 * you pick another, which it then opens on. Your server keeps it
	 * (`ui_preferences.inbox_default_view`, `tasks_default_view`), and this
	 * browser keeps a copy so the first paint is already the right view.
	 */
	const DEFAULT_VIEW_KEY = `virtues-${at}-default-view`;
	const isView = (v: unknown): v is View => VIEWS.some((x) => x.id === v);
	let defaultView = $state<View>(
		(() => {
			try {
				const v = localStorage.getItem(DEFAULT_VIEW_KEY);
				return isView(v) ? v : VIEWS[0].id;
			} catch {
				return VIEWS[0].id;
			}
		})(),
	);
	function rememberView(next: View) {
		// A view picked on a phone is for that visit: the choice your server
		// keeps is the one for a wide window.
		if (mobileLayout.isMobile || next === defaultView) return;
		defaultView = next;
		try {
			localStorage.setItem(DEFAULT_VIEW_KEY, next);
		} catch {
			// A browser that keeps nothing still has your server's copy.
		}
		updateUiPreferences({ [pref('default_view')]: next }).catch((e) => console.error('[InboxView] saving the default view failed:', e));
	}
	const view = $derived.by<View>(() => {
		const v = new URLSearchParams(tab.route.split('?')[1] ?? '').get('view');
		if (isView(v)) return v;
		// A phone opens on the first view. The others are drawn for a wide window.
		return mobileLayout.isMobile ? VIEWS[0].id : defaultView;
	});
	function setView(next: View) {
		// A search belongs to the List; another view has no field to clear it.
		closeSearch();
		rememberView(next);
		windowShellStore.updateTab(tab.id, { route: routeFor(next, filter) });
	}

	/** The home's address for a view and a tab. The tab is the Inbox's alone. */
	const routeFor = (v: View, f: InboxFilter) => `${homeRoute}?view=${v}${at === 'inbox' && f !== 'now' ? `&filter=${f}` : ''}`;
	/** Which rows the Inbox shows, in every view: Now, Later or Done. It is in the route, as the view is. */
	const filter = $derived.by<InboxFilter>(() => {
		const f = new URLSearchParams(tab.route.split('?')[1] ?? '').get('filter');
		return FILTERS.includes(f as InboxFilter) ? (f as InboxFilter) : 'now';
	});
	/** The Inbox, where the tabs and the kinds choose the rows of every view. */
	const filtered = at === 'inbox';
	function setFilter(next: InboxFilter) {
		closeSearch();
		pill = 'all';
		windowShellStore.updateTab(tab.id, { route: routeFor(view, next) });
	}
	/** Which kind Now shows. It starts at All, and again whenever the tab changes. */
	let pill = $state<InboxPill>('all');
	/** Which list is drawn: a tab and a kind of the Inbox's List, or the arranged list beside the Calendar and the Map. */
	const listKind = $derived(filtered ? `${filter}:${pill}` : 'arranged');
	$effect(() => {
		// Done lists the finished tasks, which load only when asked for.
		if (filtered && filter === 'done' && !tasksStore.closedLoaded) {
			tasksStore.loadClosed().catch((e) => console.error('[InboxView] loading finished tasks failed:', e));
		}
	});

	/** The time, read again each minute, so a thing moves to Today when its day comes. */
	let now = $state(new Date());

	onMount(() => {
		projectStore.load();
		void tasksStore.load();
		notesStore.start();
		attention.start();
		void questionsStore.load();
		void suggestionsStore.load();
		if (at === 'inbox') waitingStore.start();
		const tick = setInterval(() => (now = new Date()), 60_000);
		return () => {
			notesStore.stop();
			attention.stop();
			if (at === 'inbox') waitingStore.stop();
			if (readNote) void notesStore.dismiss(readNote, { quiet: true });
			clearInterval(tick);
		};
	});

	// ── what is shown ──────────────────────────────────────────────────────
	const activeProjects = $derived(projectStore.projects);
	const everyProject = $derived([...projectStore.projects, ...projectStore.archived]);
	/** Later lists the tasks set for later; the other tabs leave them out. */
	const showReminded = $derived(filtered && filter === 'later');
	/** Some task is out until a reminder, which an empty Inbox says, so it is not mistaken for a finished one. */
	const anyReminded = $derived(tasksStore.open.some((t) => reminderState(t, now).hiddenUntil !== null));
	/** When the next task set for later comes back. */
	const nextBack = $derived.by(() => {
		const times = tasksStore.open.flatMap((t) => reminderState(t, now).hiddenUntil ?? []);
		return times.length > 0 ? new Date(Math.min(...times.map((d) => d.getTime()))) : null;
	});
	const nameOf = (p: Pick<ProjectSummary, 'name'>) => p.name || 'Untitled project';

	const items = $derived(
		buildItems({
			tasks: tasksStore.open,
			notes: notesStore.items,
			attention: attention.items,
			active: new Set(activeProjects.map((p) => p.id)),
			showReminded,
			now,
		}),
	);

	/** The things for now and today, which is what the map draws. */
	const todays = $derived(items.filter((it) => it.ring <= 1));

	// ── search ─────────────────────────────────────────────────────────────
	// The search in the List's bar narrows every section to the rows whose
	// title or description has what you typed. "/" opens it, Escape clears it.
	let searching = $state(false);
	let query = $state('');
	let searchField = $state<HTMLInputElement | null>(null);
	const q = $derived(query.trim().toLowerCase());
	const matches = (it: InboxItem) =>
		!q || it.title.toLowerCase().includes(q) || (it.task?.notes ?? '').toLowerCase().includes(q) || (it.note?.text ?? '').toLowerCase().includes(q);
	function openSearch() {
		searching = true;
		requestAnimationFrame(() => searchField?.focus());
	}
	function closeSearch() {
		query = '';
		searching = false;
	}

	// ── capture ────────────────────────────────────────────────────────────
	// One line at the top of the List: type a to-do the way you would say it
	// and press Return. "i need to do laundry next week" becomes "Do
	// laundry", due next Monday. With no project and no day it waits in
	// Triage. The field keeps focus, so several can go in one after another.
	// On a phone the line sits at the bottom of the view, above the door bar,
	// where a thumb reaches it.
	const phone = $derived(mobileLayout.isMobile);
	let captureText = $state('');
	const captured = $derived(captureText.trim() ? readCapture(captureText) : null);
	async function capture() {
		const c = captured;
		if (!c?.title) return;
		const typed = captureText;
		captureText = '';
		try {
			await tasksStore.create({ title: c.title, notes: null, due_on: c.due_on, planned_at: c.planned_at });
		} catch (e) {
			// What you typed comes back, day and all, unless you have started another.
			if (!captureText) captureText = typed;
			toast.error("Your server couldn't add that task", { description: e instanceof Error ? e.message : undefined });
		}
	}

	/** What your server asks you. Only the List draws these. */
	const asks = $derived(questionsStore.items.map(questionItem));
	/** The changes your server suggests. Only the List draws these. */
	const changes = $derived(suggestionsStore.items.map(changeItem));
	/** The messages, mail and invites that wait on you. Only the Inbox lists these. */
	const waits = $derived(at === 'inbox' ? waitingStore.items.map((w) => waitingItem(w, new Set(activeProjects.map((p) => p.id)))) : []);
	/** The tasks you finished, newest first, which Done lists. */
	const doneRows = $derived(
		filtered && filter === 'done'
			? tasksStore.closed
					.filter((t) => t.status === 'done')
					.sort((a, b) => (b.closed_at ?? '').localeCompare(a.closed_at ?? ''))
					.map((t) => doneItem(t, new Set(activeProjects.map((p) => p.id))))
			: [],
	);
	/** The rows that are not in `items`, which only the List draws. */
	const listOnly = $derived([...asks, ...changes, ...waits, ...doneRows]);
	// Looking at the Inbox is what clears its sidebar dot: what shows while it
	// is in front is seen, including what arrives while you read.
	$effect(() => {
		if (at !== 'inbox' || !active) return;
		void inboxDot.keys;
		void inboxDot.markSeen();
	});

	/** Every part of the list has arrived once, so its rows do not move down as you start to read. */
	const listReady = $derived(
		tasksStore.loaded && questionsStore.loaded && suggestionsStore.loaded && attention.loaded && (at !== 'inbox' || waitingStore.loaded),
	);

	/**
	 * How the list groups your own things. Each view that shows the list
	 * keeps its own arrangement, and your server remembers it per home
	 * (`ui_preferences.inbox_arrange`, `tasks_arrange`), so it follows you to
	 * another device.
	 */
	const ARRANGE_DEFAULT: Record<View, Arrangement> = { list: 'time', table: 'time', calendar: 'threads', graph: 'threads', map: 'places' };
	let arranged = $state<Partial<Record<View, Arrangement>>>({});
	const arrange = $derived(arranged[view] ?? ARRANGE_DEFAULT[view]);
	onMount(() => {
		getAssistantProfile<{ ui_preferences?: Record<string, unknown> }>()
			.then((p) => {
				const dv = p?.ui_preferences?.[pref('default_view')];
				if (isView(dv) && dv !== defaultView) {
					defaultView = dv;
					try {
						localStorage.setItem(DEFAULT_VIEW_KEY, dv);
					} catch {
						// Nothing kept here; your server's copy is enough.
					}
				}
				const was = p?.ui_preferences?.[pref('folded')];
				if (Array.isArray(was)) for (const key of was) if (typeof key === 'string') folded.add(key);
				const saved = p?.ui_preferences?.[pref('arrange')];
				if (!saved || typeof saved !== 'object') return;
				const next: Partial<Record<View, Arrangement>> = {};
				for (const v of VIEWS) {
					const a = (saved as Record<string, unknown>)[v.id];
					if (ARRANGEMENTS.includes(a as Arrangement)) next[v.id] = a as Arrangement;
				}
				// A choice made while the profile loaded stands.
				arranged = { ...next, ...arranged };
			})
			// Unreadable: each view keeps its own default.
			.catch(() => {});
	});
	function setArrange(next: Arrangement) {
		arranged = { ...arranged, [view]: next };
		updateUiPreferences({ [pref('arrange')]: arranged }).catch((e) => console.error('[InboxView] saving the arrangement failed:', e));
	}

	/**
	 * The sections you folded, by key. Your server remembers them per home
	 * (`ui_preferences.inbox_folded`, `tasks_folded`), so a section you fold,
	 * such as your server's, is still folded the next time you open it.
	 */
	const folded = new SvelteSet<string>();
	function setFolded(key: string, to: boolean) {
		if (to) folded.add(key);
		else folded.delete(key);
		updateUiPreferences({ [pref('folded')]: [...folded] }).catch((e) => console.error('[InboxView] saving the folded sections failed:', e));
	}

	/** The sections you asked to see all of, by key. Each of the others shows its first few rows. */
	const opened = new SvelteSet<string>();
	/**
	 * What Now holds before the pills narrow it: what waits on you now, and
	 * after it what left on its own overnight (`gone`), which is no longer
	 * waiting and is not counted.
	 */
	const waitingRows = $derived(inboxItems({ items, questions: asks, suggestions: changes, waiting: waits }, now));
	/**
	 * The pills over Now. The same kinds are there every day, so the row does
	 * not move; a kind with nothing in it shows no number. Invites join when
	 * there is one.
	 */
	const STEADY_PILLS: readonly InboxPill[] = ['all', 'tasks', 'messages', 'email', 'virtues'];
	const pills = $derived(PILLS.filter((p) => STEADY_PILLS.includes(p) || p === pill || waitingRows.some((it) => pillOf(it) === p)));
	const pillOptions = $derived(
		pills.map((p) => ({
			value: p,
			label: PILL_LABEL[p],
			count: waitingRows.filter((it) => !it.gone && (p === 'all' || pillOf(it) === p)).length || undefined,
		})),
	);
	/** The rows of the List's tab, one list with no headings. */
	function filterRows(f: InboxFilter): InboxItem[] {
		const rows = f === 'later' ? laterItems(items) : f === 'done' ? doneRows : pill === 'all' ? waitingRows : waitingRows.filter((it) => pillOf(it) === pill);
		return view === 'graph' && graphProject ? rows.filter((it) => projectOf(it)?.id === graphProject) : rows;
	}
	/**
	 * The one section of the List's tab, with where it folds. Now and Later
	 * show every row: what does not belong in Now leaves by the rules in
	 * `inbox/reason-ends.ts`, so nothing is hidden under a fold. Done folds after
	 * the last `DONE_DAYS` days.
	 */
	function tabSection(f: InboxFilter, search: string) {
		const rows = filterRows(f).filter((it) => !search || matches(it));
		if (f === 'later') return { key: 'filter:later', name: '', cap: Infinity, rows };
		if (f === 'done') {
			const since = new Date(now.getFullYear(), now.getMonth(), now.getDate() - (DONE_DAYS - 1)).getTime();
			const recent = rows.filter((it) => it.task?.closed_at && new Date(it.task.closed_at).getTime() >= since).length;
			const note = recent > 0 ? `Last ${DONE_DAYS} days` : `Nothing in the last ${DONE_DAYS} days`;
			return { key: 'filter:done', name: '', cap: recent, rows, fold: { more: 'See all', note, noteFirst: true } };
		}
		const earlier = earlierStart(rows, now);
		const gone = goneStart(rows);
		const breaks = { ...(earlier ? { [earlier]: 'From earlier' } : {}), ...(gone ? { [gone]: 'Since yesterday' } : {}) };
		return { key: 'inbox', name: '', cap: Infinity, rows, breaks };
	}
	/**
	 * The Inbox's list is one list with no headings (`tabSection`), in the
	 * List and beside the Calendar and the Map. The Projects page draws no
	 * list.
	 */
	// TODO(2026-12-10): `listSections`, the arrangement of a list and the
	// project move handlers below have no list to draw them; remove them
	// with their tests, and keep `arrange` for the Graph's lens.
	const sectionsFor = (open: ReadonlySet<string>, search = q) => (filtered ? capSections([tabSection(filter, search)], open) : []);
	/** The tab's rows with no fold, which the Table shows. What left Now overnight is in Later's table. */
	const tabRows = $derived(filtered ? filterRows(filter).filter((it) => !it.gone) : items);
	/** While you search, every section shows all its rows, folded or not. */
	// `capSections` only asks `has`, so this answers yes for every key.
	const allOpen = { has: () => true } as unknown as ReadonlySet<string>;
	const sections = $derived(sectionsFor(q ? allOpen : opened));
	const shownFolded = $derived(q ? new Set<string>() : folded);

	/**
	 * Sorting the last thing under Triage says so for a few seconds, where
	 * the section was. It shows only when you emptied it in this visit.
	 */
	let triageClear = $state(false);
	let hadTriage = false;
	let clearTimer: ReturnType<typeof setTimeout> | undefined;
	$effect(() => {
		// A search hides rows; it sorts nothing.
		if (q) return;
		// The Inbox's List has no Triage section, so going to it empties none.
		if (filtered) {
			hadTriage = false;
			return;
		}
		const has = sections.some((s) => s.key === 'triage');
		if (hadTriage && !has && listReady) {
			triageClear = true;
			clearTimeout(clearTimer);
			clearTimer = setTimeout(() => (triageClear = false), 4000);
		} else if (has) triageClear = false;
		hadTriage = has;
	});

	// ── your order ─────────────────────────────────────────────────────────
	// Projects and the tasks in one are put in order by hand, under the
	// Projects arrangement. The order of projects is your order everywhere.
	const orderFailed = (e: unknown) => {
		console.error('[InboxView] saving the order failed:', e);
		toast.error("Your server couldn't save that order", { description: 'It is back as it was. Try again' });
	};
	function moveProjects(ids: string[]) {
		projectStore.reorder(ids).catch(orderFailed);
	}
	// ── later ──────────────────────────────────────────────────────────────
	/**
	 * The task whose Later times are open, and whether the keyboard opened
	 * them. In the list they open under the row's clock; anywhere else (the
	 * table, a folded section) in a bar over the page.
	 */
	let later = $state<{ key: string; keys: boolean } | null>(null);
	/** Whether the list shows a task's row, so its Later times can open under its clock. */
	const inList = (key: string) =>
		listLeft && listReady && sections.some((s) => !shownFolded.has(s.key) && s.rows.some((r) => r.key === key));
	const laterBarItem = $derived.by(() => {
		if (!later || inList(later.key)) return null;
		const key = later.key;
		return (
			items.find((it) => it.key === key && it.task) ??
			waits.find((it) => it.key === key) ??
			(current?.key === key && (current.task || current.waiting) ? current : null)
		);
	});
	function askLater(key: string, keys = true) {
		later = { key, keys };
	}
	/**
	 * The row whose clock hand turns, the task whose check is being drawn,
	 * and the row that moves as it leaves or comes back.
	 */
	let sweeping = $state<string | null>(null);
	let finishing = $state<string | null>(null);
	let moving = $state<{ key: string; aside: boolean } | null>(null);
	/** The hand turns, or the check is drawn, before the row goes, so you see what happened to it. */
	const SWEEP_MS = 300;
	const CHECK_MS = 260;
	/**
	 * Mark a row to move while it leaves or comes back, then stop. A row set
	 * for later slides aside. Any other answer fades it and the rows below
	 * close up.
	 */
	function slideRow(key: string, aside = false) {
		moving = { key, aside };
		setTimeout(() => {
			if (moving?.key === key) moving = null;
		}, 600);
	}
	/** Put a task away from the Inbox, with its row closing up. */
	function archive(task: Task) {
		slideRow(`task:${task.id}`);
		void archiveTask(task);
	}
	/** Take or leave a change your server suggests, with its row closing up. */
	function acceptChange(c: Suggestion) {
		slideRow(`change:${c.id}`);
		void suggestionsStore.accept(c);
	}
	function changeNotNow(c: Suggestion) {
		slideRow(`change:${c.id}`);
		void suggestionsStore.setAside(c);
	}
	/** Set a task for later, at `when`. It leaves the list, and the toast is the way back. */
	async function laterAt(it: InboxItem, when: Date) {
		later = null;
		if (it.waiting) return waitingStore.later(it.waiting, when);
		const task = it.task;
		if (!task) return;
		if (!reducedMotion() && inList(it.key)) {
			sweeping = it.key;
			await new Promise((r) => setTimeout(r, SWEEP_MS));
		}
		slideRow(it.key, true);
		try {
			const saved = await tasksStore.remind(task.id, when);
			const made = (saved.reminders ?? []).find((r) => new Date(r.remind_at).getTime() === when.getTime());
			toast(`Back ${remindPhrase(when, new Date())}`, {
				description: task.title,
				action: made
					? {
							label: 'Undo',
							onClick: () => {
								slideRow(it.key, true);
								void tasksStore.unremind(task.id, made.id).catch((e) =>
									toast.error("Your server couldn't bring that task back", { description: e instanceof Error ? e.message : undefined }),
								);
							},
						}
					: undefined,
			});
		} catch (e) {
			console.error('[InboxView] setting the task for later failed:', e);
			toast.error("Your server couldn't move that task to later", { description: 'The task is still here. Try again' });
		} finally {
			if (sweeping === it.key) sweeping = null;
		}
	}
	/** The times on offer in the row menu's Later submenu, then the way to type one. */
	function laterMenu(it: InboxItem): ContextMenuItem[] {
		return [
			...remindChoices(new Date()).map((c): ContextMenuItem => ({ id: `later:${c.name}`, label: c.name, shortcut: c.at, action: () => void laterAt(it, c.when) })),
			{ id: 'later:pick', label: 'Pick a day or time…', shortcut: 'H', dividerBefore: true, action: () => askLater(it.key, false) },
		];
	}
	/** The two nearest times to set a thing aside until, as steps. */
	function laterSteps(it: InboxItem): NextStep[] {
		return remindChoices(new Date())
			.filter((c) => c.name !== 'In an hour')
			.slice(0, 2)
			.map((c) => ({
				label: `Later, ${c.name === 'This evening' ? 'this evening' : c.name === 'Tomorrow' ? 'tomorrow' : c.name}`,
				icon: 'later',
				run: () => void laterAt(it, c.when),
			}));
	}
	/**
	 * The next steps under the thing on show, each one press. They come
	 * from what the thing is and where it stands, so each one is a step
	 * your server can take.
	 *
	 *   a task          a time on the calendar when it has none, Later, then Archive
	 *   a message, mail or invite
	 *                   where to answer it, Done, then Later
	 *   a suggestion    its answer, then the way to turn it down
	 *
	 * A closed task, what your server noticed, a place question and what
	 * your server needs have none: their page is their answer.
	 */
	function nextSteps(it: InboxItem): NextStep[] {
		if (it.waiting) {
			const w = it.waiting;
			const url = w.open_url;
			return [
				...(url ? [{ label: WAITING_OPEN[w.kind], primary: true, run: () => void openExternal(url) }] : []),
				{ label: 'Done', icon: 'mynaui:check', run: () => void finish(it) },
				...(it.reminded ? [] : laterSteps(it)),
			];
		}
		if (it.change) {
			const c = it.change;
			const notNow: NextStep = { label: 'Not now', run: () => changeNotNow(c) };
			// A question about a name is answered by choosing a person on its page.
			if (c.kind === 'who') return [notNow];
			return [{ label: c.kind === 'task' ? 'Add task' : 'Stop adding them', primary: true, run: () => acceptChange(c) }, notNow];
		}
		const task = it.task;
		if (!task || it.kind !== 'task' || isClosed(task)) return [];
		if (it.reminded) return [{ label: 'Bring it back now', icon: 'mynaui:inbox', run: () => void bringBack(task) }];
		if (it.setAside) return [{ label: it.gone ? 'Bring back' : 'Bring to Now', icon: 'mynaui:inbox', primary: true, run: () => void bringToNow(task) }];
		// It has come back three times: the answer is to keep it or to let it go.
		if (it.asking) {
			return [
				{ label: 'Keep', primary: true, run: () => void keepAsking(task) },
				{ label: 'Archive', icon: 'mynaui:archive', run: () => archive(task) },
			];
		}
		const tomorrow = remindChoices(new Date()).find((c) => c.name === 'Tomorrow' || c.name === 'Sunday');
		const steps: NextStep[] = [];
		if (!task.planned_at && tomorrow) {
			steps.push({
				label: `Plan ${tomorrow.name === 'Tomorrow' ? 'tomorrow' : tomorrow.name} ${tomorrow.at}`,
				icon: 'mynaui:calendar-check',
				run: () =>
					void tasksStore
						.update(task.id, { planned_at: tomorrow.when.toISOString() })
						.catch((e) => toast.error("Your server couldn't plan that task", { description: e instanceof Error ? e.message : undefined })),
			});
		}
		// Archive is always here, so letting a task go never waits for it to come back three times.
		return [...steps, ...laterSteps(it), { label: 'Archive', icon: 'mynaui:archive', run: () => archive(task) }];
	}
	/** What the thing on show is, as the sentence that tells Virtues what you are talking about. */
	function aboutOf(it: InboxItem): string {
		const quoted = (text: string) => `"${text.replace(/"/g, "'")}"`;
		if (it.task) return `This is about the task [${it.task.title.replace(/[[\]]/g, '')}](/task/${encodeURIComponent(it.task.id)}).`;
		if (it.waiting) {
			const w = it.waiting;
			if (w.kind === 'email') return `This is about an email from ${w.who} with the subject ${quoted(w.title)}.`;
			return `This is about ${w.kind === 'invite' ? 'an invite' : 'a message'} from ${w.who}: ${quoted(w.title)}.`;
		}
		if (it.change) return `This is about something you suggested: ${quoted(it.change.sentence)}.`;
		return `This is about the project you suggested: ${quoted(it.title)}.`;
	}
	/** Hand what you typed about the thing on show to Virtues, in a new chat that says what it is. */
	function sayAbout(it: InboxItem, text: string) {
		askVirtues(`${text}\n\n${aboutOf(it)}`, it.projectId);
	}
	/**
	 * Finish a task from its check in the list, with the way back. A task
	 * that recurs says its own. A message, an email or an invite is Done:
	 * you answered it where your server cannot see.
	 */
	async function finish(it: InboxItem) {
		if (it.waiting) {
			slideRow(it.key);
			return waitingStore.done(it.waiting);
		}
		// What a skill made: Done (X) clears it.
		if (it.attention?.kind === 'skill_new' && it.attention.hide?.includes('off')) {
			slideRow(it.key);
			return attention.hide(it.attention, 'off');
		}
		const task = it.task;
		if (!task) return;
		// Its check is drawn first, so you see it done before the row goes.
		if (!isClosed(task) && !reducedMotion() && inList(it.key)) {
			finishing = it.key;
			await new Promise((r) => setTimeout(r, CHECK_MS));
		}
		slideRow(it.key);
		const wasClosed = isClosed(task);
		try {
			await toggleTaskDone(task);
		} finally {
			if (finishing === it.key) finishing = null;
		}
		// Reopening has its way back too, so one stray X does not quietly undo your work.
		if (wasClosed) {
			if (tasksStore.find(task.id)?.status !== 'open') return;
			toast('Not done', {
				description: task.title,
				action: {
					label: 'Undo',
					onClick: () => {
						slideRow(it.key);
						void toggleTaskDone({ ...task, status: 'open' });
					},
				},
			});
			return;
		}
		if (task.recur_every || tasksStore.find(task.id)?.status !== 'done') return;
		toast('Done', {
			description: task.title,
			action: {
				label: 'Undo',
				onClick: () => {
					slideRow(it.key);
					void toggleTaskDone({ ...task, status: 'done' });
				},
			},
		});
	}
	/**
	 * Take a task out of Triage as it is, with no project and no day. It goes
	 * to Later, or to "No project" when the list is by project.
	 */
	async function keepAsIs(task: Task) {
		slideRow(`task:${task.id}`);
		try {
			await tasksStore.update(task.id, { is_triaged: true });
		} catch (e) {
			toast.error("Your server couldn't change that", { description: e instanceof Error ? e.message : undefined });
		}
	}
	/** Bring a task set for later back: its reminders still to come are dropped, and it goes where its day puts it. */
	async function bringBack(task: Task) {
		slideRow(`task:${task.id}`);
		try {
			for (const r of reminderState(task, new Date()).upcoming) await tasksStore.unremind(task.id, r.id);
		} catch (e) {
			toast.error("Your server couldn't bring that task back", { description: e instanceof Error ? e.message : undefined });
		}
	}
	/**
	 * Bring a task that left Now on its own back to it. It goes first among
	 * your tasks, as a new one does, and that change is what starts its days
	 * in Now again (`leftOn`).
	 */
	async function bringToNow(task: Task) {
		const top = Math.min(0, ...tasksStore.open.map((t) => t.sort_order)) - 1;
		slideRow(`task:${task.id}`);
		try {
			await tasksStore.update(task.id, { sort_order: top });
		} catch (e) {
			toast.error("Your server couldn't bring that task back", { description: e instanceof Error ? e.message : undefined });
		}
	}
	/**
	 * Keep a task that has come back `SET_ASIDES` times. The times before
	 * the last are dropped, so it stays where it is and the count starts over.
	 */
	async function keepAsking(task: Task) {
		const at = Date.now();
		const back = (task.reminders ?? []).filter((r) => new Date(r.remind_at).getTime() <= at).sort((a, b) => a.remind_at.localeCompare(b.remind_at));
		try {
			for (const r of back.slice(0, -1)) await tasksStore.unremind(task.id, r.id);
		} catch (e) {
			toast.error("Your server couldn't save that", { description: e instanceof Error ? e.message : undefined });
		}
	}
	/**
	 * What an Inbox row offers besides Done and Later, the first one first.
	 * A task has none: it has its check. What your server noticed has none:
	 * reading it is the answer. A question about who a name means offers
	 * only Not now: its answer is a choice among the people in its detail.
	 */
	function actsOf(it: InboxItem): RowAct[] {
		if (it.reminded && it.task) {
			const task = it.task;
			return [{ label: 'Bring back', run: () => void bringBack(task) }];
		}
		if (it.setAside && it.task) {
			const task = it.task;
			return [{ label: it.gone ? 'Bring back' : 'Bring to Now', run: () => void bringToNow(task) }];
		}
		if (it.waiting) {
			const url = it.waiting.open_url;
			return url ? [{ label: 'Open', run: () => void openExternal(url) }] : [];
		}
		if (it.question) return [{ label: 'Answer', run: () => pick(it.key) }];
		if (it.change) {
			const c = it.change;
			const notNow = { label: 'Not now', run: () => changeNotNow(c) };
			return c.kind === 'who' ? [notNow] : [{ label: c.kind === 'description' ? 'Stop' : 'Add', run: () => acceptChange(c) }, notNow];
		}
		if (it.attention) {
			const a = it.attention;
			const hide = a.hide ?? [];
			return [
				{ label: a.action ?? 'Open', run: () => openItem(it) },
				...(hide.includes('later') ? [{ label: 'Later', run: () => void attention.hide(a, 'later') }] : []),
				...(a.kind === 'skill_new' && hide.includes('off') ? [{ label: 'Done', run: () => void finish(it) }] : []),
			];
		}
		return [];
	}
	/** The button that turns an item off until its condition changes: Don't back up, or Done on what a skill made. */
	const offLabel = (a: AttentionItem) => (a.kind === 'backup' ? "Don't back up" : a.kind === 'skill_new' ? 'Done' : 'Turn off');
	/** The first thing a row offers, which E gives. A question about who a name means has none. */
	const answerOf = (it: InboxItem): RowAct | null => (it.change?.kind === 'who' || it.reminded ? null : (actsOf(it)[0] ?? null));

	/** The menu a right-click on a row opens. */
	function rowMenu(e: MouseEvent, it: InboxItem) {
		const menu: ContextMenuItem[] = [];
		/** "Don't bring…" closes the menu, under Open on its own. */
		const dontBring: ContextMenuItem[] = [];
		if ((it.task || it.waiting) && !it.reminded) menu.push({ id: 'later', label: 'Later', icon: 'mynaui:clock-circle', submenu: laterMenu(it) });
		if (it.waiting) {
			if (it.waiting.open_url) menu.push({ id: 'open-app', label: 'Open', icon: 'mynaui:arrow-up-right', shortcut: 'E', action: () => answerOf(it)?.run() });
			menu.push({ id: 'done', label: 'Done', icon: 'mynaui:check', shortcut: 'X', action: () => void finish(it) });
			const w = it.waiting;
			const home = w.project_id ? (projectById(w.project_id)?.name ?? null) : null;
			dontBringChoices(w, home).forEach((c, i) =>
				dontBring.push({ id: `dont:${i}`, label: c.label, dividerBefore: i === 0, action: () => void waitingStore.dontBring(c.rule, c.label) }),
			);
		}
		if (it.kind === 'task' && it.task) menu.push({ id: 'done', label: 'Mark done', icon: 'mynaui:check', shortcut: 'X', action: () => finish(it) });
		if (it.kind === 'task' && it.task && it.triage) menu.push({ id: 'keep', label: 'Keep as is', icon: 'mynaui:archive', shortcut: 'E', action: () => void keepAsIs(it.task!) });
		if (it.kind === 'task' && it.task && it.task.status !== 'dismissed') {
			const t = it.task;
			menu.push({ id: 'archive', label: 'Archive', description: 'It leaves your lists. Search still finds it.', icon: 'mynaui:archive', action: () => archive(t) });
		}
		if (it.change) {
			const c = it.change;
			if (c.kind !== 'who') menu.push({ id: 'accept', label: c.kind === 'description' ? 'Stop adding them' : 'Add task', icon: 'mynaui:check', action: () => acceptChange(c) });
			menu.push(
				{ id: 'not-now', label: 'Not now', icon: 'mynaui:x', action: () => changeNotNow(c) },
				{ id: 'delete', label: 'Delete', icon: 'mynaui:trash', variant: 'destructive', dividerBefore: true, action: () => suggestionsStore.remove(c) },
			);
		} else if (!it.question && !it.waiting) menu.push({ id: 'open', label: 'Open on its own', icon: 'mynaui:arrow-up-right', shortcut: '↵', dividerBefore: menu.length > 0, action: () => openItem(it) });
		if (it.attention) {
			const a = it.attention;
			if (a.hide?.includes('later')) menu.push({ id: 'later', label: 'Later', icon: 'mynaui:clock-circle', action: () => void attention.hide(a, 'later') });
			if (a.hide?.includes('off')) menu.push({ id: 'off', label: offLabel(a), icon: 'mynaui:x', action: () => void attention.hide(a, 'off') });
		}
		menu.push(...dontBring);
		if (it.kind === 'task' && it.task) {
			const t = it.task;
			menu.push({ id: 'delete', label: 'Delete', icon: 'mynaui:trash', variant: 'destructive', dividerBefore: true, action: () => deleteTaskWithUndo(t) });
		}
		if (menu.length === 0) return;
		e.preventDefault();
		contextMenu.show({ x: e.clientX, y: e.clientY }, menu);
	}

	/**
	 * A task dropped in a new place among its section's rows. The rows past
	 * "Show all" keep their order after the ones shown.
	 */
	function moveTask(key: string, keys: string[]) {
		const section = sections.find((s) => s.rows.some((r) => r.key === key));
		// Every task in the section counts, including any a search hides.
		const full = section && sectionsFor(new Set([section.key]), '').find((s) => s.key === section.key);
		if (!full) return;
		const byKey = new Map(full.rows.map((r) => [r.key, r]));
		const order = [...keys.flatMap((k) => byKey.get(k) ?? []), ...full.rows.filter((r) => !keys.includes(r.key))];
		const tasks = order.flatMap((r) => (r.task ? [{ id: r.task.id, sort_order: r.task.sort_order }] : []));
		const moved = byKey.get(key)?.task;
		if (!moved) return;
		const writes = [...reorderValues(tasks, moved.id)].map(([id, sort_order]) => tasksStore.update(id, { sort_order }));
		void Promise.allSettled(writes).then((done) => {
			const failed = done.find((d) => d.status === 'rejected');
			if (failed) orderFailed((failed as PromiseRejectedResult).reason);
		});
	}
	function showAll(key: string, all: boolean) {
		// Everything you ever finished is a table's worth: "See all" under
		// Done opens the Table on Done. It is one look, so the view you
		// last chose stays the one the Inbox opens on. A phone has no
		// Table, so there the list opens in place.
		if (all && key === 'filter:done' && !phone) {
			closeSearch();
			windowShellStore.updateTab(tab.id, { route: routeFor('table', 'done') });
			return;
		}
		if (all) opened.add(key);
		else opened.delete(key);
	}
	const projectById = (id: string) => everyProject.find((p) => p.id === id) ?? null;
	/** The rows the list draws, in order. A folded section's rows are not drawn, so the keys skip them and the page does not open on one. */
	const listOrder = $derived(sections.filter((s) => !shownFolded.has(s.key)).flatMap((s) => s.rows));

	/** The project a thing sits in. A task keeps its project even when the project is not active. */
	function projectOf(it: InboxItem): ProjectSummary | null {
		const id = it.task?.project_id ?? it.projectId;
		return (id && everyProject.find((p) => p.id === id)) || null;
	}

	// ── what is chosen ─────────────────────────────────────────────────────
	// One choice for every view: a thing, a project, or nothing.
	type Choice = { kind: 'rest' } | { kind: 'item'; key: string } | { kind: 'project'; id: string };
	let choice = $state<Choice>({ kind: 'rest' });
	/** Escape in the list lets go: the right side shows nothing until you choose again. */
	let released = $state(false);
	/** Let go of what is chosen. In the calendar the month comes back. */
	function letGo() {
		choice = { kind: 'rest' };
		released = true;
	}

	/** The door's own width. A narrow pane has no room for the right side, so there a click opens the page. */
	let doorWidth = $state(0);
	const wide = $derived(doorWidth === 0 || doorWidth >= 960);
	/**
	 * The List sits on the left in the List view, and in the Calendar view
	 * where there is room beside it, so the month takes the right side. A
	 * narrow page draws the month alone.
	 */
	const listLeft = $derived(view === 'list' || ((view === 'calendar' || view === 'map' || (view === 'graph' && filtered)) && wide));
	/** The project the Graph is on. The List beside it shows only that project's things. */
	let graphProject = $state<string | null>(null);
	/** The Table's rows in the order it has them sorted, which it reports. */
	let tableOrder = $state<InboxItem[]>([]);
	/** Each project's time on that calendar, in minutes, for the List's headings. */
	let calMinutes = $state<ReadonlyMap<string, number>>(new Map());
	/** What J and K walk: the things the view shows, in the order it shows them. */
	const walked = $derived(view === 'map' && !listLeft ? todays : view === 'table' ? tableOrder : listLeft ? listOrder : items);

	/**
	 * Where the line between the two sides sits, when you have dragged it.
	 * Widths are kept in this browser only, as a choice of layout, and unset
	 * means the page's own share.
	 *
	 * The List view sets the list's width, as a mail app does: the list
	 * keeps room for a row and the right side room for a map. The other views
	 * set the right side's width, since a graph or a map takes whatever is
	 * left: each side keeps room for what it draws.
	 */
	const LIST_W_KEY = 'virtues-inbox-list-width';
	const READER_W_KEY = 'virtues-inbox-reader-width';
	const LIST_MIN = 320;
	/** Below this list width the view icons give way to a menu. */
	const NARROW_HEAD = 420;
	const LIST_READER_MIN = 420;
	const VIEW_MIN = 480;
	const READER_MIN = 380;
	let listW = $state<number | null>(readWidth(LIST_W_KEY));
	let readerW = $state<number | null>(readWidth(READER_W_KEY));
	const listMax = $derived(Math.max(LIST_MIN, doorWidth - LIST_READER_MIN));
	const readerMax = $derived(Math.max(READER_MIN, doorWidth - VIEW_MIN));
	const clamp = (lo: number, v: number, hi: number) => Math.round(Math.max(lo, Math.min(v, hi)));
	/**
	 * A side's width as drawn: the one you chose, held to the room there is,
	 * else the page's own share, worked out as the styles below work it out
	 * (`.main.list`, `.reader`). Working it out, where measuring would lag a
	 * frame behind a change of view, keeps a key press stepping from the
	 * width you see.
	 */
	const listShown = $derived(listW ? Math.min(listW, listMax) : clamp(400, doorWidth * 0.36, 520));
	const readerShown = $derived(readerW ? Math.min(readerW, readerMax) : clamp(380, doorWidth * 0.38, 560));
	function readWidth(key: string): number | null {
		try {
			const w = Number(localStorage.getItem(key));
			return w > 0 ? w : null;
		} catch {
			// Storage can be off (a private window). The page's own width serves.
			return null;
		}
	}
	function saveWidth(key: string, w: number | null) {
		try {
			if (w === null) localStorage.removeItem(key);
			else localStorage.setItem(key, String(w));
		} catch {
			// Storage can be off. The width holds until the page is left.
		}
	}
	function setListW(w: number | null) {
		listW = w;
		saveWidth(LIST_W_KEY, w);
	}
	function setReaderW(w: number | null) {
		readerW = w;
		saveWidth(READER_W_KEY, w);
	}

	// A thing that has since gone no longer counts as chosen. A task that
	// was on the right side when it went is kept there (`current`).
	const pickedKey = $derived(choice.kind === 'item' ? choice.key : null);
	const picked = $derived(pickedKey ? ([...listOnly, ...items].find((it) => it.key === pickedKey) ?? null) : null);
	const pickedProjectId = $derived(choice.kind === 'project' ? choice.id : null);
	const project = $derived(pickedProjectId ? (everyProject.find((p) => p.id === pickedProjectId) ?? null) : null);
	const atRest = $derived(!picked && !project);
	/**
	 * What the right side shows. The list opens on its first row, as a mail
	 * app opens on its first message, until you choose another or let go.
	 * The other views show only what you chose.
	 *
	 * It waits for the questions and what your server needs, which arrive on
	 * their own requests, so the right side does not open one thing and then another.
	 */
	const first = $derived(listReady ? (listOrder[0] ?? null) : null);
	/**
	 * A task that leaves the Inbox while it is on the right side stays there:
	 * finishing it, or setting a reminder, does not take the page away from
	 * under you. It stays until you choose something else, move with J or K,
	 * let go, or change the view. `shownBefore` remembers what was shown and
	 * the choice that showed it; any of those makes a new choice.
	 */
	let shownBefore: { it: InboxItem; choice: Choice; view: View } | null = null;
	const current = $derived.by(() => {
		const live = picked ?? (view === 'list' && wide && choice.kind === 'rest' && !released ? first : null);
		const was = shownBefore;
		const stays =
			!!was?.it.task && was.choice === choice && was.view === view && live?.key !== was.it.key && !items.some((it) => it.key === was.it.key);
		// The kept task is read from the store each time, so its status and
		// reminders are current and keys act on what is true now.
		const fresh = stays ? (tasksStore.find(was.it.task!.id) ?? was.it.task!) : null;
		const hidden = fresh ? reminderState(fresh, new Date()).hiddenUntil : null;
		const now = stays && fresh ? { ...was.it, task: fresh, reminded: hidden ? { until: hidden, label: remindLabel(hidden, new Date()) } : undefined, triage: undefined } : live;
		shownBefore = now ? { it: now, choice, view } : null;
		return now;
	});
	/**
	 * A message, an email, an invite or a suggestion has no page to keep
	 * once you act on it, so the right side moves on to the thing that took
	 * its row, as answering a question does. A task stays (above).
	 */
	$effect(() => {
		if (choice.kind !== 'item' || current || !wide || !listLeft || placesDone) return;
		const key = choice.key;
		if ([...listOnly, ...items].some((it) => it.key === key)) return;
		untrack(() => {
			const next = walked[Math.min(Math.max(shownAt, 0), walked.length - 1)];
			choice = next ? { kind: 'item', key: next.key } : { kind: 'rest' };
		});
	});
	/** The calendar is beside the List only while nothing is open on the right. */
	const linked = $derived(view === 'calendar' && wide && !current && !project);
	// A popover is open beside the calendar, so it closes when the calendar goes.
	$effect(() => {
		if (!linked) pop = null;
	});

	/**
	 * What is open in a popover beside the calendar: a thing or a project,
	 * and what was pressed to open it, a List row, a heading or a block.
	 */
	type Pop = { kind: 'item'; key: string; anchor: HTMLElement } | { kind: 'project'; id: string; anchor: HTMLElement };
	let pop = $state<Pop | null>(null);
	const popItem = $derived.by(() => {
		const p = pop;
		return p?.kind === 'item' ? ([...listOnly, ...items].find((it) => it.key === p.key) ?? null) : null;
	});
	const popProject = $derived.by(() => {
		const p = pop;
		return p?.kind === 'project' ? (everyProject.find((t) => t.id === p.id) ?? null) : null;
	});
	/** Open the popover's thing or project on the right, where Escape brings the calendar back. */
	function openPop() {
		const p = pop;
		pop = null;
		if (!p) return;
		released = false;
		choice = p.kind === 'item' ? { kind: 'item', key: p.key } : { kind: 'project', id: p.id };
	}
	/** Move the popover to another thing or project, beside the same anchor. */
	function popTo(next: { kind: 'item'; key: string } | { kind: 'project'; id: string }) {
		if (!pop) return;
		const anchor = pop.anchor;
		pop = next.kind === 'item' ? { kind: 'item', key: next.key, anchor } : { kind: 'project', id: next.id, anchor };
	}

	// Letting go lasts until you leave the view.
	$effect(() => {
		void view;
		untrack(() => (released = false));
	});

	/** The page an item opens, when it has one. */
	function itemRoute(it: InboxItem): { route: string; label?: string } | null {
		if (it.task) return { route: `/task/${it.task.id}`, label: it.task.title };
		if (it.note) return insightRoute(it.note);
		if (it.attention) return { route: it.attention.route };
		return null;
	}

	function openItem(it: InboxItem) {
		// What a skill made is read once you open it.
		if (it.attention?.kind === 'skill_new' && it.attention.hide?.includes('off')) void attention.hide(it.attention, 'off');
		const to = itemRoute(it);
		if (to) windowShellStore.open(to.route, { label: to.label, focusExisting: true });
		else if (it.waiting?.open_url) void openExternal(it.waiting.open_url);
	}

	/**
	 * ⌘-click (Ctrl elsewhere) on any row, in any of the views, opens its page
	 * in a new tab, as a link does. The rows call `pick` with a key and no
	 * event, so the door notes the modifier as the click passes down
	 * (`onclickcapture`) and `pick` reads it once.
	 */
	let newTabClick = false;
	function noteClick(e: MouseEvent) {
		newTabClick = e.metaKey || e.ctrlKey;
		if (newTabClick) setTimeout(() => (newTabClick = false));
	}

	/**
	 * What the box at the end of the right side asks for. A task and an
	 * insight draw their own box, at the end of their history; these are the
	 * rest, mockups so far.
	 */
	/**
	 * A question or a suggestion has no page of its own. In a narrow pane it
	 * opens under its row, and choosing it again closes it.
	 */
	function pick(key: string, el?: HTMLElement) {
		const it = [...listOnly, ...items].find((i) => i.key === key);
		if (!it) return;
		const to = newTabClick ? itemRoute(it) : null;
		newTabClick = false;
		if (to) {
			windowShellStore.openBeside(to.route, { label: to.label });
			return;
		}
		// Beside the calendar a thing opens in a popover, so the calendar stays.
		if (linked && el) {
			pop = { kind: 'item', key, anchor: el };
			return;
		}
		// A narrow pane, as on a phone, opens these under their row: a question,
		// a suggestion, and a message, an email or an invite, which have no
		// page of their own to go to.
		const under = !!(it.question || it.change || it.waiting);
		if (!wide && under && pickedKey === key) {
			choice = { kind: 'rest' };
			return;
		}
		released = false;
		if (wide || under) choice = { kind: 'item', key };
		else openItem(it);
		// The Table gives up width to the right side once a row is chosen, so
		// its columns narrow; the chosen row is kept in sight as they do.
		if (view === 'table' && wide) {
			void tick().then(() => document.querySelector(`[data-inbox-key="${CSS.escape(key)}"]`)?.scrollIntoView({ block: 'nearest' }));
		}
	}

	/**
	 * Answering the question open on the right moves to the next one, as the
	 * map moves from pin to pin. After the last, the right side says so and
	 * offers "Name more places" (`placesDone`).
	 */
	let placesDone = $state(false);
	/** "Name more places" found nothing left to name. */
	let noMorePlaces = $state(false);
	function reply(it: InboxItem, answer: PlaceAnswer) {
		if (!it.question) return;
		const open = current?.key === it.key;
		const i = asks.findIndex((a) => a.key === it.key);
		const next = asks[i + 1] ?? asks[i - 1] ?? null;
		if (open) {
			if (next) choice = { kind: 'item', key: next.key };
			else placesDone = true;
		}
		void questionsStore.answer(it.question, answer).then(() => {
			// The server may have a new question once this one is answered.
			if (open && placesDone && asks.length > 0) {
				placesDone = false;
				choice = { kind: 'item', key: asks[0].key };
			}
		});
	}
	async function nameMore() {
		const q = await questionsStore.more().catch((e) => {
			console.error('[InboxView] more places failed:', e);
			toast.error("Your server couldn't find more places", { description: 'Try again' });
			return undefined;
		});
		if (q === undefined) return;
		if (!q) {
			noMorePlaces = true;
			return;
		}
		placesDone = false;
		choice = { kind: 'item', key: `ask:${q.key}` };
	}
	// Choosing anything else ends the "That's all for now" note.
	$effect(() => {
		if (choice.kind !== 'rest') untrack(() => {
			placesDone = false;
			noMorePlaces = false;
		});
	});

	/**
	 * A task chosen in the project beside the list. It shows here when the
	 * Inbox lists it; one it does not list (a finished one, say) answers
	 * false and opens on its own page.
	 */
	function pickTask(t: Task): boolean {
		const key = `task:${t.id}`;
		if (![...listOnly, ...items].some((i) => i.key === key)) return false;
		pick(key);
		return true;
	}

	function pickProject(id: string, el?: HTMLElement) {
		const p = everyProject.find((t) => t.id === id);
		if (linked && el && p) {
			pop = { kind: 'project', id, anchor: el };
			return;
		}
		released = false;
		if (!wide && p) openProject(p);
		else choice = { kind: 'project', id };
	}

	/**
	 * Where the thing on show sat in what J and K walk. Once you finish it or
	 * set it aside its row goes, and the next one has moved up into its
	 * place, so stepping goes on from there and not from the top.
	 */
	let shownAt = -1;
	$effect(() => {
		const key = current?.key;
		const i = key ? walked.findIndex((it) => it.key === key) : -1;
		if (i >= 0) shownAt = i;
	});
	function step(by: number) {
		if (walked.length === 0) return;
		// By key: the thing on the right may be a copy, or not in the list at all.
		const at = current ? walked.findIndex((it) => it.key === current.key) : -1;
		const gone = current && at < 0 && shownAt >= 0;
		const from = at >= 0 ? at : gone ? Math.min(shownAt, walked.length) - (by > 0 ? 1 : 0) : by > 0 ? -1 : 0;
		const next = walked[(from + by + walked.length) % walked.length];
		released = false;
		choice = { kind: 'item', key: next.key };
		// A title a click focused would keep its row's pills showing after the choice moves on.
		if (document.activeElement instanceof HTMLElement && document.activeElement.matches('[data-row-title]')) document.activeElement.blur();
		document.querySelector(`[data-inbox-key="${CSS.escape(next.key)}"]`)?.scrollIntoView({ block: 'nearest' });
	}

	/** The pager on a project walks the projects it is listed with. */
	function stepProject(by: number) {
		if (!project) return;
		const peers = project.archived_at ? projectStore.archived : activeProjects;
		const i = peers.findIndex((p) => p.id === project.id);
		if (i >= 0) choice = { kind: 'project', id: peers[(i + by + peers.length) % peers.length].id };
	}

	/**
	 * What the right side's page is handed. A page reads its prop again
	 * after it waits on your server, and by then the choice may have moved
	 * on, so these never read through a `current` that is gone.
	 */
	const currentTaskId = $derived(current?.task?.id ?? null);
	/**
	 * The thing on show that gets the steps and the command box under its
	 * page: the kinds `nextSteps` answers for.
	 */
	const docked = $derived(
		at === 'inbox' && current && (current.waiting || current.change || (current.kind === 'task' && current.task && !isClosed(current.task))) ? current : null,
	);
	/**
	 * The List is empty: nothing of yours is waiting at all, today or later.
	 * Then the Inbox says so in one line on its paper, over the capture line.
	 * What your server needs to keep running is not yours to sort, so it
	 * does not count; a quiet button under the line opens it. The other
	 * filters say so in their list instead.
	 */
	const upkeepRows = $derived(sections.flatMap((s) => s.rows).filter((it) => it.attention));
	const atEmpty = $derived(
		filtered &&
			view === 'list' &&
			filter === 'now' &&
			pill === 'all' &&
			listReady &&
			tasksStore.loaded &&
			!q &&
			// A task you just finished may still be on the right; the last one done ends here too.
			// What your server needs, shown only because the list opens on its first row, does not count.
			!(current && items.some((it) => it.key === current.key) && !(choice.kind === 'rest' && current.attention)) &&
			!project &&
			sections.every((s) => s.rows.length === s.total && s.rows.every((it) => it.attention)),
	);
	/**
	 * Whether the right side is drawn. In the Inbox the Graph sits there,
	 * beside the List; on the Projects home it fills the page, so there is
	 * none. The Table runs the page's width until you choose a row.
	 */
	const showReader = $derived((view !== 'graph' || listLeft) && !(view === 'table' && !current && !project));
	/** The command box is on show: something that takes one is open beside the list. */
	const commandShown = $derived(!!docked && wide && !atEmpty && showReader);
	/** What D or T last asked the task page to open. It is for that task only. */
	let ask = $state<{ prop: 'due' | 'project'; at: number } | null>(null);
	$effect(() => {
		void currentTaskId;
		untrack(() => (ask = null));
	});
	const currentNoteKey = $derived(current?.note?.key ?? '');
	/**
	 * An insight leaves the Inbox once you have read it: when you move from
	 * it to something else, or leave the Inbox, it is set aside, and it
	 * stays on its project's page. Reading is the answer, so it has no button.
	 */
	let readNote: Note | null = null;
	$effect(() => {
		const shown = at === 'inbox' ? (current?.note ?? null) : null;
		untrack(() => {
			if (readNote && readNote.key !== shown?.key) void notesStore.dismiss(readNote, { quiet: true });
			readNote = shown;
		});
	});

	/** The right side starts at the top for each thing. */
	let readerEl = $state<HTMLElement | null>(null);
	/**
	 * The right side arrives with the highlight. When you move to another
	 * row, what it shows comes in from the side you moved toward, on the
	 * highlight's spring, so the list and the page read as one move. The
	 * next-step chips and the command box stay put under it.
	 */
	let arrived: { key: string | null; at: number } = { key: null, at: -1 };
	$effect(() => {
		const key = current?.key ?? null;
		const el = readerEl;
		untrack(() => {
			const at = key ? walked.findIndex((it) => it.key === key) : -1;
			const from = arrived;
			arrived = { key, at };
			if (!el || !key || from.key === null || from.key === key || reducedMotion()) return;
			const by = at < 0 || from.at < 0 ? 0 : Math.sign(at - from.at);
			for (const part of el.children) {
				if (part.classList.contains('command')) continue;
				part.animate({ opacity: [0, 1] }, { duration: 140, easing: 'ease-out' });
				if (by) part.animate({ transform: [`translateY(${by * 8}px)`, 'none'] }, { duration: SNAPPY.duration, easing: SNAPPY.easing });
			}
		});
	});
	const readerKey = $derived(current?.key ?? pickedProjectId ?? '');
	$effect(() => {
		void readerKey;
		untrack(() => readerEl?.scrollTo({ top: 0 }));
	});

	// ── projects that are out of view ───────────────────────────────────────

	/** A new task starts in the project you chose, if any. */
	function newTaskHere() {
		newTaskDialog.open(project && !project.archived_at ? { home: { kind: 'project', id: project.id } } : undefined);
	}

	function onKey(e: KeyboardEvent) {
		if (!active || e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey || e.repeat) return;
		// Enter on a focused button or link is that control's, not the list's.
		// A row's title is the row itself, which a click in a browser focuses: there Enter opens it.
		if (e.key === 'Enter' && e.target instanceof Element && e.target.closest('button:not([data-row-title]), a, [role="dialog"]')) return;
		if (newTaskDialog.isOpen || newProjectDialog.isOpen || dialogStore.pending) return;
		// The Later times have the keys while they are open. Escape closes them.
		if (later) {
			if (e.key === 'Escape') {
				e.preventDefault();
				later = null;
			}
			return;
		}
		const target = e.target;
		if (target instanceof Element && target.closest('input, textarea, [contenteditable="true"], [role="menu"], [role="grid"], [role="dialog"], .floating-content')) return;
		if (e.key === '/' && listLeft && view === 'list') {
			e.preventDefault();
			openSearch();
		} else if ((e.key === 'd' || e.key === 't') && listLeft && wide && current?.task && !isClosed(current.task)) {
			// Set the day or the project of the task on the right side.
			e.preventDefault();
			ask = { prop: e.key === 'd' ? 'due' : 'project', at: Date.now() };
		} else if (e.key === 'e' && at === 'inbox' && current && !current.task && answerOf(current)) {
			// The first thing the chosen row offers.
			e.preventDefault();
			answerOf(current)?.run();
		} else if (e.key === 'e' && current?.task && current.triage && current.kind === 'task') {
			// Keep a task in Triage as it is.
			e.preventDefault();
			void keepAsIs(current.task);
		} else if (e.key === 'x' && current && ((current.kind === 'task' && current.task) || current.waiting || current.attention?.kind === 'skill_new')) {
			e.preventDefault();
			void finish(current);
		} else if (e.key === 'c') {
			e.preventDefault();
			newTaskHere();
		} else if (e.key === 'C') {
			e.preventDefault();
			void newProject();
		} else if (e.key === 'h' && listLeft && (current?.task || current?.waiting) && !current.reminded) {
			e.preventDefault();
			askLater(current.key);
		} else if (e.key === 'Escape' && (!atRest || current)) {
			letGo();
		} else if (e.key === 'j' || e.key === 'ArrowDown') {
			e.preventDefault();
			step(1);
		} else if (e.key === 'k' || e.key === 'ArrowUp') {
			e.preventDefault();
			step(-1);
		} else if (e.key === 'Enter' && current) {
			e.preventDefault();
			openItem(current);
		} else if (e.key === 'Enter' && project) {
			e.preventDefault();
			openProject(project);
		}
	}

	// ── the menus on the line above the list ───────────────────────────────
	function menuUnder(e: MouseEvent, menu: ContextMenuItem[], placement: 'bottom-start' | 'bottom-end' = 'bottom-start') {
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show({ x: rect.left, y: rect.bottom }, menu, {
			anchor: { x: rect.left, y: rect.top, width: rect.width, height: rect.height },
			placement,
		});
	}
	/**
	 * The page bar's right end holds the page's controls, so no second bar
	 * runs under it: for what is open on the right, back to the calendar,
	 * previous, next and open on its own; for the list, search, arrange and
	 * New. On the phone they go to the top bar beside the menu button: the
	 * view menu and the list's controls.
	 */
	const pageBar = usePageActions(() => (phone ? phoneControls : pageControls), { phone: true });
	/** Each view. On the Projects page the List is ProjectsView's own, so it leads the menu. */
	const viewItems = (): ContextMenuItem[] => [
		...(at === 'threads'
			? [{ id: 'projects-list', label: 'List', role: 'menuitemradio', checked: false, action: () => windowShellStore.updateTab(tab.id, { route: '/projects' }) } satisfies ContextMenuItem]
			: []),
		...VIEWS.map((v): ContextMenuItem => ({ id: v.id, label: v.label, role: 'menuitemradio', checked: v.id === view, action: () => setView(v.id) })),
	];
	const filterOptions = FILTERS.map((f) => ({ value: f, label: FILTER_LABEL[f] }));
	/** What a tab or a pill with nothing in it says. */
	const EMPTY_FILTER: Record<Exclude<InboxFilter, 'now'> | 'pill', string> = {
		pill: 'Nothing of this kind is waiting on you.',
		later: 'Nothing is waiting in Later.',
		done: 'Tasks you finish show up here.',
	};
	const newItems = (): ContextMenuItem[] => [
		{ id: 'task', label: 'New task', shortcut: 'C', action: newTaskHere },
		{ id: 'project', label: 'New project', shortcut: '⇧C', action: () => newProject() },
	];

	const loadFailed = $derived(!tasksStore.loaded && !!tasksStore.error);
	/** The add box, which stands down while the command box is on show so the view has one box. */
	// Hidden whenever something is open beside the list, with a command box or
	// without, so the box and its fade do not come and go as J and K step.
	const addShown = $derived(at === 'inbox' && listReady && !loadFailed && (!phone || view === 'list') && !(wide && showReader && listLeft && current));
</script>

<svelte:window onkeydown={onKey} />

<!-- The add box: one typed line becomes a task. It is a field at the
     bottom of the view. -->
{#snippet captureLine()}
	<div class="capture docked">
		<span class="capture-ring" aria-hidden="true"></span>
		<input
			bind:value={captureText}
			placeholder="Add a task, like “laundry next week”"
			aria-label="Add a task"
			aria-describedby={captured && taskWhen(captured) ? 'capture-due' : undefined}
			onkeydown={(e) => {
				if (e.key === 'Enter' && !inComposition(e)) {
					e.preventDefault();
					void capture();
				} else if (e.key === 'Escape') {
					captureText = '';
					e.currentTarget.blur();
				}
			}}
		/>
		{#if captured && taskWhen(captured)}
			<span id="capture-due" class="capture-due" transition:fade>{taskWhen(captured)}</span>
		{/if}
	</div>
{/snippet}

<!-- The Inbox's views, side by side as icons in the pill row the tabs use:
     the same control in the same corner of every view. -->
<!-- A list too narrow for the five view icons beside the tabs names its view in a menu instead, so the head stays one line. -->
{#snippet viewSwitch()}
	{#if at === 'inbox' && !phone}
		{#if listLeft && wide && listShown < NARROW_HEAD}
			<span class="views">
				<Button variant="ghost" class="viewpick" haspopup="menu" onclick={(e) => menuUnder(e, viewItems(), 'bottom-end')}>
					{VIEWS.find((v) => v.id === view)?.label}
					<Icon icon="mynaui:chevron-down" width="14" />
				</Button>
			</span>
		{:else}
			<span class="views"><PillTabs value={view} options={viewOptions} label="View" onchange={setView} /></span>
		{/if}
	{/if}
{/snippet}

<!-- The head of the Inbox, the same over every view: the tabs and the
     views, then over Now the kinds, all in one kind of pill row. -->
{#snippet listHead()}
	{#if filtered}
		<div class="filter-row">
			<PillTabs value={filter} options={filterOptions} label="Show" onchange={setFilter} />
			{@render viewSwitch()}
		</div>
		{#if filter === 'now'}
			<div class="pills">
				<PillTabs value={pill} options={pillOptions} label="Kind" onchange={(p) => (pill = p)} scroll />
			</div>
		{/if}
	{/if}
{/snippet}

<!-- An Inbox with nothing in it: what it is for, and the ways to start. -->
{#snippet emptyInbox()}
	<div class="inbox-empty">
		<h2 class="h2">Your inbox is empty.</h2>
		<p class="para">Tasks you add show up here. So do notes and questions from your server, once it has something to read.</p>
		{#if anyReminded}
			<p class="para">
				{#if nextBack}The next one comes back {remindPhrase(nextBack, now)}.{/if}
				What you set for later is under <TextAction inline onclick={() => setFilter('later')}>Later</TextAction>.
			</p>
		{/if}
		<div class="inbox-empty-acts">
			<Button variant="primary" onclick={newTaskHere}>New task</Button>
			<Button variant="secondary" onclick={() => void newProject()}>New project</Button>
			<TextAction onclick={() => windowShellStore.open('/sources', { focusExisting: true })}>Add a source</TextAction>
		</div>
	</div>
{/snippet}

{#snippet rowUnder(it: InboxItem)}
	{#if it.question}
		<QuestionDetail question={it.question} compact onAnswer={(a) => reply(it, a)} />
	{:else if it.change}
		{@const c = it.change}
		<ChangeDetail change={c} compact onAccept={() => acceptChange(c)} onAnswer={(p) => void suggestionsStore.answer(c, p)} onNotNow={() => changeNotNow(c)} />
	{:else if it.waiting}
		<WaitingDetail waiting={it.waiting} compact onDone={() => void finish(it)} onLater={(when) => void laterAt(it, when)} />
	{/if}
{/snippet}

{#snippet listControls()}
	{#if listLeft && view === 'list'}
		{#if searching}
			<input
				bind:this={searchField}
				bind:value={query}
				class="search"
				type="search"
				placeholder="Search"
				aria-label="Search the list"
				onkeydown={(e) => {
					if (e.key === 'Escape') {
						e.preventDefault();
						closeSearch();
					}
				}}
				onblur={() => {
					if (!query.trim()) searching = false;
				}}
			/>
		{:else}
			<IconButton icon="mynaui:search" label="Search" shortcut="/" onclick={openSearch} />
		{/if}
	{/if}
	<!-- The Graph puts New on its field. -->
	{#if !(view === 'graph' && wide)}
		<IconButton icon="mynaui:plus" label="New" haspopup="menu" onclick={(e) => menuUnder(e, newItems(), 'bottom-end')} />
	{/if}
{/snippet}

{#snippet phoneControls()}
	{#if pickView}
		<Button variant="ghost" class="viewpick" haspopup="menu" onclick={(e) => menuUnder(e, viewItems())}>
			{VIEWS.find((v) => v.id === view)?.label}
			<Icon icon="mynaui:chevron-down" width="14" />
		</Button>
	{/if}
	{@render listControls()}
{/snippet}

{#snippet pageControls()}
	<span class="acts">
		{#if wide && !atEmpty && showReader && (current || project)}
			<!-- What you chose covers the calendar, map or graph; this brings it back, as Escape does. -->
			{#if view === 'calendar'}
				<IconButton icon="mynaui:calendar" label="Back to the calendar" shortcut="Esc" onclick={letGo} />
			{:else if view === 'map' && listLeft}
				<IconButton icon={VIEW_ICON.map} label="Back to the map" shortcut="Esc" onclick={letGo} />
			{:else if view === 'graph' && listLeft}
				<IconButton icon={VIEW_ICON.graph} label="Back to the graph" shortcut="Esc" onclick={letGo} />
			{/if}
			{#if current}
				<IconButton icon="mynaui:chevron-up" label="Previous" shortcut="K" onclick={() => step(-1)} />
				<IconButton icon="mynaui:chevron-down" label="Next" shortcut="J" onclick={() => step(1)} />
				{#if !current.question && !current.change}
					<IconButton icon="mynaui:arrow-up-right" label="Open on its own" shortcut="↵" onclick={() => openItem(current)} />
				{/if}
			{/if}
			<span class="sep" aria-hidden="true"></span>
		{/if}
		{@render listControls()}
	</span>
{/snippet}

<div class="door" class:empty-door={atEmpty} class:phone bind:clientWidth={doorWidth} onclickcapture={noteClick}>
	{#if atEmpty}
		<div class="empty-scene" transition:fade>
			<div class="zero-words">
				<p class="zero-line">Nothing is waiting on you.</p>
				{#if upkeepRows.length > 0}
					<button type="button" class="zero-note" onclick={() => pick(upkeepRows[0].key)}>Your server needs a look</button>
				{:else if anyReminded}
					<button type="button" class="zero-note" onclick={() => setFilter('later')}>What you set for later is under Later.</button>
				{/if}
			</div>
		</div>
	{/if}
	<!-- No title: the lit door says where you are, and the list's head
	     starts the page. The Projects page draws its own above the Graph
	     (ProjectsView). -->
	<Page maxWidth="none" padding="none" scrollable={false} class="flex flex-col md:flex-row">
		<div
			class="main"
			class:adds={addShown}
			class:list={listLeft && wide && !atEmpty}
			style:flex-basis={listLeft && wide && listW && !atEmpty ? `${listShown}px` : undefined}
		>
			<!-- A view drawn outside a tab has no page bar, so the list's
			     controls keep a bar of their own there. The phone puts them in
			     its top bar. -->
			{#if !pageBar.inToolbar && !phone}
				<div class="bar">
					<span class="acts">{@render listControls()}</span>
				</div>
			{/if}

			<!-- The Inbox's head is drawn once, over every view and at the list's
			     width, so the tabs and the views stay where they are when the
			     view under them changes. The phone's head scrolls with its list. -->
			{#if at === 'inbox' && !phone}
				<div class="head" style:width={wide ? `${listShown}px` : undefined}>{@render listHead()}</div>
			{/if}

			{#if loadFailed}
				<p class="empty">
					Your server couldn't load your tasks. Check that it's running, then
					<TextAction inline onclick={() => void tasksStore.load()}>try again</TextAction>.
				</p>
			{:else if view === 'graph' && !listLeft && !tasksStore.loaded}
				<div class="body" aria-hidden="true"></div>
			{:else if view === 'graph' && !listLeft}
				<InboxGraph
					{items}
					projects={activeProjects}
					{projectOf}
					picked={picked?.key ?? null}
					onPick={pick}
					onOpen={(key) => {
						const it = items.find((i) => i.key === key);
						if (it) openItem(it);
					}}
					onProject={pickProject}
					onFocus={(id) => (graphProject = id)}
					dockInset={addShown && !listLeft ? 64 : 0}
					onNew={newTaskHere}
					newOnField={wide}
					openRows={!showReader}
				/>
			{:else if view === 'calendar' && !wide}
				<div class="body"><InboxCalendar stateKey={tab.id} {items} picked={picked?.key ?? null} onPick={pick} {projectOf} projects={activeProjects} {now} /></div>
			{:else if view === 'map' && !wide}
				<InboxMap stateKey={tab.id} {items} {now} picked={picked?.key ?? null} onPick={pick} {projectOf} />
			{:else if view === 'table' && listReady}
				<InboxTable
					items={tabRows}
					none={filtered && !(filter === 'now' && pill === 'all') ? EMPTY_FILTER[filter === 'now' ? 'pill' : filter] : undefined}
					done={filtered && filter === 'done'}
					bind:order={tableOrder} picked={picked?.key ?? null} {projectOf} {nameOf} onPick={pick} onDone={finish} onMenu={rowMenu} />
			{:else if !listReady}
				<div class="body" aria-hidden="true">
					{#each [0, 1, 2, 3] as i (i)}<div class="placeholder"></div>{/each}
				</div>
			{:else if atEmpty}
				<!-- The line stands in the Inbox (below the bar); the filter
				     and the capture line stay, so there is always a way to the
				     rest and a way to add one. -->
				<div class="body">{#if phone}{@render listHead()}{/if}</div>
			{:else if sections.length === 0 && tasksStore.loaded && !q && filtered && (filter !== 'now' || pill !== 'all')}
				<!-- A tab or a pill with nothing in it says so where its rows
				     would start, under the same head. -->
				<div class="body listed">
					{#if phone}{@render listHead()}{/if}
					<p class="clear">{EMPTY_FILTER[filter === 'now' ? 'pill' : filter]}</p>
				</div>
			{:else if sections.length === 0 && tasksStore.loaded && !q}
				{@render emptyInbox()}
			{:else}
				<div class="body listed">
					{#if phone}{@render listHead()}{/if}
					{#if q && sections.every((s) => s.key === 'upkeep')}
						<p class="clear">Nothing in the list matches “{query.trim()}”.</p>
					{/if}
					{#if triageClear}
						<p class="clear" transition:slide><Icon icon="mynaui:check" width="14" /> Triage is clear</p>
					{/if}
					<!-- A new tab, kind or view is a new list: it is drawn in place,
					     so its rows do not play leaving and arriving. -->
					{#key listKind}
					<InboxList
						{sections}
						fadeReminded={!(filtered && filter === 'later')}
						onShowAll={q ? undefined : showAll}
						folded={shownFolded}
						onFold={q ? undefined : setFolded}
						picked={current?.key ?? null}
						pickedProject={pickedProjectId}
						{projectOf}
						{projectById}
						onPick={pick}
						onProject={pickProject}
						onSubject={(link) =>
							newTabClick
								? windowShellStore.openBeside(subjectUrl(link), { label: subjectName(link) })
								: windowShellStore.open(subjectUrl(link), { label: subjectName(link), focusExisting: true })}
						onMoveProject={arrange === 'threads' ? moveProjects : undefined}
						onMoveTask={arrange === 'threads' ? moveTask : undefined}
						onLater={(key, when) => {
							const it = [...items, ...waits].find((x) => x.key === key);
							if (it) void laterAt(it, when);
						}}
						actsOf={at === 'inbox' ? actsOf : undefined}
						bind:later
						{sweeping}
						{finishing}
						{moving}
						onDone={finish}
						onMenu={rowMenu}
						under={wide ? undefined : rowUnder}
						minutes={linked ? calMinutes : undefined}
					/>
					{/key}
				</div>
			{/if}

			<!-- One box at the bottom of every tab and view. It adds a task
			     until something is open beside the list, and then the one
			     box is that thing's command box. A phone's Calendar and Map
			     fill the screen, so they have none. -->
			{#if addShown}
				<div class="capture-dock" class:wide={!listLeft}>{@render captureLine()}</div>
			{/if}
		</div>

		{#if wide && listLeft && !atEmpty}
			<PaneDivider
				width={listShown}
				min={LIST_MIN}
				max={listMax}
				label="Resize the list. Double-click to put it back"
				onchange={setListW}
				onreset={() => setListW(null)}
			/>
		{:else if wide && showReader && !atEmpty}
			<PaneDivider
				width={doorWidth - readerShown}
				min={VIEW_MIN}
				max={Math.max(VIEW_MIN, doorWidth - READER_MIN)}
				label="Resize the two sides. Double-click to put them back"
				onchange={(left) => setReaderW(doorWidth - left)}
				onreset={() => setReaderW(null)}
			/>
		{/if}

		{#if wide && !atEmpty && showReader}
			<section
				class="reader"
				bind:this={readerEl}
				style:flex-basis={!listLeft && readerW ? `${readerShown}px` : undefined}
				aria-label="Chosen"
				class:mapped={!!current?.question}
				class:docked={!!docked}
			>
				{#if current?.task}
					<TaskDetail taskId={currentTaskId} {ask} />
				{:else if current?.waiting}
					{@const it = current}
					{#key it.key}
						<WaitingDetail waiting={it.waiting!} docked={!!docked} onDone={() => void finish(it)} onLater={(when) => void laterAt(it, when)} />
					{/key}
				{:else if current?.note}
					<InsightDetail key={currentNoteKey} layout="pane" />
				{:else if current?.question}
					{@const q = current.question}
					<div class="map-fill"><QuestionDetail question={q} onAnswer={(a) => reply(current, a)} /></div>
				{:else if current?.change}
					{@const c = current.change}
					<div class="block">
						<ChangeDetail change={c} docked={!!docked} onAccept={() => acceptChange(c)} onAnswer={(p) => void suggestionsStore.answer(c, p)} onNotNow={() => changeNotNow(c)} />
					</div>
				{:else if current?.attention}
					{@const a = current.attention}
					<div class="block">
						{#if a.kind === 'skill_new' && a.route.startsWith('/page/')}
							<PagePeek pageId={a.route.slice('/page/'.length)} from={a.body} />
						{:else}
							<h2 class="h2">{a.title}</h2>
							<p class="para">{a.body}</p>
						{/if}
						<div class="row-btns">
							<Button variant="secondary" onclick={() => openItem(current)} tip="Open the page that shows it" tipKey="enter">{a.action ?? 'Open'}</Button>
							{#if a.hide?.includes('later')}<Button variant="ghost" onclick={() => void attention.hide(a, 'later')}>Later</Button>{/if}
							{#if a.hide?.includes('off')}<Button variant="ghost" onclick={() => void attention.hide(a, 'off')}>{offLabel(a)}</Button>{/if}
						</div>
					</div>
				{:else if placesDone}
					<div class="block">
						<h2 class="h2">That's all for now.</h2>
						{#if noMorePlaces}
							<p class="para">There are no more places to name. Your server will ask as you go somewhere new.</p>
						{:else}
							<p class="para">Your server will ask about other places as you go.</p>
							<span><Button variant="secondary" onclick={nameMore}>Name more places</Button></span>
						{/if}
					</div>
				{:else if project}
					{#key project.id}
						<div class="block">
							<ProjectPreview {project} onOpen={() => openProject(project)} onStep={stepProject} onTask={pickTask} />
						</div>
					{/key}
				{:else if view === 'graph'}
					<!-- The list is on the left, so the right side holds the field until you choose something. -->
					<div class="cal-pane">
						<InboxGraph
							{items}
							projects={activeProjects}
							{projectOf}
							picked={null}
							onPick={pick}
							onOpen={(key) => {
								const it = items.find((i) => i.key === key);
								if (it) openItem(it);
							}}
							onProject={(id) => {
								const p = everyProject.find((x) => x.id === id);
								if (p) openProject(p);
							}}
							onFocus={(id) => (graphProject = id)}
						/>
					</div>
				{:else if view === 'map'}
					<!-- The list is on the left, so the right side holds the map until you choose something. -->
					<div class="cal-pane"><InboxMap stateKey={tab.id} {items} {now} picked={null} onPick={pick} {projectOf} /></div>
				{:else if view === 'calendar'}
					<!-- The list is on the left, so the right side holds the calendar until you choose something. -->
					<div class="cal-pane">
						<InboxCalendar stateKey={tab.id} {items} picked={popItem?.key ?? null} onPick={pick} {projectOf} projects={activeProjects} {now} bind:minutes={calMinutes} />
					</div>
				{:else if view === 'list'}
					<!-- The list is already on the left, so the right side does not repeat it. -->
					{#if sections.length > 0}
						<p class="reader-empty">Choose something to see it here.</p>
					{:else if listReady && tasksStore.loaded && !q}
						{@render emptyInbox()}
					{/if}
				{/if}
				{#if docked}
					{@const it = docked}
					<!-- What to do with it next, floating at the bottom of its page. -->
					<div class="command">
						<CommandDock
							steps={nextSteps(it)}
							placeholder="Say what to do with this, or press Return for the next"
							onSend={(text) => sayAbout(it, text)}
							onStep={step}
						/>
					</div>
				{/if}
			</section>
		{/if}
	</Page>

	{#if pop && (popItem || popProject)}
		{@const range = calendarState.views[tab.id]?.range ?? 'week'}
		<CalendarPopover
			anchor={pop.anchor}
			item={popItem}
			project={popProject}
			tasks={popProject ? items.filter((it) => it.task && projectOf(it)?.id === popProject.id) : []}
			minutes={popProject ? calMinutes.get(popProject.id) : undefined}
			rangeWord={range}
			{projectOf}
			{nameOf}
			onOpen={openPop}
			onDone={(it) => {
				pop = null;
				void finish(it);
			}}
			onPickItem={(key) => popTo({ kind: 'item', key })}
			onProject={(id) => popTo({ kind: 'project', id })}
			onClose={() => (pop = null)}
		/>
	{/if}

	{#if laterBarItem}
		<!-- Later for a task with no row in the list to open under: a bar over the page. -->
		<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
		<div class="remind-veil" onclick={() => (later = null)}>
			<div class="remind-bar" role="dialog" aria-label="Later" tabindex="-1" onclick={(e) => e.stopPropagation()}>
				<p class="remind-about">When should {laterBarItem.title} come back?</p>
				<RemindChoices {now} numbered={later?.keys ?? false} onPick={(when) => laterAt(laterBarItem, when)} />
			</div>
		</div>
	{/if}
</div>

<style>
	.door {
		position: relative;
		height: 100%;
		min-height: 0;
	}
	/* The reminder bar sits over the page. A click beside it closes it. */
	.remind-veil {
		position: absolute;
		inset: 0;
		z-index: 20;
		display: flex;
		align-items: flex-start;
		justify-content: center;
		padding-top: 120px;
	}
	.remind-bar {
		width: min(420px, calc(100% - 32px));
		box-sizing: border-box;
		padding: 12px 8px 8px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-surface-elevated);
		box-shadow: var(--shadow-float);
	}
	.remind-about {
		margin: 0 12px 8px;
		overflow: hidden;
		font-size: var(--text-caption);
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--color-foreground-muted);
	}
	/* The page is always split: how you find a thing on the left, the thing
	   itself on the right. */
	.main {
		display: flex;
		flex: 1 1 auto;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
	}
	/* In the list the page is laid out as a mail app: the list takes a fixed
	   share of the width, or the width you dragged it to, and the chosen
	   thing gets the rest. */
	/* The default shares here are worked out again in `listShown` and
	   `readerShown`. Change both together. */
	.main.list {
		flex: 0 0 clamp(400px, 36%, 520px);
	}
	.main.list ~ .reader {
		flex: 1 1 auto;
	}

	/* On a phone, one quiet line above the list: the view menu and the
	   list's controls. On the desktop they are in the page bar. */
	.bar {
		display: flex;
		flex: none;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
		height: 48px;
		box-sizing: border-box;
		padding: 0 12px 0 16px;
		border-top: 1px solid var(--color-border-subtle);
		border-bottom: 1px solid var(--color-border-subtle);
	}
	/* The view picker's words line up with the page's edge. */
	:global(.v-btn.viewpick) {
		padding: 0 8px;
		color: var(--color-foreground);
	}
	.acts {
		display: inline-flex;
		flex: 0 1 auto;
		align-items: center;
		gap: 4px;
		min-width: 0;
	}
	/* Space between the controls for what is open and the list's own. */
	.sep {
		width: 8px;
	}

	/* The list scrolls inside the left side. The side
	   padding leaves room for a row's wash, which is wider than its text. */
	.body {
		flex: 1 1 auto;
		min-height: 0;
		padding: 16px 24px 24px;
		overflow: auto;
	}
	/* The search field takes the place of its button in the bar. */
	.search {
		width: 180px;
		height: var(--control-h);
		padding: 0 12px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-md);
		background: var(--color-surface);
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-foreground);
		animation: search-open var(--motion-state) var(--ease-premium);
	}
	@keyframes search-open {
		from {
			width: 34px;
			opacity: 0;
		}
	}
	/* The List's head: the tabs, and under them the kind pills. */
	.filter-row {
		display: flex;
		align-items: center;
		margin: -4px 0 12px;
	}
	.views {
		margin-left: auto;
	}
	/* The Inbox's head, over every view. Its row keeps the phone's pull
	   toward the bar only inside a scrolling list. */
	.head {
		flex: none;
		box-sizing: border-box;
		max-width: 100%;
		padding: 12px 24px 0;
	}
	.head .filter-row {
		margin-top: 0;
	}
	.head ~ .body {
		padding-top: 4px;
	}
	.pills {
		margin: 0 0 12px;
	}
	/* On a phone the kinds stay on one line that scrolls sideways, out to
	   the screen's edges. The first one still starts where the rows do. */
	.door.phone .pills {
		--pill-tabs-inset: var(--list-gutter, 24px);
		margin-inline: calc(-1 * var(--pill-tabs-inset));
	}
	/* The capture line: a row like the others, with a field for a title. */
	.capture {
		display: flex;
		align-items: center;
		/* 16px after the ring, so what you type starts where the rows' titles do. */
		gap: 16px;
		min-height: 36px;
		margin: 0 -12px 16px;
		padding: 0 12px;
		border-radius: var(--radius-md);
		color: var(--color-foreground-subtle);
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.capture:focus-within {
		background: var(--hover-bg);
		color: var(--color-foreground-muted);
	}
	.capture input {
		flex: 1 1 auto;
		min-width: 0;
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-foreground);
		outline: none;
	}
	.capture input::placeholder {
		color: var(--color-foreground-subtle);
	}
	.capture-due {
		flex: none;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
	}
	/* The add box is a round field that floats over the bottom of the view:
	   the rows run under it and fade out before they reach it. */
	.main {
		position: relative;
	}
	.capture-dock {
		position: absolute;
		right: 0;
		bottom: 0;
		left: 0;
		z-index: 1;
		padding: 0 24px 16px;
		pointer-events: none;
	}
	.capture-dock .capture {
		pointer-events: auto;
	}
	.door:not(.phone) .main.adds .body.listed,
	.door:not(.phone) .main.adds :global(.inbox-table) {
		padding-bottom: 88px;
		scroll-padding-bottom: 96px;
		mask-image: linear-gradient(to bottom, #000 calc(100% - 84px), transparent calc(100% - 44px));
	}
	/* A phone's view ends at the door bar, or at the keys while they are
	   up, so there the field has its own strip just above either. */
	.door.phone .capture-dock {
		position: static;
		flex: none;
		padding: 8px 16px;
	}
	/* Under a view that fills the page (the Table), the box keeps a reading width. */
	.capture-dock.wide .capture {
		max-width: 560px;
		margin: 0 auto;
	}
	.capture.docked {
		height: 44px;
		margin: 0;
		padding: 0 16px 0 14px;
		box-sizing: border-box;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-full);
		background: var(--color-surface);
		gap: 12px;
		transition: border-color var(--motion-hover-out) var(--ease-premium);
	}
	.door.phone .capture.docked {
		height: 48px;
	}
	.capture.docked:hover,
	.capture.docked:focus-within {
		border-color: var(--color-border-strong);
		background: var(--color-surface);
	}
	/* Mobile Safari zooms the page when a field with smaller type takes focus. */
	.capture.docked input {
		font-size: var(--text-body);
	}
	.capture-ring {
		flex: none;
		width: 16px;
		height: 16px;
		box-sizing: border-box;
		border: 1.5px solid var(--color-foreground-subtle);
		border-radius: 50%;
	}
	.empty-door .capture-dock {
		pointer-events: auto;
	}
	/* A task's row runs to the screen's edges on a phone, so the list is told
	   how far in it sits, and a row pulled sideways does not scroll the list. */
	/* The phone has no title and its controls are in the top bar, so the
	   list starts under that bar. */
	.door.phone .main {
		padding-top: 24px;
	}
	.door.phone .body.listed {
		--list-gutter: 24px;
		overflow-x: hidden;
	}
	@media (prefers-reduced-motion: reduce) {
		.search {
			animation: none;
		}
	}
	.clear {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0 0 16px;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.empty {
		flex: 1 1 auto;
		margin: 16px 24px 0;
		max-width: 520px;
		font-size: var(--text-label);
		line-height: 24px;
		color: var(--color-foreground-muted);
	}
	/* Where a row will be while the list loads. */
	/* One a row's height (56px with its margins), so the list does not jump when it arrives. */
	.placeholder {
		height: 48px;
		margin: 4px 0;
		border-radius: var(--radius-lg);
		background: var(--fill-bg);
	}

	/* The right side: the chosen thing, whole. */
	/* The List is empty: the Inbox is plain paper, its line stands in the
	   middle under the bar, and the list's side gives up its width. The
	   picture shows on a new chat only. */
	.empty-scene {
		position: absolute;
		inset: 48px 0 0;
		z-index: 0;
		pointer-events: none;
	}
	.empty-door :global(.main) {
		position: relative;
		z-index: 1;
		background: none;
		/* The page lies over the line; only its controls take clicks, so
		   the button under the line is reachable. */
		pointer-events: none;
	}
	.empty-door :global(.main .bar),
	.empty-door :global(.main .body > *) {
		pointer-events: auto;
	}
	.zero-words {
		position: absolute;
		top: 30%;
		left: 50%;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 12px;
		transform: translateX(-50%);
		pointer-events: auto;
	}
	.zero-words .zero-line {
		position: static;
		transform: none;
	}
	.zero-note {
		padding: 6px 16px;
		border: 0;
		border-radius: var(--radius-full);
		background: none;
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium);
		animation: zero-rise-plain 900ms var(--ease-premium) 400ms backwards;
	}
	.zero-note:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	@keyframes zero-rise-plain {
		from {
			opacity: 0;
			transform: translateY(8px);
		}
	}
	.zero-line {
		position: absolute;
		top: 28%;
		left: 50%;
		margin: 0;
		padding: 12px 20px;
		border-radius: var(--radius-full);
		transform: translateX(-50%);
		font-family: var(--font-serif);
		font-size: var(--md-h2-size);
		line-height: 28px;
		white-space: nowrap;
		color: var(--color-foreground);
		animation: zero-rise 900ms var(--ease-premium) 200ms backwards;
	}
	@keyframes zero-rise {
		from {
			opacity: 0;
			transform: translate(-50%, 8px);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.zero-line,
		.zero-note {
			animation: none;
		}
	}
	/* The calendar fills the right side under its bar and scrolls inside itself. */
	.cal-pane {
		height: calc(100% - 48px);
		min-height: 0;
	}
	.reader {
		flex: 0 0 clamp(380px, 38%, 560px);
		min-width: 0;
		box-sizing: border-box;
		overflow-y: auto;
		border-left: 1px solid var(--color-border-subtle);
	}
	/* A task's page with its command box: the box stays at the bottom of the
	   side, under a short page and over a long one that scrolls beneath it.
	   It is as wide as the page above and as far from the bottom as the
	   list's add box. */
	.reader.docked {
		display: flex;
		flex-direction: column;
	}
	.reader.docked > :global(:not(.command)) {
		flex: none;
		width: 100%;
		box-sizing: border-box;
	}
	.command {
		position: sticky;
		bottom: 0;
		z-index: 1;
		flex: none;
		width: 100%;
		max-width: 720px;
		margin: auto auto 0;
		padding: 24px 48px 16px;
		box-sizing: border-box;
	}
	/* A place question is a map from edge to edge of the right side. */
	.reader.mapped {
		position: relative;
		overflow: hidden;
	}
	.map-fill {
		position: absolute;
		inset: 0;
	}
	.inbox-empty {
		display: flex;
		flex-direction: column;
		gap: 12px;
		max-width: 440px;
		padding: 40px;
	}
	.inbox-empty .h2,
	.inbox-empty .para {
		margin: 0;
	}
	.inbox-empty-acts {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px;
		margin-top: 8px;
	}
	.reader-empty {
		margin: 0;
		padding: 40px 48px;
		font-size: var(--text-label);
		color: var(--color-foreground-muted);
	}
	/* The right side's one reading column, as a task's page and a message's have. */
	.block {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 16px;
		max-width: 720px;
		margin: 0 auto;
		padding: 40px 48px 64px;
		box-sizing: border-box;
	}
	.block > .h2 {
		font-size: var(--text-title);
		line-height: 40px;
		overflow-wrap: anywhere;
	}
	.block > :global(section),
	.block > :global(ul) {
		align-self: stretch;
	}
	/* A server item's buttons: what fixes it, then the ways to hide it. */
	.row-btns {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.h2 {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		font-weight: 400;
		line-height: 28px;
		color: var(--color-foreground);
	}
	.para {
		margin: 0;
		font-size: var(--text-label);
		line-height: 24px;
		color: var(--color-foreground-muted);
	}
</style>
