<script lang="ts">
	/**
	 * The Inbox's Table: the rows of the tab you are on, one to a row across
	 * the page, so their projects, days and durations can be read down a
	 * column. A heading sorts by its column. A row opens beside the table,
	 * and a task's check finishes it, as in the List. Over Done (`done`) the
	 * columns are the item, its project and the day it was finished.
	 */
	import type { ProjectSummary } from '$lib/api/client';
	import type { InboxItem } from '$lib/inbox/items';
	import { COLUMN_LABEL, DEFAULT_SORT, DONE_COLUMNS, DONE_SORT, pressSort, TABLE_COLUMNS, tableRows, type TableSort } from '$lib/inbox/table';
	import Icon from '$lib/components/Icon.svelte';
	import InboxMark from '$lib/components/inbox/InboxMark.svelte';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import TaskCheck from '$lib/components/tasks/TaskCheck.svelte';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { toggleTaskDone } from '$lib/tasks/actions';
	import { dueLabel, isoDay, taskWhen } from '$lib/tasks/due';
	import { durationLabel } from '$lib/tasks/duration';
	import { recurLabel, recurrenceOf } from '$lib/tasks/recur';

	let {
		items,
		order = $bindable([]),
		picked = null,
		none = 'Nothing is waiting on you.',
		done = false,
		projectOf,
		nameOf,
		onPick,
		onDone,
		onMenu,
	}: {
		items: InboxItem[];
		/** The rows as sorted, for a host whose keys walk them. */
		order?: InboxItem[];
		picked?: string | null;
		/** What the table says when it has no rows. */
		none?: string;
		/** The rows are finished things: the columns say when, and nothing about a day to come. */
		done?: boolean;
		/** The project a task sits in, when it sits in one. */
		projectOf: (it: InboxItem) => ProjectSummary | null;
		nameOf: (p: ProjectSummary) => string;
		onPick: (key: string) => void;
		/** Finish a task from its check. The host can then offer the way back. */
		onDone?: (it: InboxItem) => void;
		/** A right-click on a row, for the host's menu. */
		onMenu?: (e: MouseEvent, it: InboxItem) => void;
	} = $props();

	const columns = $derived(done ? DONE_COLUMNS : TABLE_COLUMNS);
	let sort = $state<TableSort>(DEFAULT_SORT);
	// Each set of columns opens in its own order.
	$effect.pre(() => {
		sort = done ? DONE_SORT : DEFAULT_SORT;
	});
	const projectName = (it: InboxItem) => {
		const p = projectOf(it);
		return p ? nameOf(p) : null;
	};
	const rows = $derived(tableRows(items, sort, projectName));
	$effect(() => {
		order = rows;
	});
</script>

