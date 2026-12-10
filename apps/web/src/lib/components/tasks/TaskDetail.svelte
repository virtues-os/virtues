<script lang="ts">
	/**
	 * One task, whole, laid out as a page: on its own page (TaskView) and
	 * beside a list (the Inbox, the Projects door), the same everywhere.
	 * Where it is filed, then its check and title, then its facts as a row
	 * of chips (Due, how it repeats, the plan, Duration, Priority), then the
	 * description, written in the pages editor. Where the task came from is
	 * the description's last line. The page is one column at any width, and
	 * each chip opens its choices.
	 *
	 * The check finishes the task. A right-click on the title holds the other
	 * moves: Later, Put away, Reopen, Delete. A closed task is read-only
	 * until it is reopened.
	 */
	import type { Task, TaskPatch } from '$lib/api/client';
	import { addTaskReminder, ApiError, getTask, removeTaskReminder, updateTask } from '$lib/api/client';
	import { dayWords, plannedDay } from '$lib/tasks/due';
	import { playSound } from '$lib/utils/sounds';
	import Icon from '$lib/components/Icon.svelte';
	import PageParent from '$lib/components/tabs/PageParent.svelte';
	import type { CrumbPath } from '$lib/tabs/crumbs';
	import Markdown from '$lib/components/Markdown.svelte';
	import Popover from '$lib/floating/primitives/Popover.svelte';
	import TaskDescription from '$lib/components/tasks/TaskDescription.svelte';
	import DuePicker from '$lib/components/tasks/DuePicker.svelte';
	import { DURATION_CHOICES, durationLabel } from '$lib/tasks/duration';
	import { PRIORITY_CHOICES, priorityLabel } from '$lib/tasks/priority';
	import { remindChoices, remindLabel, remindPhrase, reminderState } from '$lib/tasks/reminders';
	import { contextMenu, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import TaskHome from '$lib/components/tasks/TaskHome.svelte';
	import TaskCheck from '$lib/components/tasks/TaskCheck.svelte';
	import MenuItem from '$lib/components/MenuItem.svelte';
	import { homeOf, subjectName } from '$lib/tasks/homes';
	import { tasksStore } from '$lib/stores/tasks.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { identityOf } from '$lib/refs/identity.svelte';
	import { deleteTaskWithUndo, isClosed, toggleTaskDone } from '$lib/tasks/actions';
	import { withSource, withoutSource } from '$lib/tasks/source';
	import { RECUR_CHOICES, recurLabel, recurrenceOf, type Recurrence } from '$lib/tasks/recur';
	import { toast } from 'svelte-sonner';
	import { untrack } from 'svelte';

	let {
		taskId,
		current = $bindable(null),
		ask = null,
		page = null,
	}: {
		taskId: string | null;
		/** Where the task sits when it is a page of its own (TaskView). Its
		 *  title is then the page's heading, which the action toolbar watches,
		 *  and the line above the title opens the path. In the Inbox's pane
		 *  the page is the Inbox, so there is none. */
		page?: CrumbPath | null;
		/**
		 * Open a property's choices, for a host whose keys set them (D for
		 * the day, T for the project). `at` makes the same ask twice count.
		 */
		ask?: { prop: 'due' | 'project'; at: number } | null;
		/** The task as shown, for a host that names its tab or path after it. */
		current?: Task | null;
	} = $props();

	// The store's copy when the list has it, so an edit here and in the list
	// stay one task; else this view's own read.
	let fetched = $state<Task | null>(null);
	const deleting = $derived(!!taskId && tasksStore.isDeleting(taskId));
	const task = $derived(deleting ? null : ((taskId ? tasksStore.find(taskId) : undefined) ?? (fetched?.id === taskId ? fetched : null)));
	// A task that was on show and then left the store (deleted elsewhere, or a
	// refresh that no longer lists it) is read again, which shows it or says
	// it is gone.
	let wasShown = false;
	$effect(() => {
		if (task) wasShown = true;
		// Only the task already on show: a switch to another task is the
		// taskId effect's load. A task waiting to be deleted is still on your
		// server, so it is read again only once the delete is sent.
		else if (wasShown && taskId && taskId === loadedId && !deleting) {
			wasShown = false;
			void load(taskId);
		}
	});

	$effect(() => {
		current = task;
	});
	let error = $state<string | null>(null);

	/**
	 * Read the task when the list does not have it. Beside a list the task
	 * changes as you move down it, so a late answer for the last one is
	 * dropped.
	 */
	let loadedId: string | null = null;
	async function load(id: string) {
		error = null;
		loadedId = id;
		try {
			if (!untrack(() => tasksStore.find(id))) {
				const read = await getTask(id);
				if (id !== taskId) return;
				fetched = read;
			}
		} catch (e) {
			if (id !== taskId) return;
			console.error('[TaskDetail] Failed to load task:', e);
			error =
				e instanceof ApiError && e.status === 404
					? "This task isn't here. It may have been deleted."
					: "Your server couldn't open this task. Check that it's running, then try again.";
			return;
		}
	}

	$effect(() => {
		if (taskId) void load(taskId);
	});

	// The project's name and color, for the path and the home.
	$effect(() => {
		untrack(() => {
			if (!projectStore.loaded) void projectStore.load();
		});
	});

	/**
	 * Save a change to a task, the one shown unless `id` names another. An
	 * answer that comes back after the view moved to another task is not put
	 * on show.
	 */
	async function save(patch: TaskPatch, failure = "Your server couldn't change that", id = task?.id): Promise<boolean> {
		if (!id) return false;
		try {
			if (tasksStore.find(id)) await tasksStore.update(id, patch);
			else {
				const saved = await updateTask(id, patch);
				if (fetched?.id === id) fetched = saved;
			}
		} catch (e) {
			toast.error(failure, { description: e instanceof Error ? e.message : undefined });
			return false;
		}
		return true;
	}

	/**
	 * Set the task for later, at `when`. It leaves the Inbox until then. A
	 * task has one such time: the new one is saved first, then any other
	 * time still to come is taken off.
	 */
	async function remind(when: Date, others: string[]) {
		if (!task) return;
		const id = task.id;
		try {
			if (tasksStore.find(id)) await tasksStore.remind(id, when);
			else {
				const saved = await addTaskReminder(id, when.toISOString());
				if (fetched?.id === id) fetched = saved;
			}
			toast(`Back ${remindPhrase(when, new Date())}`);
		} catch (e) {
			toast.error("Your server couldn't move that task to later", { description: e instanceof Error ? e.message : undefined });
			return;
		}
		await unremind(others);
	}

	/** Take times off the task. With every time still to come gone, it is back in the Inbox. */
	async function unremind(reminderIds: string[]) {
		if (!task) return;
		const id = task.id;
		try {
			for (const reminderId of reminderIds) {
				if (tasksStore.find(id)) await tasksStore.unremind(id, reminderId);
				else {
					const saved = await removeTaskReminder(id, reminderId);
					if (fetched?.id === id) fetched = saved;
				}
			}
		} catch (e) {
			toast.error("Your server couldn't bring that task back", { description: e instanceof Error ? e.message : undefined });
		}
	}

	async function toggle() {
		if (!task) return;
		if (tasksStore.find(task.id)) await toggleTaskDone(task);
		else {
			const finishing = !isClosed(task);
			if ((await save({ status: finishing ? 'done' : 'open' })) && finishing) playSound('task-done');
		}
	}

	/** Open a closed task again. */
	function reopen() {
		if (!task) return;
		return save({ status: 'open' }, "Your server couldn't reopen that");
	}

	/** Rename the task. An emptied title is not saved, and the field shows the name again. */
	function saveTitle(field: HTMLTextAreaElement) {
		if (!task) return;
		const title = field.value.trim();
		if (!title) field.value = task.title;
		else if (title !== task.title) {
			const before = task.title;
			void save({ title }, "Your server couldn't rename that task").then((kept) => {
				if (!kept) field.value = before;
			});
		}
	}

	/**
	 * Save a description. It names its task, because the editor saves as it
	 * closes, and by then this view may show the next task.
	 */
	async function saveDescription(id: string, markdown: string): Promise<boolean> {
		const of = tasksStore.find(id) ?? (fetched?.id === id ? fetched : null);
		const notes = withoutSource(markdown, of?.source_url ?? null).trim() || null;
		try {
			if (tasksStore.find(id)) await tasksStore.update(id, { notes });
			else {
				const saved = await updateTask(id, { notes });
				if (fetched?.id === id) fetched = saved;
			}
		} catch (e) {
			toast.error("Your server couldn't save that description", { description: e instanceof Error ? e.message : undefined });
			return false;
		}
		return true;
	}

	/** The description as the editor shows it: what you wrote, then where the task came from (lib/tasks/source.ts). */
	const described = $derived(task ? withSource(task.notes, task.source_url, task.source_url ? sourceName(task.source_url) : null) : '');

	/** The source's name, or null while it has none: an unnamed source reads "Where this came from", never its route. */
	function sourceName(url: string): string | null {
		const title = identityOf(url)?.title?.trim();
		return title && title !== url ? title : null;
	}

	let dueOpen = $state(false);
	let plannedOpen = $state(false);
	/** "Planned Tuesday 3:00 PM", with "after it's due" when the plan falls past the due day. */
	function plannedText(t: Task): string {
		if (!t.planned_at) return '';
		const day = plannedDay(t.planned_at);
		const label = `Planned ${dayWords(day, t.planned_at)}`;
		return t.due_on && day > t.due_on ? `${label}, after it's due` : label;
	}
	let projectOpen = $state(false);
	/**
	 * An ask opens a picker once, for the task on show when it was made. One
	 * made before this task was shown is old, so moving to a task never opens
	 * a picker by itself.
	 */
	let shownAt = Date.now();
	$effect(() => {
		const a = ask;
		const t = untrack(() => task);
		if (!a || a.at < untrack(() => shownAt) || !t || isClosed(t)) return;
		if (a.prop === 'due') dueOpen = true;
		else if (a.prop === 'project') projectOpen = true;
	});
	let recurOpen = $state(false);

	function saveRecurrence(recurs: Recurrence | null) {
		recurOpen = false;
		void save(
			{ recur_every: recurs?.every ?? null, recur_unit: recurs?.unit ?? null },
			"Your server couldn't change how that repeats",
		);
	}

	const recurs = $derived(task ? recurrenceOf(task) : null);

	let timeOpen = $state(false);
	let priorityOpen = $state(false);
	$effect(() => {
		void taskId;
		dueOpen = false;
		plannedOpen = false;
		projectOpen = false;
		shownAt = Date.now();
	});

	/**
	 * The moves the title's right-click holds. An open task can be set for
	 * later, which takes it out of the Inbox until then, or brought back if it
	 * already is; it can be marked done or put away. A closed one reopens.
	 * Either can be deleted.
	 */
	function titleMenu(e: MouseEvent, t: Task) {
		e.preventDefault();
		const at = { x: e.clientX, y: e.clientY };
		const remove: ContextMenuItem = { id: 'delete', label: 'Delete', icon: 'mynaui:trash', variant: 'destructive', dividerBefore: true, action: () => deleteTaskWithUndo(t) };
		if (isClosed(t)) return contextMenu.show(at, [{ id: 'reopen', label: 'Reopen', icon: 'mynaui:undo', action: () => void reopen() }, remove]);
		const now = new Date();
		const upcoming = reminderState(t, now).upcoming;
		const others = upcoming.map((r) => r.id);
		const times: ContextMenuItem[] = remindChoices(now).map((c) => ({ id: `later:${c.name}`, label: c.name, shortcut: c.at, action: () => void remind(c.when, others) }));
		const menu: ContextMenuItem[] = [{ id: 'later', label: upcoming.length ? 'Change when it comes back' : 'Later', icon: 'mynaui:clock-circle', submenu: times }];
		if (upcoming.length) {
			menu.push({
				id: 'back',
				label: 'Bring it back now',
				description: `Set for ${remindLabel(new Date(upcoming[0].remind_at), now)}.`,
				icon: 'mynaui:inbox',
				action: () => void unremind(others),
			});
		}
		menu.push(
			{ id: 'done', label: 'Mark done', icon: 'mynaui:check', dividerBefore: true, action: () => void toggle() },
			{ id: 'away', label: 'Put away', description: "You won't do it. It leaves your lists.", icon: 'mynaui:archive', action: dismiss },
			remove,
		);
		contextMenu.show(at, menu);
	}

	function dismiss() {
		const id = task?.id;
		if (!id) return;
		void save({ status: 'dismissed' }, "Your server couldn't put that away", id).then((kept) => {
			if (!kept) return;
			toast('Put away', {
				action: { label: 'Undo', onClick: () => void save({ status: 'open' }, "Your server couldn't bring that back", id) },
			});
		});
	}
</script>

{#if error}
	<div class="state">{error}</div>
{:else if deleting}
	<div class="state">You deleted this task.</div>
{:else if !task}
	<div class="state"><Icon icon="mynaui:spinner" width="18" class="spin" /> Loading…</div>
{:else}
	{@render asPage(task)}
{/if}

{#snippet titleRow(task: Task)}
	{#if page}
		<PageParent path={page} />
	{:else}
		<!-- Beside a list, where the task is filed stands above its title. It
		     opens the choice of a project, a person or a place; a closed task
		     only says it. On its own page that line is the path, and the
		     choice is one of the facts. -->
		<div class="where">
			{#if isClosed(task)}
				{#if homeOf(task)}<span class="filed">{subjectName(homeOf(task)!)}</span>{/if}
			{:else}
				<TaskHome {task} bind:open={projectOpen} onSave={(p) => save(p, "Your server couldn't move that")} showIcon />
			{/if}
		</div>
	{/if}
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="head" oncontextmenu={(e) => titleMenu(e, task)}>
		<span class="head-check">
			<TaskCheck done={isClosed(task)} label={isClosed(task) ? `Reopen ${task.title}` : `Complete ${task.title}`} onclick={() => void toggle()} />
		</span>
	{#key task.id}
		<textarea
			class="title"
			class:closed={isClosed(task)}
			data-page-heading={page ? true : undefined}
			value={task.title}
			rows="1"
			aria-label="Title"
			readonly={isClosed(task)}
			onblur={(e) => saveTitle(e.currentTarget)}
			onkeydown={(e) => {
				if (e.key === 'Enter') {
					e.preventDefault();
					e.currentTarget.blur();
				}
			}}
		></textarea>
	{/key}
	</div>
{/snippet}

{#snippet asPage(task: Task)}
	{@const closed = isClosed(task)}
	<article class="as-page" aria-label={task.title}>
		{@render titleRow(task)}

		<!-- The task's facts, a chip each. One that is set has an edge and
		     says its value; one that is not is its name alone, quieter. Each
		     opens its choices. -->
		<div class="facts">
			<!-- A day gone by shows as its date. A count of days since reads as
			     an alarm. -->
			{#if closed}
				{#if task.due_on}<span class="fact set still"><Icon icon="mynaui:calendar" width="14" />Due {dayWords(task.due_on, null)}</span>{/if}
			{:else}
				<Popover bind:open={dueOpen} placement="bottom-start" offset={4}>
					{#snippet trigger({ toggle: toggleDue })}
						<button type="button" class="fact" class:set={!!task.due_on} onclick={toggleDue}>
							<Icon icon="mynaui:calendar" width="14" />{task.due_on ? `Due ${dayWords(task.due_on, null)}` : 'Due'}
						</button>
					{/snippet}
					{#snippet children({ close })}
						<DuePicker
							due_on={task.due_on}
							planned_at={task.planned_at}
							onPick={(patch) => {
								void save(patch, "Your server couldn't change that date");
								close();
							}}
						/>
					{/snippet}
				</Popover>
			{/if}
			{#if recurs || !closed}
				<!-- How it repeats, beside its day: the next day is counted from this one. -->
				<Popover bind:open={recurOpen} placement="bottom-start" offset={4}>
					{#snippet trigger({ toggle: toggleRecur })}
						<button type="button" class="fact" class:set={!!recurs} class:still={closed} disabled={closed} onclick={toggleRecur}>
							<Icon icon="mynaui:refresh" width="14" />{recurs ? recurLabel(recurs.every, recurs.unit) : 'Repeat'}
						</button>
					{/snippet}
					{#snippet children()}{@render recurMenu()}{/snippet}
				</Popover>
			{/if}

			<!-- When you mean to do it: a time on the calendar, apart from the due
			     day. A plan after the due day is allowed and said in words. -->
			{#if closed}
				{#if task.planned_at}<span class="fact set still"><Icon icon="mynaui:calendar-check" width="14" />{plannedText(task)}</span>{/if}
			{:else}
				<Popover bind:open={plannedOpen} placement="bottom-start" offset={4}>
					{#snippet trigger({ toggle: togglePlanned })}
						<button type="button" class="fact" class:set={!!task.planned_at} onclick={togglePlanned}>
							<Icon icon="mynaui:calendar-check" width="14" />{task.planned_at ? plannedText(task) : 'Plan'}
						</button>
					{/snippet}
					{#snippet children({ close })}
						<DuePicker
							kind="planned"
							due_on={task.due_on}
							planned_at={task.planned_at}
							onPick={(patch) => {
								void save(patch, "Your server couldn't change the planned time");
								close();
							}}
						/>
					{/snippet}
				</Popover>
			{/if}

			{#if !closed || task.duration_minutes}
				<!-- How long it takes. A number your server filled in reads "about", and
				     choosing one makes it yours. -->
				<Popover bind:open={timeOpen} placement="bottom-start" offset={4}>
					{#snippet trigger({ toggle: toggleTime })}
						<button type="button" class="fact" class:set={!!task.duration_minutes} class:still={closed} disabled={closed} onclick={toggleTime}>
							<Icon icon="mynaui:clock-circle" width="14" />{task.duration_minutes ? `${task.is_duration_estimated ? 'About ' : ''}${durationLabel(task.duration_minutes)}` : 'Duration'}
						</button>
					{/snippet}
					{#snippet children({ close })}
						<div class="menu" role="menu" aria-label="How long it takes">
							{#each DURATION_CHOICES as minutes (minutes)}
								<MenuItem
									role="menuitemradio"
									checked={task.duration_minutes === minutes && !task.is_duration_estimated}
									label={durationLabel(minutes)}
									onclick={() => { close(); void save({ duration_minutes: minutes }, "Your server couldn't change that time"); }}
								/>
							{/each}
							{#if task.duration_minutes}
								<MenuItem label="No duration" onclick={() => { close(); void save({ duration_minutes: null }, "Your server couldn't change that time"); }} />
							{/if}
						</div>
					{/snippet}
				</Popover>
			{/if}

			{#if !closed || task.priority}
				<Popover bind:open={priorityOpen} placement="bottom-start" offset={4}>
					{#snippet trigger({ toggle: togglePriority })}
						<button type="button" class="fact" class:set={!!task.priority} class:still={closed} disabled={closed} onclick={togglePriority}>
							<Icon icon="mynaui:flag" width="14" />{task.priority ? priorityLabel(task.priority) : 'Priority'}
						</button>
					{/snippet}
					{#snippet children({ close })}
						<div class="menu" role="menu" aria-label="Priority">
							{#each PRIORITY_CHOICES as choice (choice)}
								<MenuItem
									role="menuitemradio"
									checked={task.priority === choice}
									label={priorityLabel(choice)}
									onclick={() => { close(); void save({ priority: choice }, "Your server couldn't change the priority"); }}
								/>
							{/each}
							{#if task.priority}
								<MenuItem label="No priority" onclick={() => { close(); void save({ priority: null }, "Your server couldn't change the priority"); }} />
							{/if}
						</div>
					{/snippet}
				</Popover>
			{/if}

			{#if page && !closed}
				<span class="fact-home" class:set={!!homeOf(task)}>
					<TaskHome {task} bind:open={projectOpen} onSave={(p) => save(p, "Your server couldn't move that")} showIcon label={homeOf(task) ? undefined : 'Project'} />
				</span>
			{/if}
		</div>

		<!-- The task's body: what you wrote, then where it came from. -->
		<div class="page-body">
			{#if closed}
				{#if described}<Markdown content={described} />{/if}
			{:else}
				{#key task.id}
					<TaskDescription taskId={task.id} value={described} written={(markdown) => withoutSource(markdown, task.source_url)} onSave={saveDescription} />
				{/key}
			{/if}
		</div>
	</article>
{/snippet}

{#snippet recurMenu()}
	<div class="menu" role="menu" aria-label="How often this task repeats">
		<MenuItem role="menuitemradio" checked={!recurs} label="Does not repeat" onclick={() => saveRecurrence(null)} />
		{#each RECUR_CHOICES as choice (choice.every + choice.unit)}
			<MenuItem
				role="menuitemradio"
				checked={recurs?.every === choice.every && recurs?.unit === choice.unit}
				label={recurLabel(choice.every, choice.unit)}
				onclick={() => saveRecurrence(choice)}
			/>
		{/each}
		<p class="menu-note">Counted from the day you finish it.</p>
	</div>
{/snippet}

<style>
	/* Beside a list, the task reads as a page: one column at a reading
	   measure, the title, its properties, then the body. */
	/* A task's own tab sets `--task-page-width` (the medium width, as a
	   project's page has); beside the Inbox's list it keeps the reading measure. */
	.as-page {
		display: flex;
		flex-direction: column;
		max-width: var(--task-page-width, 720px);
		margin: 0 auto;
		padding: 40px 48px 64px;
		box-sizing: border-box;
		/* The check's width and the gap after it: where the title starts. */
		--title-inset: 30px;
	}
	/* A narrow page gives the facts and the description its whole width. */
	@media (max-width: 640px) {
		.as-page {
			--title-inset: 0px;
		}
	}
	/* The title, with the check that finishes the task before it. */
	.head {
		display: flex;
		align-items: flex-start;
		gap: 12px;
	}
	.head-check {
		display: inline-flex;
		align-items: center;
		height: 44px;
	}
	/* Where it is filed: one quiet line over the title, on the check's edge. */
	.where {
		display: flex;
		align-items: center;
		min-height: 24px;
		margin-bottom: 8px;
	}
	.filed {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	/* The project picker caps itself at its parent's width, and in a line
	   that sizes to its content the cap cuts the name short. */
	.where :global(.home),
	.where :global(.popover-trigger),
	.where :global(.fact),
	.fact-home :global(.home),
	.fact-home :global(.popover-trigger),
	.fact-home :global(.fact) {
		max-width: none;
	}
	/* On its own page the project is one of the facts, in a chip's shape. */
	.fact-home {
		display: inline-flex;
	}
	.fact-home :global(.fact) {
		height: 28px;
		box-sizing: border-box;
		margin: 0;
		padding: 0 10px;
		border: 1px solid transparent;
		border-radius: var(--radius-full);
		color: var(--color-foreground-subtle);
	}
	.fact-home.set :global(.fact) {
		border-color: var(--color-border);
		color: var(--color-foreground);
	}
	/* The facts run under the title, from the title's left edge. */
	.facts {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px;
		margin: 12px 0 0 var(--title-inset);
	}
	.facts :global(.popover-trigger) {
		display: inline-flex;
	}
	/* A fact with no value is its name, with no edge. */
	.fact {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: 28px;
		box-sizing: border-box;
		padding: 0 10px;
		border: 1px solid transparent;
		border-radius: var(--radius-full);
		background: none;
		font: inherit;
		font-size: var(--text-small);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
		color: var(--color-foreground-subtle);
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}
	.fact.set {
		border-color: var(--color-border);
		color: var(--color-foreground);
	}
	.fact.set :global(svg) {
		color: var(--color-foreground-muted);
	}
	.fact:hover:not(.still) {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	.fact:active:not(.still) {
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press);
	}
	/* A fact the task can't change now. */
	.fact.still {
		cursor: default;
	}
	/* The description, under the facts and on the same edge. */
	.page-body {
		display: flex;
		flex-direction: column;
		gap: 20px;
		margin: 24px 0 0 var(--title-inset);
		font-size: var(--text-body);
		line-height: 24px;
	}
	.state {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 48px 32px;
		color: var(--color-foreground-muted);
	}
	.title {
		width: 100%;
		padding: 0;
		border: 0;
		background: transparent;
		resize: none;
		overflow: hidden;
		outline: none;
		field-sizing: content;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-title);
		line-height: 44px;
		color: var(--color-foreground);
	}
	.title {
		transition: color var(--motion-state) var(--ease-premium);
	}
	.title.closed {
		color: var(--color-foreground-muted);
		text-decoration: line-through;
		text-decoration-thickness: 1px;
	}
	.menu {
		display: flex;
		flex-direction: column;
		min-width: 12rem;
		padding: 4px;
	}
	.menu-note {
		margin: 0;
		padding: 8px 8px 4px;
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
	}
	@media (prefers-reduced-motion: reduce) {
		.fact,
		.title {
			transition: none;
		}
	}
</style>
