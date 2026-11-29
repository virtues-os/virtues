<script lang="ts">
	/**
	 * One task, whole, laid out as a page: on its own page (TaskView) and
	 * beside a list (the Inbox, the Threads door), the same everywhere. Its
	 * check and title, its properties, a row each (Status, Due with how it
	 * repeats, Duration, Reminder, Thread, Links), and the body: the
	 * description, written in the pages editor. The properties are always under the title and above the
	 * description, at any width: the page is one column. Each property's
	 * value opens its choices.
	 * The check finishes the task, and Status holds the other moves. Its
	 * history from
	 * `app_task_events` is last and closed until you open it, since a task
	 * that is worked on gathers many lines. To answer the assistant, write in
	 * the description and send it back: it reads the task again. A closed
	 * task is read-only until it is reopened.
	 */
	import type { Task, TaskEvent, TaskPatch } from '$lib/api/client';
	import { addTaskReminder, ApiError, getTask, listTaskEvents, removeTaskReminder, updateTask } from '$lib/api/client';
	import { stateWord } from '$lib/tasks/standing';
	import { dueLabel, plannedDay } from '$lib/tasks/due';
	import TextAction from '$lib/components/TextAction.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import Markdown from '$lib/components/Markdown.svelte';
	import Popover from '$lib/floating/primitives/Popover.svelte';
	import TaskDescription from '$lib/components/tasks/TaskDescription.svelte';
	import DuePicker from '$lib/components/tasks/DuePicker.svelte';
	import { DURATION_CHOICES, durationLabel } from '$lib/tasks/duration';
	import RemindChoices from '$lib/components/tasks/RemindChoices.svelte';
	import { remindLabel, remindPhrase, reminderState } from '$lib/tasks/reminders';
	import { slide } from '$lib/utils/transitions';
	import TaskHome from '$lib/components/tasks/TaskHome.svelte';
	import TaskCheck from '$lib/components/tasks/TaskCheck.svelte';
	import TaskAlsoAbout from '$lib/components/tasks/TaskAlsoAbout.svelte';
	import TaskActions from '$lib/components/tasks/TaskActions.svelte';
	import MenuItem from '$lib/components/MenuItem.svelte';
	import { homeOf, subjectName } from '$lib/tasks/homes';
	import TaskSource from '$lib/components/tasks/TaskSource.svelte';
	import NoteBox from '$lib/components/threads/NoteBox.svelte';
	import { notesStore } from '$lib/stores/notes.svelte';
	import { tasksStore } from '$lib/stores/tasks.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { identityOf } from '$lib/refs/identity.svelte';
	import { isClosed, toggleTaskDone } from '$lib/tasks/actions';
	import { RECUR_CHOICES, recurLabel, recurrenceOf, type Recurrence } from '$lib/tasks/recur';
	import { isRepeating, isRequest } from '$lib/tasks/requests';
	import { eventLine, eventTime } from '$lib/tasks/history';
	import { toast } from 'svelte-sonner';
	import { untrack } from 'svelte';

	let {
		taskId,
		current = $bindable(null),
		ask = null,
	}: {
		taskId: string | null;
		/**
		 * Open a property's choices, for a host whose keys set them (D for
		 * the day, T for the thread). `at` makes the same ask twice count.
		 */
		ask?: { prop: 'due' | 'thread'; at: number } | null;
		/** The task as shown, for a host that names its tab or path after it. */
		current?: Task | null;
	} = $props();

	// The store's copy when the list has it, so an edit here and in the list
	// stay one task; else this view's own read.
	let fetched = $state<Task | null>(null);
	const task = $derived((taskId ? tasksStore.find(taskId) : undefined) ?? (fetched?.id === taskId ? fetched : null));
	// A task that was on show and then left the store (deleted elsewhere, or a
	// refresh that no longer lists it) is read again, which shows it or says
	// it is gone.
	let wasShown = false;
	$effect(() => {
		if (task) wasShown = true;
		// Only the task already on show: a switch to another task is the
		// taskId effect's load.
		else if (wasShown && taskId && taskId === loadedId) {
			wasShown = false;
			void load(taskId);
		}
	});

	// Showing a task that repeats is opening it: its new result stops waiting.
	$effect(() => {
		if (task) void tasksStore.seen(task);
	});
	$effect(() => {
		current = task;
	});
	let error = $state<string | null>(null);
	let history = $state<TaskEvent[]>([]);

	let historyFailed = $state(false);

	/**
	 * The task, then its history. A failed history leaves the task on show
	 * and says so where the history goes. Beside a list the task changes as
	 * you move down it, so a late answer for the last one is dropped.
	 */
	let loadedId: string | null = null;
	async function load(id: string) {
		error = null;
		// The same task again (after an edit) keeps its activity on show while it reloads.
		if (id !== loadedId) {
			history = [];
			historyFailed = false;
			loadedId = id;
		}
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
		await reloadHistory(id);
	}

	async function reloadHistory(id = task?.id) {
		if (!id) return;
		try {
			const events = await listTaskEvents(id);
			if (id !== taskId) return;
			history = events;
			historyFailed = false;
		} catch (e) {
			if (id !== taskId) return;
			console.error('[TaskDetail] history failed:', e);
			historyFailed = true;
		}
	}

	$effect(() => {
		if (taskId) void load(taskId);
	});

	$effect(() => {
		notesStore.start();
		// The thread's name and color, for the path and the home.
		untrack(() => {
			if (!projectStore.loaded) void projectStore.load();
		});
		return () => notesStore.stop();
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
		// The change is made; a history that fails to reload says so in its own place.
		if (id === taskId) await reloadHistory(id);
		return true;
	}

	/** Remind you of the task at `when`. It leaves the Inbox until then. */
	async function remind(when: Date) {
		if (!task) return;
		const id = task.id;
		try {
			if (tasksStore.find(id)) await tasksStore.remind(id, when);
			else {
				const saved = await addTaskReminder(id, when.toISOString());
				if (fetched?.id === id) fetched = saved;
			}
			toast(`You'll see it again ${remindPhrase(when, new Date())}`);
		} catch (e) {
			toast.error("Your server couldn't save that reminder", { description: e instanceof Error ? e.message : undefined });
		}
	}

	async function unremind(reminderId: string) {
		if (!task) return;
		const id = task.id;
		try {
			if (tasksStore.find(id)) await tasksStore.unremind(id, reminderId);
			else {
				const saved = await removeTaskReminder(id, reminderId);
				if (fetched?.id === id) fetched = saved;
			}
		} catch (e) {
			toast.error("Your server couldn't remove that reminder", { description: e instanceof Error ? e.message : undefined });
		}
	}

	async function toggle() {
		if (!task) return;
		if (isClosed(task) && task.assignee === 'assistant') {
			await reopen();
			return;
		}
		if (tasksStore.find(task.id)) {
			await toggleTaskDone(task);
			await reloadHistory();
		} else await save({ status: isClosed(task) ? 'open' : 'done' });
	}

	/**
	 * Open a closed task again. A request the assistant held comes back as
	 * yours, so reopening it never starts a new run.
	 */
	function reopen() {
		if (!task) return;
		const patch: TaskPatch = task.assignee === 'assistant' ? { status: 'open', assignee: 'owner' } : { status: 'open' };
		return save(patch, "Your server couldn't reopen that");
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
		const notes = markdown.trim() || null;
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
		if (id === taskId) await reloadHistory(id);
		return true;
	}

	const notes = $derived(task ? notesStore.about(`/task/${task.id}`).slice(0, 2) : []);

	let dueOpen = $state(false);
	let plannedOpen = $state(false);
	/** "Tuesday 3:00 PM", with "after it's due" when the plan falls past the due day. */
	function plannedText(t: Task): string {
		if (!t.planned_at) return 'Not planned';
		const day = plannedDay(t.planned_at);
		const label = dueLabel(day, t.planned_at);
		return t.due_on && day > t.due_on ? `${label}, after it's due` : label;
	}
	let threadOpen = $state(false);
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
		if (a.prop === 'due' && !isRepeating(t)) dueOpen = true;
		else if (a.prop === 'thread') threadOpen = true;
	});
	let recurOpen = $state(false);

	function saveRecurrence(recurs: Recurrence | null) {
		recurOpen = false;
		void save(
			{ recur_every: recurs?.every ?? null, recur_unit: recurs?.unit ?? null },
			"Your server couldn't change how that repeats",
		);
	}

	const sourceTitle = $derived(task?.source_url ? identityOf(task.source_url)?.title : undefined);
	const recurs = $derived(task ? recurrenceOf(task) : null);

	// ── beside a list ──────────────────────────────────────────────────────

	let statusOpen = $state(false);
	let timeOpen = $state(false);
	let remindOpen = $state(false);
	/** The history is closed until you open it. */
	let historyOpen = $state(false);
	$effect(() => {
		void taskId;
		historyOpen = false;
		dueOpen = false;
		plannedOpen = false;
		threadOpen = false;
		shownAt = Date.now();
	});

	/** Where the task stands, as its Status row says it. */
	function standing(t: Task): string {
		if (t.status === 'ready' && t.assignee === 'assistant' && !isRepeating(t)) return 'Ready for you';
		const word = stateWord(t);
		return word ? word.charAt(0).toUpperCase() + word.slice(1) : 'Open';
	}

	type Move = { label: string; description?: string; icon?: string; run: () => void };

	/** What the Status row offers, by where the task stands. */
	function statusMoves(t: Task): Move[] {
		if (isClosed(t)) {
			const yours = t.assignee === 'assistant' ? 'It becomes yours to do.' : undefined;
			return [{ label: 'Reopen', description: yours, run: () => void reopen() }];
		}
		if (isRepeating(t)) return [];
		const putAway: Move = { label: 'Put away', description: "You won't do it. It leaves your lists.", run: dismiss };
		if (t.assignee !== 'assistant') return [{ label: 'Mark done', description: 'You finished it.', run: () => void toggle() }, putAway];
		const takeBack: Move = { label: 'Take it back', description: 'It becomes yours to do.', run: () => void save({ assignee: 'owner' }, "Your server couldn't take that back") };
		// The page shows no result while giving tasks to the assistant is not
		// offered, so a ready request is not accepted or sent back from here.
		return [takeBack, putAway];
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
{:else if !task}
	<div class="state"><Icon icon="mynaui:spinner" width="18" class="spin" /> Loading…</div>
{:else}
	{@render asPage(task)}
{/if}

{#snippet titleRow(task: Task)}
	<div class="head">
	{#if !isRepeating(task) && (task.assignee !== 'assistant' || isClosed(task))}
		<span class="head-check">
			<TaskCheck done={isClosed(task)} label={isClosed(task) ? `Reopen ${task.title}` : `Complete ${task.title}`} onclick={() => void toggle()} />
		</span>
	{/if}
	{#key task.id}
		<textarea
			class="title"
			class:closed={isClosed(task)}
			value={task.title}
			rows="1"
			aria-label="Title"
			readonly={isClosed(task) || isRepeating(task)}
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

{#snippet historyList()}
	{#if historyFailed}
		<p class="quiet">
			Your server couldn't load its activity. <TextAction inline onclick={() => reloadHistory()}>Try again</TextAction>
		</p>
	{:else if history.length > 0}
		<ol class="history">
			{#each history as e (e.id)}
				{#if e.kind === 'note' && e.author === 'owner'}
					<li class="own">
						<span class="dot" aria-hidden="true"></span>
						<span class="line">You wrote</span>
						<span class="when">{eventTime(e)}</span>
						<p class="own-text">{String(e.body.text ?? '')}</p>
					</li>
				{:else}
					<li>
						<span class="dot" aria-hidden="true"></span>
						<span class="line">{eventLine(e, sourceTitle)}</span>
						<span class="when">{eventTime(e)}</span>
					</li>
				{/if}
			{/each}
		</ol>
	{/if}
{/snippet}

{#snippet asPage(task: Task)}
	{@const closed = isClosed(task)}
	{@const asked = isRequest(task)}
	{@const repeating = isRepeating(task)}
	{@const home = homeOf(task)}
	{@const moves = statusMoves(task)}
	{@const upcoming = reminderState(task, new Date()).upcoming}
	<article class="as-page" aria-label={task.title}>
		{@render titleRow(task)}

		<!-- The task's properties, a row each. A value that can change opens
		     its choices. -->
		<dl class="props">
			<dt>Status</dt>
			<dd>
				{#if moves.length > 0}
					<Popover bind:open={statusOpen} placement="bottom-start" offset={4}>
						{#snippet trigger({ toggle: toggleStatus })}
							<button type="button" class="val" onclick={toggleStatus}>
								{#if standing(task) === 'Ready for you'}<span class="ready" aria-hidden="true"></span>{/if}{standing(task)}
							</button>
						{/snippet}
						{#snippet children({ close })}
							<div class="menu" role="menu" aria-label="Where this task stands">
								{#each moves as m (m.label)}
									<MenuItem label={m.label} description={m.description} onclick={() => { close(); m.run(); }} />
								{/each}
							</div>
						{/snippet}
					</Popover>
				{:else}
					<span class="plain">{standing(task)}</span>
				{/if}
			</dd>

			{#if !repeating}
				<!-- A day gone by shows as its date. A count of days since reads as
				     an alarm. -->
				<dt>Due</dt>
				<dd>
					{#if closed}
						<span class="plain">{task.due_on ? dueLabel(task.due_on, null) : 'No date'}</span>
					{:else}
						<Popover bind:open={dueOpen} placement="bottom-start" offset={4}>
							{#snippet trigger({ toggle: toggleDue })}
								<button type="button" class="val" class:unset={!task.due_on} onclick={toggleDue}>{task.due_on ? dueLabel(task.due_on, null) : 'No date'}</button>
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
					{#if !asked && (recurs || !closed)}
						<!-- How it repeats, beside its day: the next day is counted from this one. -->
						<Popover bind:open={recurOpen} placement="bottom-start" offset={4}>
							{#snippet trigger({ toggle: toggleRecur })}
								<button type="button" class="val" class:unset={!recurs} disabled={closed} aria-label={recurs ? undefined : 'Repeat'} data-tip={recurs ? undefined : 'Repeat'} onclick={toggleRecur}>
									{#if recurs}{recurLabel(recurs.every, recurs.unit)}{:else}<Icon icon="mynaui:refresh" width="14" />{/if}
								</button>
							{/snippet}
							{#snippet children()}{@render recurMenu()}{/snippet}
						</Popover>
					{/if}
				</dd>

				<!-- When you mean to do it: a time on the calendar, apart from the due
				     day. A plan after the due day is allowed and said in words. -->
				{#if !closed || task.planned_at}
					<dt>Planned</dt>
					<dd>
						{#if closed}
							<span class="plain">{plannedText(task)}</span>
						{:else}
							<Popover bind:open={plannedOpen} placement="bottom-start" offset={4}>
								{#snippet trigger({ toggle: togglePlanned })}
									<button type="button" class="val" class:unset={!task.planned_at} onclick={togglePlanned}>{plannedText(task)}</button>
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
					</dd>
				{/if}
			{/if}

			{#if !asked && !repeating && (!closed || task.duration_minutes)}
				<!-- How long it takes. A number your server filled in reads "about", and
				     choosing one makes it yours. -->
				<dt>Duration</dt>
				<dd>
					<Popover bind:open={timeOpen} placement="bottom-start" offset={4}>
						{#snippet trigger({ toggle: toggleTime })}
							<button type="button" class="val" class:unset={!task.duration_minutes} disabled={closed} onclick={toggleTime}>
								{task.duration_minutes ? `${task.is_duration_estimated ? 'About ' : ''}${durationLabel(task.duration_minutes)}` : 'Not set'}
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
					{#if task.duration_minutes && task.is_duration_estimated}
						<span class="aside">Your server's estimate</span>
					{/if}
				</dd>
			{/if}

			{#if !closed && !repeating}
				<!-- The reminders still to come, each with a menu that takes it off,
				     then the way to set one. A reminder keeps the task out of the
				     Inbox until its time. -->
				<dt>{upcoming.length > 1 ? 'Reminders' : 'Reminder'}</dt>
				<dd class="many">
					{#each upcoming as r (r.id)}
						<Popover placement="bottom-start" offset={4}>
							{#snippet trigger({ toggle: toggleReminder })}
								<button type="button" class="val" onclick={toggleReminder}>{remindLabel(new Date(r.remind_at), new Date())}</button>
							{/snippet}
							{#snippet children({ close })}
								<div class="menu" role="menu" aria-label="This reminder">
									<MenuItem label="Remove this reminder" onclick={() => { close(); void unremind(r.id); }} />
								</div>
							{/snippet}
						</Popover>
					{/each}
					<Popover bind:open={remindOpen} placement="bottom-start" offset={4}>
						{#snippet trigger({ toggle: toggleRemind })}
							<button type="button" class="val unset" aria-label={upcoming.length > 0 ? 'Add a reminder' : undefined} onclick={toggleRemind}>
								{#if upcoming.length > 0}<Icon icon="mynaui:plus" width="14" />{:else}None{/if}
							</button>
						{/snippet}
						{#snippet children({ close })}
							<div class="menu">
								<RemindChoices onPick={(when) => { close(); void remind(when); }} />
								<p class="menu-note">It leaves the Inbox until then.</p>
							</div>
						{/snippet}
					</Popover>
				</dd>
			{/if}

			<dt>Thread</dt>
			<dd>
				{#if closed}
					<span class="plain">{home ? subjectName(home) : 'No thread'}</span>
				{:else}
					<span class="chip" class:bare={!home}>
						<TaskHome {task} bind:open={threadOpen} onSave={(p) => save(p, "Your server couldn't move that")} plain showIcon label={home ? undefined : 'No thread'} />
					</span>
				{/if}
			</dd>

			<!-- What else the task is about: people, places, other threads. The
			     thread above is the one it is filed in. -->
			<dt>Links</dt>
			<dd><TaskAlsoAbout {task} onSave={(p) => save(p)} readonly={closed} plain /></dd>
		</dl>

		{#if repeating}
			<div class="site"><TaskActions {task} /></div>
		{/if}

		<!-- The task's body: what you wrote. -->
		<div class="page-body">
			{#if closed}
				{#if task.notes}<Markdown content={task.notes} />{/if}
			{:else}
				{#key task.id}
					<TaskDescription taskId={task.id} value={task.notes ?? ''} onSave={saveDescription} />
				{/key}
			{/if}
		</div>

		{#each notes as n (n.key)}
			<NoteBox note={n} here={`/task/${task.id}`} />
		{/each}

		{#if task.source_url}
			<section class="block">
				<h2 class="block-title">Where it came from</h2>
				<TaskSource url={task.source_url} />
			</section>
		{/if}

		{#if history.length > 0 || historyFailed}
			<section class="block history-block">
				<button type="button" class="fold" aria-expanded={historyOpen} onclick={() => (historyOpen = !historyOpen)}>
					<Icon icon="mynaui:chevron-right" width="14" />
					History
				</button>
				{#if historyOpen}
					<div transition:slide>{@render historyList()}</div>
				{/if}
			</section>
		{/if}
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
	   measure, the title, its properties, the body, then its history. */
	/* A task's own tab sets `--task-page-width` (the medium width, as a
	   thread's page has); beside the Inbox's list it keeps the reading measure. */
	.as-page {
		display: flex;
		flex-direction: column;
		max-width: var(--task-page-width, 720px);
		margin: 0 auto;
		padding: 40px 48px 64px;
		box-sizing: border-box;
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
	/* A row a property: its name in a quiet column, then its value as plain
	   text at reading size. Nothing is boxed until you point at it. */
	.props {
		display: grid;
		grid-template-columns: 136px minmax(0, 1fr);
		align-items: center;
		row-gap: 6px;
		margin: 24px 0 0;
		font-size: var(--text-body);
		line-height: 24px;
	}
	.props dt {
		font-size: var(--text-label);
		color: var(--color-foreground-muted);
	}
	.props dd {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
		min-height: 28px;
		margin: 0;
		color: var(--color-foreground);
	}
	.props dd.many {
		flex-wrap: wrap;
		gap: 0 8px;
	}
	/* A value that opens its choices. It sits on the column's left edge and
	   shows its box on hover. */
	.val {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		min-height: 28px;
		margin-left: -8px;
		padding: 0 8px;
		border: 0;
		border-radius: var(--radius-md);
		background: none;
		font: inherit;
		color: var(--color-foreground);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.val:hover:not(:disabled) {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.val:disabled {
		cursor: default;
	}
	/* A property the task can't change now, as text. */
	.plain {
		color: var(--color-foreground);
	}
	/* A property with no value yet. */
	.val.unset {
		color: var(--color-foreground-muted);
	}
	.ready {
		width: 6px;
		height: 6px;
		border-radius: 50%;
		background: var(--color-primary);
	}
	.aside {
		color: var(--color-foreground-muted);
	}
	/* What the task is filed with: a thread, a person, a place. It keeps its
	   name's width, down to the row's: a flex item would otherwise shrink to
	   its ellipsis. */
	.chip {
		display: inline-flex;
		flex: none;
		max-width: 100%;
		box-sizing: border-box;
		align-items: center;
		min-height: 28px;
		margin-left: -8px;
		padding: 0 8px;
		border-radius: var(--radius-md);
		background: none;
		color: var(--color-foreground);
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	/* The value is the button: the picker inside it adds no box of its own. */
	.chip:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.chip :global(.fact),
	.chip :global(.fact:hover) {
		background: none;
	}
	.chip.bare:hover {
		background: var(--hover-bg);
	}
	.chip.bare {
		background: none;
		color: var(--color-foreground-muted);
	}
	/* The thread picker caps itself at its parent's width for a column of
	   properties. In a chip that sizes to its content the cap has nothing to
	   measure against and cuts the name short, so the chip caps it instead. */
	.chip :global(.home),
	.chip :global(.popover-trigger),
	.chip :global(.fact) {
		max-width: none;
	}
	.site {
		margin-top: 16px;
	}
	/* Under a rule: the description. */
	.page-body {
		display: flex;
		flex-direction: column;
		gap: 20px;
		margin-top: 24px;
		padding-top: 24px;
		border-top: 1px solid var(--color-border-subtle);
		font-size: var(--text-body);
		line-height: 24px;
	}
	.history-block {
		margin-top: 40px;
	}
	/* The history's heading, which opens and closes it. */
	.fold {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		margin-left: -6px;
		padding: 4px 8px 4px 6px;
		border: 0;
		border-radius: var(--radius-md);
		background: none;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.fold:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}
	/* The arrow turns to point at what it opened. */
	.fold :global(svg) {
		transition: transform var(--motion-state) var(--ease-premium);
	}
	.fold[aria-expanded='true'] :global(svg) {
		transform: rotate(90deg);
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
	.block-title {
		margin: 0 0 8px;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--md-h2-size);
		line-height: 28px;
		color: var(--color-foreground);
	}
	.quiet {
		margin: 0;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.history {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.history li {
		display: grid;
		grid-template-columns: 16px minmax(0, 1fr) auto;
		align-items: baseline;
		column-gap: 8px;
		padding: 4px 0;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground);
	}
	/* Your own note: who and when on the line, the words under it. */
	.own-text {
		grid-column: 2 / -1;
		margin: 4px 0 4px;
		font-family: var(--font-serif);
		font-size: var(--text-body);
		line-height: 24px;
		color: var(--color-foreground);
		white-space: pre-wrap;
	}
	.history li.own .line {
		color: var(--color-foreground-muted);
	}
	.dot {
		justify-self: center;
		width: 6px;
		height: 6px;
		border-radius: 50%;
		background: var(--color-foreground-subtle);
		transform: translateY(-2px);
	}
	.when {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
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
		.val,
		.chip,
		.title,
		.fold :global(svg) {
			transition: none;
		}
	}
</style>