<div class="wrap inbox-table">
	{#if rows.length === 0}
		<p class="none">{none}</p>
	{:else}
	<table>
		<thead>
			<tr>
				{#each columns as col (col)}
					<th scope="col" class={col} aria-sort={sort.by === col ? (sort.down ? 'descending' : 'ascending') : 'none'}>
						<button type="button" class="sort" class:on={sort.by === col} onclick={() => (sort = pressSort(sort, col))}>
							{COLUMN_LABEL[col]}
							<span class="arrow" class:down={sort.by === col && sort.down}><Icon icon="mynaui:chevron-up" width="14" /></span>
						</button>
					</th>
				{/each}
				<!-- Not sortable, but set on the same line as the headings that are. -->
				{#if !done}<th scope="col" class="repeats"><span class="plain">Repeats</span></th>{/if}
			</tr>
		</thead>
		<tbody>
			{#each rows as it (it.key)}
				{@const task = it.task}
				{@const project = projectOf(it)}
				{@const mine = it.kind === 'task' && !!task}
				{@const recurs = task ? recurrenceOf(task) : null}
				<tr data-inbox-key={it.key} class:on={it.key === picked} class:reminded={!!it.reminded} oncontextmenu={(e) => onMenu?.(e, it)} onclick={() => onPick(it.key)}>
					<td class="task">
						<span class="cell">
							{#if task}
								<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
								<span class="mk" class:swap={mine} onclick={(e) => mine && e.stopPropagation()}>
									<span class="dot" style:background={project ? projectColor(project) : 'var(--color-foreground-subtle)'}></span>
									{#if mine}
										<span class="check">
											<TaskCheck
												done={!!it.done}
												label={it.done ? `Reopen ${it.title}` : `Complete ${it.title}`}
												glyph
												onclick={() => (onDone && !it.done ? onDone(it) : void toggleTaskDone(task))}
											/>
										</span>
									{/if}
								</span>
							{:else}
								<span class="mk"><InboxMark kind={it.kind} glyph={it.glyph} /></span>
							{/if}
							<button type="button" class="title" class:from={!!it.waiting} aria-pressed={it.key === picked}
								>{#if it.waiting}<span class="who">{it.waiting.who}</span>{/if}{it.title}</button
							>
						</span>
					</td>
					<td class="project">
						{#if project}
							<span class="cell"><ProjectGlyph project={project} size={14} tinted /><span class="clip">{nameOf(project)}</span></span>
						{/if}
					</td>
					{#if done}
						<td class="due">{task?.closed_at ? dueLabel(isoDay(new Date(task.closed_at)), null) : ''}</td>
					{:else}
						<td class="due">{it.reminded ? it.reminded.label : !task ? '' : it.kind === 'needs' ? it.meta : taskWhen(task)}</td>
						<td class="duration">{task?.duration_minutes ? `${task.is_duration_estimated ? 'About ' : ''}${durationLabel(task.duration_minutes)}` : ''}</td>
						<td class="repeats">{recurs ? recurLabel(recurs.every, recurs.unit) : ''}</td>
					{/if}
				</tr>
			{/each}
		</tbody>
	</table>
	{/if}
</div>

<style>
	.wrap {
		flex: 1 1 auto;
		min-height: 0;
		padding: 0 24px 24px;
		overflow: auto;
	}
	.none {
		margin: 16px 0 0;
		font-size: var(--text-label);
		line-height: 24px;
		color: var(--color-foreground-muted);
	}
	table {
		width: 100%;
		min-width: 640px;
		border-collapse: collapse;
		table-layout: fixed;
		font-size: var(--text-label);
		line-height: 20px;
	}
	th.project {
		width: 22%;
	}
	th.due {
		width: 18%;
	}
	th.duration {
		width: 13%;
	}
	th.repeats {
		width: 13%;
	}
	/* The headings stay in view while the rows scroll under them. */
	thead th {
		position: sticky;
		top: 0;
		z-index: 1;
		padding: 12px 12px 8px 0;
		background: var(--color-surface);
		border-bottom: 1px solid var(--color-border-subtle);
		text-align: left;
		font-weight: 400;
		color: var(--color-foreground-muted);
		white-space: nowrap;
	}
	.sort {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		margin-left: -6px;
		padding: 4px 6px;
		border: 0;
		border-radius: var(--radius-sm);
		background: none;
		font: inherit;
		color: inherit;
		cursor: pointer;
	}
	.sort:hover,
	.sort.on {
		color: var(--color-foreground);
	}
	.sort:hover {
		background: var(--hover-bg);
	}
	/* Only the sorted column shows its arrow, until you point at another.
	   It points up for the soonest or smallest first, and turns over when the
	   order does. */
	.arrow {
		display: inline-flex;
		opacity: 0;
		transition:
			opacity var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-state) var(--ease-premium);
	}
	.arrow.down {
		transform: rotate(180deg);
	}
	.sort.on .arrow,
	.sort:hover .arrow {
		opacity: 1;
	}
	tbody tr {
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	tbody tr:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	tbody tr.on {
		background: var(--active-bg);
	}
	/* Out of the Inbox until its reminder. */
	tbody tr.reminded {
		opacity: 0.55;
	}
	td {
		height: 36px;
		padding: 0 12px 0 0;
		border-bottom: 1px solid var(--color-border-subtle);
		color: var(--color-foreground-muted);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		font-variant-numeric: tabular-nums;
	}
	td.task {
		padding-left: 8px;
		color: var(--color-foreground);
	}
	th.task {
		padding-left: 8px;
	}
	.cell {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}
	.clip {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.title {
		min-width: 0;
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		color: inherit;
		text-align: left;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		cursor: pointer;
	}
	/* The project's dot, which becomes the check while you point at the row. */
	/* A message's row: who it is from, then what they said, quieter. */
	.title.from {
		color: var(--color-foreground-muted);
	}
	.who {
		margin-right: 6px;
		color: var(--color-foreground);
	}
	.mk {
		position: relative;
		display: grid;
		place-items: center;
		flex: none;
		width: 18px;
		height: 18px;
	}
	.dot {
		width: 8px;
		height: 8px;
		border-radius: 50%;
	}
	.check {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		opacity: 0;
	}
	/* The ring is 18px; the press reaches 28px. */
	.check :global(.check.glyph::after) {
		inset: -5px;
	}
	.plain {
		display: inline-flex;
		padding: 4px 0;
	}
	tr:hover .swap .check,
	.swap:focus-within .check {
		opacity: 1;
	}
	tr:hover .swap .dot,
	.swap:focus-within .dot {
		opacity: 0;
	}
	@media (prefers-reduced-motion: reduce) {
		.arrow,
		tbody tr {
			transition: none;
		}
	}
</style>
