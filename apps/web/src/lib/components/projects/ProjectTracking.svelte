<script lang="ts">
	/**
	 * Virtues Tracking, the rail beside a project's list. It shows only for a
	 * project with a goal, and holds only tracking: its title with the switch,
	 * what your server looks for, the chart, where you stand, and up to two
	 * insights. Off, it keeps its title and switch and one line, so the
	 * switch stays in one place and the list beside it keeps its width.
	 *
	 * The sentence, the chart and where you stand are drawn from the goal's
	 * shape (`$lib/projects/shape`, `ShapeChart`). Until your server reads a
	 * goal into a shape, the shape is the project's tasks: all of them done
	 * by the end date, or with no end date the ones done each week. A date
	 * past is a plain date.
	 *
	 * `folded` is the rail in a narrow column (a phone, one side of a split,
	 * the Inbox's preview): one row with its title, a small chart and where
	 * you stand, which opens the rest under it.
	 */
	import type { Note, ProjectDetail, Task } from '$lib/api/client';
	import { listTasks } from '$lib/api/client';
	import { boxApiVersion } from '$lib/boxApi';
	import Icon from '$lib/components/Icon.svelte';
	import Switch from '$lib/components/settings/Switch.svelte';
	import { openInsight } from '$lib/components/projects/NoteBox.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { tasksStore } from '$lib/stores/tasks.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import ShapeChart from '$lib/components/projects/ShapeChart.svelte';
	import { spanEnd, targetOf } from '$lib/projects/target';
	import { chartForm, looksForText, shortDay, tasksShape } from '$lib/projects/shape';
	import { periodsDone, taskEvents } from '$lib/projects/tracking';
	import { getLocalDateSlug } from '$lib/utils/dateUtils';
	import { toast } from 'svelte-sonner';
	import { slide } from '$lib/utils/transitions';

	let {
		project,
		notes = [],
		pastNotes = [],
		folded = false,
	}: {
		project: ProjectDetail;
		/** What your server noticed about the project, still in your Inbox. */
		notes?: Note[];
		/** What it noticed that you have already set aside. */
		pastNotes?: Note[];
		folded?: boolean;
	} = $props();

	const on = $derived(!!project.is_tracking);
	const archived = $derived(!!project.archived_at);

	// Tracking needs a goal, and a server below API 16 also needs an end date.
	let boxApi = $state(0);
	$effect(() => {
		void boxApiVersion().then((v) => (boxApi = v ?? 0));
	});
	const canSwitch = $derived(!archived && !!project.goal && (boxApi >= 16 || !!project.target_on));

	async function setTracking(next: boolean) {
		try {
			await projectStore.update(project.id, { is_tracking: next });
		} catch (e) {
			toast.error("Your server couldn't change Virtues Tracking", {
				description: e instanceof Error ? e.message : 'Nothing changed. Try again',
			});
		}
	}

	// ── the tasks it counts ──────────────────────────────────────────────
	/** Its open tasks, live from the shared list once that has loaded. */
	const open = $derived<Task[]>(
		tasksStore.loaded ? tasksStore.open.filter((t) => t.project_id === project.id) : (project.tasks ?? []).filter((t) => t.project_id === project.id),
	);
	/** A number, so the finished tasks are read again only when it changes, not on every refresh of the list. */
	const openCount = $derived(open.length);
	let closed = $state<Task[]>([]);
	let closedFor = $state<string | null>(null);
	$effect(() => {
		// Read again when a task is checked off or reopened, which moves it between the lists.
		void openCount;
		const id = project.id;
		if (!on) return;
		let stale = false;
		listTasks('closed', { project_id: id })
			.then((c) => {
				if (stale) return;
				closed = c;
				closedFor = id;
			})
			.catch((e) => console.error('[ProjectTracking] loading finished tasks failed:', e));
		return () => {
			stale = true;
		};
	});
	const ready = $derived(closedFor === project.id);

	// ── the shape ────────────────────────────────────────────────────────
	const counted = $derived(taskEvents(open, closed, project.created_at));
	/** The end date's last day: a week's, a month's or a season's target ends when its span does. */
	const end = $derived.by(() => {
		const target = targetOf(project);
		return target ? spanEnd(target) : null;
	});
	const shape = $derived(tasksShape(counted.total, end ? getLocalDateSlug(end) : null));
	const rises = $derived(chartForm(shape) === 'toward');

	const standing = $derived.by(() => {
		if (!ready) return '';
		if (rises && end) {
			const done = counted.events.length;
			if (counted.total === 0) return 'No tasks yet. Add one to see your progress.';
			if (done === counted.total) return `All ${counted.total} ${shape.counted}.`;
			const before = Date.now() <= end.getTime() + 86_400_000 ? ` ${counted.total - done} left before ${shortDay(end)}.` : '';
			return `${done} of ${counted.total} ${shape.counted}.${before}`;
		}
		const now = periodsDone(counted.events, 'week', 1)[0].done;
		return now === 0 ? 'None yet this week.' : `${now} ${shape.counted} so far this week.`;
	});
	/** Where you stand, in a few words, for the folded row. */
	const standingShort = $derived.by(() => {
		if (!on) return 'Off';
		if (!ready) return '';
		if (rises) return counted.total === 0 ? 'No tasks yet' : `${counted.events.length} of ${counted.total} ${shape.counted}`;
		return `${periodsDone(counted.events, 'week', 1)[0].done} this week`;
	});

	// ── insights ─────────────────────────────────────────────────────────
	const insights = $derived([...notes, ...pastNotes].slice(0, 2));
	const here = $derived(`/project/${project.id}`);

	/** The folded row is open, showing the rail under it. */
	let unfolded = $state(false);
