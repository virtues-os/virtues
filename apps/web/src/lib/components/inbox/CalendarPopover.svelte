<script lang="ts">
	/**
	 * A thing or a project pressed while the calendar is beside the List,
	 * opened beside what you pressed so the calendar stays in view. A task
	 * leads with its title, then one sentence for when it is and how long it
	 * takes, then its project, with Done and Remove time. A project shows its
	 * tasks in your Inbox. Open shows the full page on the right,
	 * where Escape brings the calendar back.
	 */
	import { Button, TextAction } from '$lib';
	import type { ProjectSummary } from '$lib/api/client';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import { FloatingContent, useClickOutside, useEscapeKey } from '$lib/floating';
	import type { InboxItem } from '$lib/inbox/items';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { tasksStore } from '$lib/stores/tasks.svelte';
	import { taskWhen } from '$lib/tasks/due';
	import { durationLabel } from '$lib/tasks/duration';
	import { whenSentence } from '$lib/inbox/calendar';
	import { toast } from 'svelte-sonner';

	let {
		anchor,
		item = null,
		project = null,
		tasks = [],
		minutes,
		rangeWord,
		projectOf,
		nameOf,
		onOpen,
		onDone,
		onPickItem,
		onProject,
		onClose,
	}: {
		/** What was pressed: a List row, a project's heading or a calendar block. */
		anchor: HTMLElement;
		item?: InboxItem | null;
		project?: ProjectSummary | null;
		/** The project's things in your Inbox. */
		tasks?: InboxItem[];
		/** The project's time on the calendar in the range shown, in minutes. */
		minutes?: number;
		/** "day", "week" or "month", for the project's time. */
		rangeWord: string;
		projectOf: (it: InboxItem) => ProjectSummary | null;
		nameOf: (p: ProjectSummary) => string;
		onOpen: () => void;
		onDone: (it: InboxItem) => void;
		onPickItem: (key: string) => void;
		onProject: (id: string) => void;
		onClose: () => void;
	} = $props();

	let card = $state<HTMLElement | null>(null);
	// The press that closes the popover can reach this listener after the
	// host has dropped it, when reading `anchor` from the host throws. The last
	// anchor seen stands in.
	let lastAnchor: HTMLElement | null = null;
	$effect.pre(() => {
		lastAnchor = anchor;
	});
	useClickOutside(() => [lastAnchor, card], () => onClose());
	useEscapeKey(() => onClose());
	// A row that leaves the List (done, moved to another heading) takes the popover with it.
	$effect(() => {
		if (!anchor.isConnected) onClose();
	});

	const home = $derived(item ? projectOf(item) : null);
	const task = $derived(item?.task ?? null);

	async function removeTime() {
		if (!task?.planned_at) return;
		const before = { planned_at: task.planned_at };
		try {
			await tasksStore.update(task.id, { planned_at: null });
		} catch (e) {
			console.error('[CalendarPopover] remove time failed:', e);
			toast.error("Your server couldn't take the time off", { description: 'Try again' });
			return;
		}
		toast(task.due_on ? 'Plan removed. It is still due that day.' : 'Plan removed.', {
			description: task.title,
			action: { label: 'Undo', onClick: () => void tasksStore.update(task.id, before).catch(() => toast.error("Your server couldn't put the time back")) },
		});
	}
</script>

<FloatingContent {anchor} options={{ placement: 'right-start', offset: 8, flip: true, shift: true, padding: 12 }} class="popover">
	<div class="card" bind:this={card} role="dialog" aria-label={item?.title ?? (project ? nameOf(project) : '')}>
		{#if item}
			<h3 class="title">{item.title}</h3>
			{#if task}
				<p class="when">{whenSentence(task)}</p>
			{:else if item.meta}
				<p class="when">{item.meta}</p>
			{/if}
			{#if home}
				<button type="button" class="home" style:--edge={projectColor(home)} onclick={() => onProject(home.id)}>
					<ProjectGlyph project={home} size={14} tinted />
					<span>{nameOf(home)}</span>
				</button>
			{/if}
			<div class="acts">
				<Button variant="secondary" onclick={onOpen}>Open</Button>
				{#if task && item.kind === 'task' && task.status !== 'done'}
					<Button variant="ghost" icon="mynaui:check" onclick={() => onDone(item)}>Done</Button>
				{/if}
				{#if task?.planned_at}
					<span class="end"><TextAction quiet onclick={removeTime}>Remove plan</TextAction></span>
				{/if}
			</div>
		{:else if project}
			<div class="thead">
				<ProjectGlyph project={project} size={18} tinted />
				<h3 class="title">{nameOf(project)}</h3>
			</div>
			{#if minutes}<p class="when">{durationLabel(minutes)} on the calendar this {rangeWord}.</p>{/if}
			{#if tasks.length}
				<ul class="tasks">
					{#each tasks as it (it.key)}
						<li>
							<button type="button" class="task" onclick={() => onPickItem(it.key)}>
								<span class="edge" style:background={projectColor(project)}></span>
								<span class="tname">{it.title}</span>
								{#if it.task && taskWhen(it.task)}<span class="due">{taskWhen(it.task)}</span>{/if}
							</button>
						</li>
					{/each}
				</ul>
			{:else}
				<p class="meta">Nothing from this project is in your Inbox.</p>
			{/if}
			<div class="acts">
				<Button variant="secondary" onclick={onOpen}>Open project</Button>
			</div>
		{/if}
	</div>
</FloatingContent>

<style>
	.card {
		display: flex;
		flex-direction: column;
		gap: 6px;
		width: 300px;
		max-width: calc(100vw - 32px);
		padding: 16px;
		box-sizing: border-box;
	}
	/* The project wears the same left edge its blocks do on the calendar. */
	.home {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		align-self: flex-start;
		/* 28px to press, the line and its edge as before. */
		min-height: 28px;
		margin: 0;
		padding: 4px 0 4px 8px;
		border: 0;
		border-left: 3px solid var(--edge);
		background: none;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.home:hover {
		color: var(--color-foreground);
	}
	.thead {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.title {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		font-weight: 400;
		line-height: 24px;
		color: var(--color-foreground);
		overflow-wrap: anywhere;
	}
	.when {
		margin: 0;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground);
	}
	.meta {
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.tasks {
		display: flex;
		flex-direction: column;
		max-height: 240px;
		margin: 0 -8px;
		padding: 0;
		overflow-y: auto;
		list-style: none;
	}
	.task {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		min-height: 32px;
		margin: 0;
		padding: 0 8px;
		border: 0;
		border-radius: var(--radius-sm);
		background: none;
		font: inherit;
		font-size: var(--text-small);
		text-align: left;
		color: var(--color-foreground);
		cursor: pointer;
	}
	.task:hover {
		background: var(--hover-bg);
	}
	.edge {
		flex: none;
		align-self: stretch;
		width: 3px;
		margin: 8px 0;
		border-radius: var(--radius-xs);
	}
	.tname {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.due {
		flex: none;
		color: var(--color-foreground-muted);
	}
	.acts {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-top: 10px;
	}
	.end {
		margin-left: auto;
	}
</style>
