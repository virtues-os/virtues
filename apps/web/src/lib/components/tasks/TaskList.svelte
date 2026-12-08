<script lang="ts">
	/**
	 * The task list: the owner's to-dos.
	 *
	 *   To-dos    grouped Today, Tomorrow, Later this week, Later and No
	 *             date. A task whose day has passed stays under Today and is
	 *             never marked late.
	 *   Done      folded: finished tasks and ones put away.
	 *
	 * A row is a ring, the title, the icons of what else the task is about,
	 * its home, and its due day. The home's name opens the home. Pointing at
	 * a row tells the page (`onHover`), a click picks it (`onPick`: the
	 * Projects door's Tasks view shows it in its preview) or, where nothing
	 * picks, opens the task's page; Enter and a double-click open the page.
	 * A right-click finishes or reopens it, puts it away, or deletes it.
	 * Notes and history are on the task's page.
	 *
	 * One list, three places. The Projects door shows every task; a project's
	 * page shows the tasks whose home it is and the ones also about it
	 * (`projectId`); a thing's page the same for a thing (`thingId`). A new
	 * task opens the New task dialog, with that home when the list has one. A
	 * row leaves out its home's name on that home's own page. No counts and
	 * no red: the list never nags.
	 */
	import type { ProjectSummary, Task } from "$lib/api/client";
	import ProjectGlyph from "$lib/components/ProjectGlyph.svelte";
	import { tasksStore } from "$lib/stores/tasks.svelte";
	import { projectStore } from "$lib/stores/project.svelte";
	import { thingsStore } from "$lib/stores/things.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { newTaskDialog } from "$lib/stores/newTask.svelte";
	import { newProjectDialog } from "$lib/stores/newProject.svelte";
	import { dialogStore } from "$lib/stores/dialog.svelte";
	import { notesStore } from "$lib/stores/notes.svelte";
	import Icon from "$lib/components/Icon.svelte";
	import TaskCheck from "$lib/components/tasks/TaskCheck.svelte";
	import VirtuesMark from "$lib/components/projects/VirtuesMark.svelte";
	import { TextAction } from "$lib";
	import { deleteTaskWithUndo, isClosed, putAwayTask, toggleTaskDone } from "$lib/tasks/actions";
	import { contextMenu, type ContextMenuItem } from "$lib/stores/contextMenu.svelte";
	import { dueGroup, isoDay, taskDay, taskWhen, type DueGroup } from "$lib/tasks/due";
	import { homeOf, subjectIcon, subjectName, subjectUrl } from "$lib/tasks/homes";
	import { toast } from "svelte-sonner";
	import { onMount, tick } from "svelte";

	let {
		active,
		route,
		projectId = null,
		thingId = null,
		readonly = false,
		hideNew = false,
		emptyText = "Nothing here yet.",
		shownId = null,
		pinnedId = null,
		limit = null,
		stacked = false,
		groupBy = "day",
		keys = true,
		find = "",
		serif = false,
		finished = "fold",
		onPick,
		onHover,
	}: {
		active: boolean;
		/** The page's route. `?task=<id>` in it picks that task. */
		route: string;
		/** Only this project's tasks, and new ones start there. */
		projectId?: string | null;
		/** Only this thing's tasks, and new ones start there. */
		thingId?: string | null;
		/** No New task: an ended project takes no new tasks. */
		readonly?: boolean;
		/** The page has its own New task button. */
		hideNew?: boolean;
		/** What an empty list says. Null says nothing. */
		emptyText?: string | null;
		/** The task the page is showing, and the one it has kept. */
		shownId?: string | null;
		pinnedId?: string | null;
		/** Only the first this many open tasks, in one group, with no Done fold. */
		limit?: number | null;
		/** Two lines a row, the title alone on the first: for a narrow list beside a reader. */
		stacked?: boolean;
		/** To-dos under their due day, or under their home with its glyph. */
		groupBy?: "day" | "project";
		/** J, K, Enter, X and C. Off where the page has its own keys. */
		keys?: boolean;
		/** Only tasks whose title holds this text. */
		find?: string;
		/** Titles in the serif at a project page's row height, with a smaller, quieter ring: its tasks lead the same table as its files. */
		serif?: boolean;
		/**
		 * Finished tasks: behind the Done fold, listed under the open ones, or
		 * left out. A project's page leaves them out until its view options
		 * ask for them.
		 */
		finished?: "fold" | "shown" | "hidden";
		onPick?: (t: Task) => boolean | void;
		onHover?: (t: Task | null) => void;
	} = $props();

	const needle = $derived(find.trim().toLowerCase());
	/** On a project's or thing's page: the tasks it is home to, and the ones also about it. */
	function inScope(t: Task): boolean {
		if (needle && !t.title.toLowerCase().includes(needle)) return false;
		const also = (kind: "project" | "object", id: string) => (t.also_about ?? []).some((l) => l.kind === kind && l.id === id);
		if (projectId) return t.project_id === projectId || also("project", projectId);
		if (thingId) return t.object_id === thingId || also("object", thingId);
		return true;
	}

	/** Past this many to-dos, a scoped list groups them by day too. */
	const GROUP_FROM = 10;
	const POLL_MS = 30_000;

	const GROUPS: { id: DueGroup; label: string }[] = [
		{ id: "today", label: "Today" },
		{ id: "tomorrow", label: "Tomorrow" },
		{ id: "week", label: "Later this week" },
		{ id: "later", label: "Later" },
		{ id: "none", label: "No date" },
	];

	/** Plain string order: "~" stands for "no date" and sorts last. */
	function cmp(a: string, b: string): number {
		return a < b ? -1 : a > b ? 1 : 0;
	}

	let today = $state(isoDay(new Date()));

	const scoped = $derived(tasksStore.open.filter(inScope));
	const todos = $derived.by(() => {
		void today;
		return [...scoped]
			.sort(
				(a, b) =>
					cmp(taskDay(a) ?? "~", taskDay(b) ?? "~") ||
					cmp(a.planned_at ?? "", b.planned_at ?? "") ||
					a.sort_order - b.sort_order ||
					b.created_at.localeCompare(a.created_at),
			);
	});
	type TodoGroup = { id: string; label: string | null; project?: ProjectSummary; tasks: Task[] };
	const todoGroups = $derived.by<TodoGroup[]>(() => {
		if (groupBy === "project") return byHome(todos);
		const scopedList = !!projectId || !!thingId;
		if (scopedList && todos.length <= GROUP_FROM) return [{ id: "all", label: null as string | null, tasks: todos }];
		const now = new Date();
		return GROUPS.map((g) => ({
			id: g.id as string,
			label: g.label as string | null,
			tasks: todos.filter((t) => dueGroup(taskDay(t), now) === g.id),
		})).filter((g) => g.tasks.length > 0);
	});
	/** The first `limit` open tasks: what is next. */
	const firstFew = $derived(limit ? todos.slice(0, limit) : []);
	const closed = $derived(tasksStore.closed.filter(inScope));
	const isEmpty = $derived(scoped.length === 0);

	let doneOpen = $state(false);

	/** Every row on the page in reading order, for j and k. */
	const order = $derived(limit ? firstFew.map((t) => t.id) : [
		...todoGroups.flatMap((g) => g.tasks.map((t) => t.id)),
		...(doneOpen || finished === "shown" ? closed.map((t) => t.id) : []),
	]);

	const projectsById = $derived.by(() => {
		const byId = new Map<string, ProjectSummary>();
		for (const p of [...projectStore.projects, ...projectStore.archived]) byId.set(p.id, p);
		return byId;
	});

	/**
	 * The task's home for its row, left out on that home's own page. A project
	 * wears its own glyph and color, as it does in the week and the sidebar.
	 */
	function rowHome(t: Task): { url: string; icon: string; name: string; project: ProjectSummary | null } | null {
		if (projectId && t.project_id === projectId) return null;
		if (thingId && t.object_id === thingId) return null;
		// Grouped by home, the heading already names it.
		if (groupBy === "project") return null;
		const home = homeOf(t);
		if (!home) return null;
		const project = home.kind === "project" ? (projectsById.get(home.id) ?? null) : null;
		return { url: subjectUrl(home), icon: subjectIcon(home.kind), name: project?.name ?? subjectName(home), project };
	}

	/** The home's name opens the home, beside the list. */
	function openHome(url: string, name: string, e: MouseEvent) {
		e.stopPropagation();
		if (e.metaKey || e.ctrlKey) windowShellStore.openInNewTab(url, name);
		else windowShellStore.openTabFromRoute(url, { label: name, focusExisting: true });
	}

	function dayText(t: Task): string {
		if (t.status === "dismissed") return "Put away";
		if (isClosed(t)) return "";
		// On a project's page a task is dated as the rows beside it are, with no weekday.
		return taskWhen(t, new Date(), serif);
	}

	// ── loading and live refresh ────────────────────────────────────────────

	$effect(() => {
		if (active) void tasksStore.load();
	});

	$effect(() => {
		if (!active) return;
		const timer = setInterval(() => {
			if (document.visibilityState === "visible") void tasksStore.refresh();
		}, POLL_MS);
		const onVisible = () => {
			if (document.visibilityState === "visible") void tasksStore.refresh();
		};
		document.addEventListener("visibilitychange", onVisible);
		return () => {
			clearInterval(timer);
			document.removeEventListener("visibilitychange", onVisible);
		};
	});

	onMount(() => {
		if (!projectStore.loaded) void projectStore.load();
		thingsStore.ensure();
		const timer = setInterval(() => (today = isoDay(new Date())), 60_000);
		return () => clearInterval(timer);
	});

	// ── picking and opening ─────────────────────────────────────────────────

	let focused = $state<string | null>(null);

	/**
	 * To-dos under their home: each home in the order of its soonest task,
	 * then the tasks with no home. A project's heading wears its glyph.
	 */
	function byHome(list: Task[]): TodoGroup[] {
		const groups = new Map<string, TodoGroup>();
		const none: Task[] = [];
		for (const t of list) {
			const home = homeOf(t);
			if (!home) {
				none.push(t);
				continue;
			}
			const id = `${home.kind}:${home.id}`;
			let g = groups.get(id);
			if (!g) {
				const project = home.kind === "project" ? projectsById.get(home.id) : undefined;
				g = { id, label: project?.name || subjectName(home), project, tasks: [] };
				groups.set(id, g);
			}
			g.tasks.push(t);
		}
		const out = [...groups.values()];
		if (none.length) out.push({ id: "none", label: "No project", tasks: none });
		return out;
	}

	/** The one row Tab reaches: the focused one, else the chosen one, else the first. */
	const tabStop = $derived(
		focused && order.includes(focused) ? focused : pinnedId && order.includes(pinnedId) ? pinnedId : (order[0] ?? null),
	);

	function openPage(t: Task) {
		windowShellStore.openTabFromRoute(`/task/${t.id}`, { label: t.title, focusExisting: true });
	}

	/** ⌘-click (Ctrl elsewhere) opens the task's page in a new tab, as a link does. */
	function pick(t: Task, e?: MouseEvent) {
		focused = t.id;
		if (e && (e.metaKey || e.ctrlKey)) {
			windowShellStore.openInNewTab(`/task/${t.id}`, t.title);
			return;
		}
		// A page that answers false did not take the task, so it opens on its own page.
		if (!onPick || onPick(t) === false) openPage(t);
	}

	/** A row's right-click: finish or reopen it, put it away, open its page, or delete it. */
	function rowMenu(e: MouseEvent, t: Task) {
		e.preventDefault();
		focused = t.id;
		const menu: ContextMenuItem[] = [
			isClosed(t)
				? { id: "reopen", label: "Reopen", icon: "mynaui:undo", action: () => void toggleTaskDone(t) }
				: { id: "done", label: "Mark done", icon: "mynaui:check", action: () => void toggleTaskDone(t) },
		];
		if (!isClosed(t)) {
			menu.push({ id: "away", label: "Put away", description: "You won't do it. It leaves your lists.", icon: "mynaui:archive", action: () => void putAwayTask(t) });
		}
		menu.push(
			{ id: "open", label: "Open on its own", icon: "mynaui:arrow-up-right", shortcut: "↵", dividerBefore: true, action: () => openPage(t) },
			{ id: "delete", label: "Delete", icon: "mynaui:trash", variant: "destructive", dividerBefore: true, action: () => deleteTaskWithUndo(t) },
		);
		contextMenu.show({ x: e.clientX, y: e.clientY }, menu);
	}

	function newTask() {
		newTaskDialog.open({
			home: projectId ? { kind: "project", id: projectId } : thingId ? { kind: "object", id: thingId } : null,
		});
	}

	function rowEl(id: string): HTMLElement | null {
		return document.querySelector<HTMLElement>(`[data-task-id="${CSS.escape(id)}"]`);
	}

	// `?task=<id>` picks that task, once per route.
	const linkedTask = $derived(new URL(route, "http://localhost").searchParams.get("task"));
	let pickedLink: string | null = null;
	$effect(() => {
		const id = linkedTask;
		const linked = id ? tasksStore.find(id) : undefined;
		if (!id || id === pickedLink || !linked || !inScope(linked)) return;
		pickedLink = id;
		focused = id;
		onPick?.(linked);
		void tick().then(() => rowEl(id)?.scrollIntoView({ block: "nearest" }));
	});

	// ── keyboard ────────────────────────────────────────────────────────────

	function typing(target: EventTarget | null): boolean {
		const el = target as HTMLElement | null;
		return !!el && (el.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName));
	}

	function move(by: number) {
		if (order.length === 0) return;
		const at = focused ? order.indexOf(focused) : -1;
		const next = order[Math.min(order.length - 1, Math.max(0, at === -1 ? 0 : at + by))];
		focused = next;
		rowEl(next)?.focus();
		const t = tasksStore.find(next);
		if (t) onPick?.(t);
	}

	function onKeydown(e: KeyboardEvent) {
		if (!active || !keys || e.defaultPrevented || typing(e.target) || e.altKey) return;
		if (newTaskDialog.isOpen || newProjectDialog.isOpen || dialogStore.pending) return;
		// Enter and x on a focused button or link are that control's.
		if ((e.key === "Enter" || e.key === "x") && e.target instanceof Element && e.target.closest('button, a, [role="dialog"]')) return;
		const mod = e.metaKey || e.ctrlKey;
		const t = focused ? tasksStore.find(focused) : undefined;
		if (!mod && (e.key === "j" || e.key === "ArrowDown")) {
			e.preventDefault();
			move(1);
		} else if (!mod && (e.key === "k" || e.key === "ArrowUp")) {
			e.preventDefault();
			move(-1);
		} else if (e.key === "Escape" && focused) {
			// Let go of the row: the page's own Escape then lets go of its choice.
			focused = null;
			if (document.activeElement instanceof HTMLElement && document.activeElement.closest(".task-list")) {
				document.activeElement.blur();
			}
		} else if (!mod && e.key === "c" && !readonly) {
			e.preventDefault();
			newTask();
		} else if (!t) {
			return;
		} else if (e.key === "Enter") {
			e.preventDefault();
			openPage(t);
		} else if (e.key === "x" && !mod) {
			e.preventDefault();
			void toggleTaskDone(t);
		}
	}

	async function loadFinished() {
		if (tasksStore.closedLoaded) return;
		try {
			await tasksStore.loadClosed();
		} catch (e) {
			toast.error("Your server couldn't load finished tasks", {
				description: e instanceof Error ? e.message : undefined,
			});
		}
	}
	$effect(() => {
		if (finished === "shown") void loadFinished();
	});

	async function toggleDoneFold() {
		doneOpen = !doneOpen;
		if (doneOpen) await loadFinished();
	}