</script>

{#snippet body()}
	{#if !on}
		<p class="off">
			{canSwitch || archived ? 'Turn it on to see your progress toward the goal.' : 'Virtues Tracking needs an end date on this server.'}
		</p>
	{:else}
		<p class="looks">{looksForText(shape)}</p>
		{#if ready && !(rises && counted.total === 0)}
			<div class="chart"><ShapeChart {shape} events={counted.events} start={counted.start} /></div>
		{/if}
		{#if standing}<p class="standing">{standing}</p>{/if}
		{#if insights.length > 0}
			<div class="ins-label">Insights</div>
			<div class="insights">
				{#each insights as n (n.key)}
					<div class="insight">
						<button type="button" class="ins-text" onclick={() => openInsight(n)}>{n.text}</button>
						<p class="ins-src">
							{n.when}{#if n.action_route !== here}{n.when ? ' · ' : ''}<button
									type="button"
									class="ins-act"
									onclick={() => windowShellStore.openTabFromRoute(n.action_route, { focusExisting: true })}>{n.action}</button
								>{/if}
						</p>
					</div>
				{/each}
			</div>
		{/if}
	{/if}
{/snippet}

{#if folded}
	<div class="fold" class:unfolded>
		<div class="strip">
			<button type="button" class="strip-open" aria-expanded={unfolded} aria-label="Open Virtues Tracking" onclick={() => (unfolded = !unfolded)}>
				<span class="strip-title">Virtues Tracking</span>
				{#if on && ready}<ShapeChart {shape} events={counted.events} start={counted.start} mini />{/if}
				<span class="strip-standing">{standingShort}</span>
				<Icon icon={unfolded ? 'mynaui:chevron-up' : 'mynaui:chevron-down'} width="14" />
			</button>
			<Switch small checked={on} label="Virtues Tracking" disabled={!canSwitch} onchange={setTracking} />
		</div>
		{#if unfolded}
			<div class="fold-body" transition:slide>{@render body()}</div>
		{/if}
	</div>
{:else}
	<aside class="rail" aria-label="Virtues Tracking">
		<div class="head">
			<h2>Virtues Tracking</h2>
			<Switch small checked={on} label="Virtues Tracking" disabled={!canSwitch} onchange={setTracking} />
		</div>
		{@render body()}
	</aside>
{/if}

<style>
	.rail {
		display: flex;
		flex-direction: column;
		padding: 12px 0 0 32px;
		border-left: 1px solid var(--color-border-subtle, var(--color-border));
	}
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
	}
	h2 {
		margin: 0;
		font-family: var(--font-sans);
		font-size: var(--text-small);
		line-height: 20px;
		font-weight: 400;
		color: var(--color-foreground);
	}
	.off,
	.looks {
		/* Two even lines, so the date is not left alone on the second. */
		text-wrap: balance;
		margin: 6px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.chart {
		margin-top: 16px;
	}
	.standing {
		margin: 6px 0 0;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
	.ins-label {
		margin-top: 28px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
	.insights {
		display: flex;
		flex-direction: column;
		gap: 16px;
		margin-top: 12px;
	}
	.insight {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.ins-text {
		padding: 0;
		border: 0;
		background: transparent;
		text-align: left;
		font-family: var(--font-serif);
		font-size: 17px;
		line-height: 24px;
		color: var(--color-foreground);
		text-wrap: pretty;
		cursor: pointer;
	}
	.ins-text:hover {
		text-decoration: underline;
		text-decoration-thickness: 1px;
		text-underline-offset: 3px;
		text-decoration-color: var(--color-foreground-subtle);
	}
	.ins-src {
		margin: 0;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
	.ins-act {
		padding: 0;
		border: 0;
		background: transparent;
		font: inherit;
		color: inherit;
		cursor: pointer;
	}
	.ins-act:hover {
		color: var(--color-foreground);
	}
	/* Folded: one row under the properties, with the switch at its end,
	   that opens the rail under it. */
	.fold {
		margin-top: 20px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
	}
	.strip {
		display: flex;
		align-items: center;
		gap: 8px;
		padding-right: 12px;
		border-radius: var(--radius-lg);
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.strip:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.strip-open {
		display: flex;
		align-items: center;
		gap: 12px;
		flex: 1 1 auto;
		min-width: 0;
		height: 40px;
		padding: 0 12px;
		border: 0;
		background: transparent;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.strip-title {
		color: var(--color-foreground);
	}
	.strip-standing {
		flex: 1 1 auto;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		text-align: left;
	}
	.fold-body {
		padding: 4px 12px 16px;
	}
	/* The chart keeps the rail's size when the column is wider. */
	.fold-body .chart {
		max-width: 360px;
	}
	@media (prefers-reduced-motion: reduce) {
		.strip {
			transition: none;
		}
	}
</style>
