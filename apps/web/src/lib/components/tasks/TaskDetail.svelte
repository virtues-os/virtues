<script lang="ts">
	/**
	 * One task, whole, laid out as a page: on its own page (TaskView) and
	 * beside a list (the Inbox, the Projects door), the same everywhere.
	 * Its title, then its facts as a row of chips (its state, where it is
	 * filed, Due, how it repeats, the plan, Duration, Priority), then the
	 * description, written in the pages editor. Where the task came from is
	 * the description's last line. The page is one column at any width, and
	 * each chip opens its choices.
	 *
	 * The first chip is the task's state: Open, Done or Archived. Choosing
	 * Done finishes it. A right-click on the title holds the other moves:
	 * Later, Archive, Reopen, Delete. A closed task is read-only until it is
	 * reopened.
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
	import MenuItem from '$lib/components/MenuItem.svelte';
	import { homeOf, subjectIcon, subjectName } from '$lib/tasks/homes';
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

	/** The task's state as the first chip says it. A task being worked on is still open. */
	const stateOf = (t: Task): 'open' | 'done' | 'dismissed' => (t.status === 'done' || t.status === 'dismissed' ? t.status : 'open');
	const STATE_LABEL = { open: 'Open', done: 'Done', dismissed: 'Archived' } as const;
	const STATE_ICON = { open: 'mynaui:circle', done: 'mynaui:check-circle', dismissed: 'mynaui:archive' } as const;
	/** Move the task to the state chosen from its chip. */
	function setState(to: 'open' | 'done' | 'dismissed') {
		if (!task || stateOf(task) === to) return;
		if (to === 'open') void reopen();
		else if (to === 'dismissed') dismiss();
		// Finishing an open task goes the way the check did, so it sounds and repeats the same.
		else if (!isClosed(task)) void toggle();
		else void save({ status: 'done' }, "Your server couldn't change that");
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

	let statusOpen = $state(false);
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
		addOpen = false;
		void save(
			{ recur_every: recurs?.every ?? null, recur_unit: recurs?.unit ?? null },
			"Your server couldn't change how that repeats",
		);
	}

	const recurs = $derived(task ? recurrenceOf(task) : null);

	let timeOpen = $state(false);
	let priorityOpen = $state(false);

	/**
	 * What a task can say and doesn't yet is under one "Add", so the line of
	 * facts holds what the task says and stays on one line. Choosing a name
	 * there shows its choices in the same menu.
	 */
	type Addable = 'repeat' | 'plan' | 'duration' | 'priority';
	const ADD_LABEL: Record<Addable, string> = { repeat: 'Repeat', plan: 'Plan', duration: 'Duration', priority: 'Priority' };
	const ADD_ICON: Record<Addable, string> = { repeat: 'mynaui:refresh', plan: 'mynaui:calendar-check', duration: 'mynaui:clock-circle', priority: 'mynaui:flag' };
	const addable = $derived.by<Addable[]>(() => {
		if (!task) return [];
		const has: Record<Addable, boolean> = { repeat: !!recurs, plan: !!task.planned_at, duration: !!task.duration_minutes, priority: !!task.priority };
		return (Object.keys(has) as Addable[]).filter((a) => !has[a]);
	});
	let addOpen = $state(false);
	let adding = $state<Addable | null>(null);
	$effect(() => {
		if (!addOpen) adding = null;
	});
	$effect(() => {
		void taskId;
		dueOpen = false;
		plannedOpen = false;
		projectOpen = false;
		addOpen = false;
		shownAt = Date.now();
	});

	/**
	 * The moves the title's right-click holds. An open task can be set for
	 * later, which takes it out of the Inbox until then, or brought back if it
	 * already is; it can be marked done or archived. A closed one reopens.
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
			{ id: 'archive', label: 'Archive', description: 'It leaves your lists. Search still finds it.', icon: 'mynaui:archive', action: dismiss },
			remove,
		);
		contextMenu.show(at, menu);
	}

	function dismiss() {
		const id = task?.id;
		if (!id) return;
		void save({ status: 'dismissed' }, "Your server couldn't archive that", id).then((kept) => {
			if (!kept) return;
			toast('Archived', {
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
	{/if}
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="head" oncontextmenu={(e) => titleMenu(e, task)}>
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
				} else if (e.key === 'Escape') {
					// Escape puts the title back and lets go of it, so the page's keys work again.
					e.preventDefault();
					e.currentTarget.value = task.title;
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
			<!-- Its state, which stays a choice on a closed task: that is how it is reopened. -->
			<Popover bind:open={statusOpen} placement="bottom-start" offset={4}>
				{#snippet trigger({ toggle: toggleStatus })}
					<button type="button" class="fact" class:set={closed} aria-label={`State: ${STATE_LABEL[stateOf(task)]}`} onclick={toggleStatus}>
						<Icon icon={STATE_ICON[stateOf(task)]} width="14" />{STATE_LABEL[stateOf(task)]}
					</button>
				{/snippet}
				{#snippet children({ close })}
					<div class="menu" role="menu" aria-label="State">
						{#each ['open', 'done', 'dismissed'] as const as choice (choice)}
							<MenuItem
								role="menuitemradio"
								checked={stateOf(task) === choice}
								label={STATE_LABEL[choice]}
								onclick={() => { close(); setState(choice); }}
							/>
						{/each}
					</div>
				{/snippet}
			</Popover>

			<!-- Where it is filed: a project, a person or a place. A closed task only says it. -->
			{#if closed}
				{@const h = homeOf(task)}
				{#if h}<span class="fact set still"><Icon icon={subjectIcon(h.kind)} width="14" />{subjectName(h)}</span>{/if}
			{:else}
				<span class="fact-home" class:set={!!homeOf(task)}>
					<TaskHome {task} bind:open={projectOpen} onSave={(p) => save(p, "Your server couldn't move that")} showIcon label={homeOf(task) ? undefined : 'Project'} />
				</span>
			{/if}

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
			{#if recurs}
				<!-- How it repeats, beside its day: the next day is counted from this one. -->
				<Popover bind:open={recurOpen} placement="bottom-start" offset={4}>
					{#snippet trigger({ toggle: toggleRecur })}
						<button type="button" class="fact set" class:still={closed} disabled={closed} onclick={toggleRecur}>
							<Icon icon="mynaui:refresh" width="14" />{recurLabel(recurs.every, recurs.unit)}
						</button>
					{/snippet}
					{#snippet children()}{@render recurMenu()}{/snippet}
				</Popover>
			{/if}

			<!-- When you mean to do it: a time on the calendar, apart from the due
			     day. A plan after the due day is allowed and said in words. -->
			{#if closed}
				{#if task.planned_at}<span class="fact set still"><Icon icon="mynaui:calendar-check" width="14" />{plannedText(task)}</span>{/if}
			{:else if task.planned_at}
				<Popover bind:open={plannedOpen} placement="bottom-start" offset={4}>
					{#snippet trigger({ toggle: togglePlanned })}
						<button type="button" class="fact set" onclick={togglePlanned}>
							<Icon icon="mynaui:calendar-check" width="14" />{plannedText(task)}
						</button>
					{/snippet}
					{#snippet children({ close })}{@render planPicker(close)}{/snippet}
				</Popover>
			{/if}

			{#if task.duration_minutes}
				{@const minutes = task.duration_minutes}
				<!-- How long it takes. A number your server filled in reads "about", and
				     choosing one makes it yours. -->
				<Popover bind:open={timeOpen} placement="bottom-start" offset={4}>
					{#snippet trigger({ toggle: toggleTime })}
						<button type="button" class="fact set" class:still={closed} disabled={closed} onclick={toggleTime}>
							<Icon icon="mynaui:clock-circle" width="14" />{task.is_duration_estimated ? 'About ' : ''}{durationLabel(minutes)}
						</button>
					{/snippet}
					{#snippet children({ close })}{@render durationMenu(close)}{/snippet}
				</Popover>
			{/if}

			{#if task.priority}
				{@const priority = task.priority}
				<Popover bind:open={priorityOpen} placement="bottom-start" offset={4}>
					{#snippet trigger({ toggle: togglePriority })}
						<button type="button" class="fact set" class:still={closed} disabled={closed} onclick={togglePriority}>
							<Icon icon="mynaui:flag" width="14" />{priorityLabel(priority)}
						</button>
					{/snippet}
					{#snippet children({ close })}{@render priorityMenu(close)}{/snippet}
				</Popover>
			{/if}

			{#if !closed && addable.length > 0}
				<Popover bind:open={addOpen} placement="bottom-start" offset={4}>
					{#snippet trigger({ toggle: toggleAdd })}
						<button type="button" class="fact" aria-haspopup="menu" onclick={toggleAdd}><Icon icon="mynaui:plus" width="14" />Add</button>
					{/snippet}
					{#snippet children({ close })}
						{#if adding === 'repeat'}
							{@render recurMenu()}
						{:else if adding === 'plan'}
							{@render planPicker(close)}
						{:else if adding === 'duration'}
							{@render durationMenu(close)}
						{:else if adding === 'priority'}
							{@render priorityMenu(close)}
						{:else}
							<div class="menu" role="menu" aria-label="Add to this task">
								{#each addable as a (a)}
									<MenuItem icon={ADD_ICON[a]} label={ADD_LABEL[a]} onclick={() => (adding = a)} />
								{/each}
							</div>
						{/if}
					{/snippet}
				</Popover>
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

<!-- The choices for each fact, drawn under its own pill once it is set and under Add until then. -->
{#snippet planPicker(close: () => void)}
	{#if task}
		<DuePicker
			kind="planned"
			due_on={task.due_on}
			planned_at={task.planned_at}
			onPick={(patch) => {
				void save(patch, "Your server couldn't change the planned time");
				close();
			}}
		/>
	{/if}
{/snippet}

{#snippet durationMenu(close: () => void)}
	{#if task}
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
	{/if}
{/snippet}

{#snippet priorityMenu(close: () => void)}
	{#if task}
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
	{/if}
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
	}
	.head {
		display: flex;
		align-items: flex-start;
	}
	/* The project picker caps itself at its parent's width, and in a line
	   that sizes to its content the cap cuts the name short. */
	.fact-home :global(.home),
	.fact-home :global(.popover-trigger),
	.fact-home :global(.fact) {
		max-width: none;
	}
	/* Where it is filed is one of the facts, in a chip's shape. */
	.fact-home {
		display: inline-flex;
	}
	/* The same gap as the other facts between the mark and the name. */
	.fact-home :global(.fact) {
		gap: 6px;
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
	/* The facts run under the title, from its left edge. */
	.facts {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px;
		margin: 12px 0 0;
	}
	.facts :global(.popover-trigger) {
		display: inline-flex;
	}
	/* A fact with no value is its name, with no edge: the state when it is
	   open, an empty project or day, and Add. */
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
		margin: 24px 0 0;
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