</script>

<svelte:window onkeydown={onKeydown} />

<div class="task-list" class:serif role="presentation" onmouseleave={() => onHover?.(null)}>
	{#if !readonly && !hideNew}
		<div class="new-row">
			<TextAction onclick={newTask}>New task</TextAction>
		</div>
	{/if}

	<!-- Until the tasks arrive, and when the server fails, an empty list
	     says so instead of "no tasks". -->
	{#if isEmpty}
		{#if tasksStore.error}
			<p class="quiet">
				Your server couldn't load your tasks. <TextAction inline onclick={() => void tasksStore.load()}>Try again</TextAction>
			</p>
		{:else if !tasksStore.loaded}
			<ul class="rows" aria-hidden="true">
				{#each [0, 1, 2] as i (i)}<li class="row placeholder"></li>{/each}
			</ul>
		{:else if emptyText}
			<p class="quiet">{emptyText}</p>
		{/if}
	{/if}

	{#if limit}
		<ul class="rows" role="listbox" aria-label="Tasks">
			{#each firstFew as t (t.id)}{@render row(t)}{/each}
		</ul>
	{:else}
	{#each todoGroups as group (group.id)}
		{#if group.label}
			<h3 class="group-label" class:home-label={!!group.project}>
				{#if group.project}<ProjectGlyph project={group.project} size={14} tinted />{/if}
				{group.label}
			</h3>
		{/if}
		<ul class="rows" role="listbox" aria-label="Tasks">
			{#each group.tasks as t (t.id)}{@render row(t)}{/each}
		</ul>
	{/each}

	{#if finished === "fold"}
		<button type="button" class="fold" aria-expanded={doneOpen} onclick={toggleDoneFold}>
			<Icon icon={doneOpen ? "mynaui:chevron-down" : "mynaui:chevron-right"} width="14" />
			Done
		</button>
		{#if doneOpen}
			{#if closed.length === 0 && tasksStore.closedLoaded}
				<p class="quiet">Finished to-dos show up here.</p>
			{/if}
			<ul class="rows" role="listbox" aria-label="Tasks">
				{#each closed as t (t.id)}{@render row(t)}{/each}
			</ul>
		{/if}
	{:else if finished === "shown"}
		<ul class="rows" role="listbox" aria-label="Finished tasks">
			{#each closed as t (t.id)}{@render row(t)}{/each}
		</ul>
	{/if}
	{/if}
</div>

{#snippet row(t: Task)}
	{@const home = rowHome(t)}
	<!-- svelte-ignore a11y_click_events_have_key_events -->
	<li
		class="row"
		role="option"
		aria-selected={t.id === pinnedId}
		class:stacked
		class:closed={isClosed(t)}
		class:shown={t.id === shownId}
		class:pinned={t.id === pinnedId}
		class:focused={t.id === focused}
		data-task-id={t.id}
		tabindex={t.id === tabStop ? 0 : -1}
		onmouseenter={() => onHover?.(t)}
		onfocus={() => (focused = t.id)}
		onclick={(e) => pick(t, e)}
		ondblclick={() => openPage(t)}
		oncontextmenu={(e) => rowMenu(e, t)}
	>
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<span class="check" onclick={(e) => e.stopPropagation()} ondblclick={(e) => e.stopPropagation()}>
			<TaskCheck
				done={isClosed(t)}
				glyph={serif}
				label={isClosed(t) ? `Reopen ${t.title}` : `Complete ${t.title}`}
				onclick={() => void toggleTaskDone(t)}
			/>
		</span>
		<span class="title-wrap">
			<span class="title">{t.title}</span>
			{#if notesStore.about(`/task/${t.id}`).length}
				<span class="noticed" role="img" aria-label="Your server noticed something"></span>
			{/if}
		</span>
		<!-- On a project's page, a task your server suggested keeps saying so. -->
		{#if serif && t.origin === 'assistant'}
			<span class="suggested"><VirtuesMark /><span class="suggested-words">Suggested by Virtues</span></span>
		{/if}
		<span class="spacer"></span>
		<span class="meta">
		<!-- A project's page lists what is in it, so a task there says only where
		     else it lives, in words; its other ties are on its own page. -->
		{#if !serif}
			{#each (t.also_about ?? []).slice(0, 3) as link (link.kind + link.id)}
				<span class="also" title={subjectName(link)}><Icon icon={subjectIcon(link.kind)} width="14" /></span>
			{/each}
		{/if}
		{#if home}
			<button
				type="button"
				class="home"
				data-tip={`Open ${home.name}`}
				onclick={(e) => openHome(home.url, home.name, e)}
				ondblclick={(e) => e.stopPropagation()}
			>
				{#if serif}
					<!-- Named in words alone, as All tasks names a project. -->
				{:else if home.project}
					<ProjectGlyph project={home.project} size={14} tinted />
				{:else}
					<Icon icon={home.icon} width="14" />
				{/if}
				<span class="home-name">{home.name}</span>
			</button>
		{/if}
		</span>
		<span class="due">{dayText(t)}</span>
	</li>
{/snippet}

<style>
	.task-list {
		display: flex;
		flex-direction: column;
	}
	.new-row {
		margin-bottom: 8px;
	}
	.quiet {
		margin: 8px 0 0;
		font-size: var(--text-label);
		line-height: 24px;
		color: var(--color-foreground-muted);
	}
	.group-label {
		margin: 16px 0 4px;
		font-size: var(--text-small);
		line-height: 16px;
		font-weight: 400;
		color: var(--color-foreground-muted);
	}
	.group-label.home-label {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.rows {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 12px;
		height: 40px;
		padding: 0 12px;
		margin: 0 -12px;
		border-radius: var(--radius-md);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.row:hover,
	.row.shown,
	.row.focused:focus {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.row.pinned {
		background: var(--active-bg);
	}
	/* Where a row will be while the tasks load. */
	.row.placeholder {
		margin: 4px 0;
		height: 32px;
		background: var(--fill-bg);
		cursor: default;
	}
	.row.placeholder:hover {
		background: var(--fill-bg);
	}
	.check {
		display: inline-flex;
		flex: none;
	}
	.title-wrap {
		display: inline-flex;
		align-items: center;
		gap: 12px;
		min-width: 0;
	}
	.title {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-label);
		color: var(--color-foreground);
	}
	/* In one line the meta's parts sit in the row's own flex. */
	.meta {
		display: contents;
	}
	/* Two lines: the check and title, the date at the end, then what else it
	   is about and its home under the title. */
	.row.stacked {
		display: grid;
		grid-template-columns: 18px minmax(0, 1fr) auto;
		grid-template-areas:
			'check title due'
			'. meta meta';
		align-items: center;
		column-gap: 12px;
		row-gap: 4px;
		height: auto;
		min-height: 52px;
		padding: 8px 12px;
	}
	.row.stacked .check {
		grid-area: check;
	}
	.row.stacked .title-wrap {
		grid-area: title;
	}
	.row.stacked .due {
		grid-area: due;
		width: auto;
	}
	.row.stacked .spacer {
		display: none;
	}
	.row.stacked .meta {
		grid-area: meta;
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}
	.row.stacked .meta:empty {
		display: none;
	}
	.row.stacked .home {
		max-width: 100%;
		height: 20px;
	}
	.row.stacked .home-name {
		font-size: var(--text-small);
	}
	.row.closed .title {
		color: var(--color-foreground-muted);
		text-decoration: line-through;
	}
	.spacer {
		flex: 1 1 auto;
	}
	.noticed {
		flex: none;
		width: 6px;
		height: 6px;
		border-radius: 50%;
		background: var(--color-primary);
	}
	.also {
		display: inline-flex;
		flex: none;
		color: var(--color-foreground-muted);
	}
	.home {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		flex: none;
		max-width: 180px;
		height: 24px;
		margin: 0 -4px;
		padding: 0 4px;
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		font: inherit;
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.home:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.home:hover .home-name {
		color: var(--color-foreground);
	}

	.home-name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-family: var(--font-serif-ui);
		font-size: var(--text-label);
		color: var(--color-foreground-muted);
	}
	.due {
		flex: none;
		width: 80px;
		text-align: right;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	.fold {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		align-self: flex-start;
		margin-top: 16px;
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.fold:hover {
		color: var(--color-foreground);
	}
	/* On a project's page: its rows' height and type, with a quieter ring. */
	.task-list.serif .row {
		height: 36px;
	}
	.task-list.serif .title {
		font-family: var(--font-body);
		font-size: var(--text-body);
		line-height: 24px;
	}
	.task-list.serif .due {
		width: auto;
		min-width: 52px;
		font-size: var(--text-small);
	}
	.task-list.serif .home-name {
		font-family: var(--font-sans);
		font-size: var(--text-caption);
	}
	.suggested {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		flex: none;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	/* In a narrow column the mark says it alone. */
	@container (max-width: 560px) {
		.suggested-words {
			display: none;
		}
	}
	.task-list.serif .check :global(button.glyph) {
		width: 12px;
		height: 12px;
		margin: 0;
		border-color: var(--color-foreground-subtle);
	}
	/* The ring sits in the 16px a row's icon takes, so titles line up. */
	.task-list.serif .check {
		display: grid;
		place-items: center;
		width: 16px;
	}
	/* The ring is small, so its tick is too, and it takes a press well outside itself. */
	.task-list.serif .check :global(button.glyph svg) {
		width: 8px;
		height: 8px;
	}
	.task-list.serif .check :global(button.glyph::after) {
		inset: -6px;
	}
	@media (prefers-reduced-motion: reduce) {
		.row {
			transition: none;
		}
	}
</style>
