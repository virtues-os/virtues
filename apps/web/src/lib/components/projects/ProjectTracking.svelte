<script lang="ts">
	/**
	 * Virtues Tracking, the rail beside a project's list. It shows only for a
	 * project with a goal, and holds only tracking: its title with the switch,
	 * what your server looks for, the chart, where you stand, and up to two
	 * insights. Off, it keeps its title and switch and one line, so the
	 * switch stays in one place and the list beside it keeps its width.
	 *
	 * Until your server reads a goal into what it counts, the rail counts the
	 * project's tasks (`$lib/projects/tracking`): a line of tasks done against
	 * an even pace to the end date, or with no end date a bar for each of the
	 * last eight weeks, this week lighter. A date past is a plain date.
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
	import { targetLabel, targetOf } from '$lib/projects/target';
	import { burnup, weeksDone, type Burnup, type WeekDone } from '$lib/projects/tracking';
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

	const target = $derived(targetOf(project));
	const line = $derived<Burnup | null>(ready && target ? burnup(open, closed, target, project.created_at) : null);
	const weeks = $derived<WeekDone[] | null>(ready && !target ? weeksDone(closed) : null);

	function short(d: Date): string {
		const year = d.getFullYear() === new Date().getFullYear() ? undefined : ('numeric' as const);
		return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year });
	}
	/** "by Mar 3", "by the week of Mar 1", "by the end of March 2027". */
	const byWhen = $derived.by(() => {
		if (!target) return '';
		const label = targetLabel(target);
		if (target.span === 'day') return `by ${label}`;
		if (target.span === 'week') return `by the week of ${label.replace(/^Week of /, '')}`;
		return `by the end of ${label}`;
	});

	const looksFor = $derived(
		target
			? line && line.total > 0
				? `Your server looks for ${line.total} ${line.total === 1 ? 'task' : 'tasks'} done ${byWhen}.`
				: `Your server counts the tasks done in this project ${byWhen}.`
			: 'Your server counts the tasks you finish each week.',
	);

	const standing = $derived.by(() => {
		if (line) {
			if (line.total === 0) return 'No tasks yet. Add one to see your progress.';
			if (line.done === line.total) return `All ${line.total} tasks done.`;
			const left = line.total - line.done;
			const before = Date.now() <= line.end.getTime() + 86_400_000 ? ` ${left} left before ${short(line.end)}.` : '';
			return `${line.done} of ${line.total} tasks done.${before}`;
		}
		if (weeks) {
			const now = weeks[weeks.length - 1].done;
			return now === 0 ? 'None done yet this week.' : `${now} done so far this week.`;
		}
		return '';
	});
	/** Where you stand, in a few words, for the folded row. */
	const standingShort = $derived(
		!on ? 'Off' : line ? (line.total === 0 ? 'No tasks yet' : `${line.done} of ${line.total} tasks done`) : weeks ? `${weeks[weeks.length - 1].done} this week` : '',
	);

	// ── the chart ────────────────────────────────────────────────────────
	// One plot box for both forms, in the rail's own units; the svg scales to the rail.
	const W = 268;
	const H = 150;
	const X0 = 22;
	const X1 = 262;
	const Y0 = 126;
	const Y1 = 10;

	function lineX(b: Burnup, at: Date): number {
		const span = Math.max(1, b.end.getTime() + 86_400_000 - b.start.getTime());
		return X0 + Math.min(1, Math.max(0, (at.getTime() - b.start.getTime()) / span)) * (X1 - X0);
	}
	function lineY(b: Burnup, n: number): number {
		return Y0 - (n / Math.max(1, b.total)) * (Y0 - Y1);
	}
	/** The steps of tasks done, carried on to today while the end date is still ahead. */
	function linePath(b: Burnup): { d: string; x: number; y: number } {
		let d = `M${X0},${Y0}`;
		for (const s of b.steps) d += ` H${lineX(b, s.at).toFixed(1)} V${lineY(b, s.done).toFixed(1)}`;
		const x = lineX(b, new Date());
		d += ` H${x.toFixed(1)}`;
		return { d, x, y: lineY(b, b.done) };
	}

	const BAR = 16;
	function barX(i: number, n: number): number {
		const step = (X1 - X0) / n;
		return X0 + step * i + (step - BAR) / 2;
	}
	/** A bar with its top corners rounded, standing on the baseline. */
	function barPath(i: number, n: number, value: number, max: number): string {
		const h = (value / max) * (Y0 - Y1);
		if (h <= 0) return '';
		const x = barX(i, n);
		const r = Math.min(3, h, BAR / 2);
		const top = Y0 - h;
		return `M${x},${Y0} V${top + r} Q${x},${top} ${x + r},${top} H${x + BAR - r} Q${x + BAR},${top} ${x + BAR},${top + r} V${Y0} Z`;
	}
	const weekMax = $derived(weeks ? Math.max(1, ...weeks.map((w) => w.done)) : 1);

	// The hover: the day or week under the pointer, said in words above the plot.
	let hover = $state<{ x: number; text: string } | null>(null);
	function onMove(e: PointerEvent) {
		const svg = e.currentTarget as SVGSVGElement;
		const box = svg.getBoundingClientRect();
		const x = ((e.clientX - box.left) / box.width) * W;
		if (line) {
			const span = line.end.getTime() + 86_400_000 - line.start.getTime();
			const at = new Date(line.start.getTime() + Math.min(1, Math.max(0, (x - X0) / (X1 - X0))) * span);
			if (at.getTime() > Date.now()) {
				// A day still ahead has nothing done yet; it says where an even pace would be.
				const pace = Math.round(((at.getTime() - line.start.getTime()) / span) * line.total);
				hover = { x: Math.max(X0, Math.min(x, X1)), text: `${short(at)}: an even pace is ${pace} done` };
				return;
			}
			const done = line.steps.filter((s) => s.at.getTime() <= at.getTime()).length;
			hover = { x: Math.max(X0, Math.min(x, X1)), text: `${short(at)}: ${done} done` };
		} else if (weeks) {
			const i = Math.max(0, Math.min(weeks.length - 1, Math.floor(((x - X0) / (X1 - X0)) * weeks.length)));
			const w = weeks[i];
			hover = { x: barX(i, weeks.length) + BAR / 2, text: `${w.current ? 'This week' : `Week of ${short(w.start)}`}: ${w.done} done` };
		}
	}

	// ── insights ─────────────────────────────────────────────────────────
	const insights = $derived([...notes, ...pastNotes].slice(0, 2));
	const here = $derived(`/project/${project.id}`);

	/** The folded row is open, showing the rail under it. */
	let unfolded = $state(false);
</script>

{#snippet chart()}
	{#if line && line.total > 0}
		{@const p = linePath(line)}
		{@const mid = Math.round(line.total / 2)}
		<div class="plot">
			<svg
				role="img"
				aria-label={`Tasks done since ${short(line.start)}, against the ${line.total} due ${byWhen}`}
				viewBox={`0 0 ${W} ${H}`}
				onpointermove={onMove}
				onpointerleave={() => (hover = null)}
			>
				<line class="axis" x1={X0} y1={Y0} x2={X1} y2={Y0} />
				<line class="grid" x1={X0} y1={lineY(line, mid)} x2={X1} y2={lineY(line, mid)} />
				<line class="axis" x1={X0} y1={Y1} x2={X1} y2={Y1} />
				<line class="axis" x1={X1} y1={Y1} x2={X1} y2={Y0} />
				<line class="pace" x1={X0} y1={Y0} x2={X1} y2={Y1} />
				<text class="tick" x={X0 + (X1 - X0) * 0.74 + 6} y={Y0 - (Y0 - Y1) * 0.74 + 12}>even pace</text>
				<path class="done" d={p.d} />
				<circle class="now" cx={p.x} cy={p.y} r="4" />
				<text class="tick" x={X0 - 6} y={Y0 + 3} text-anchor="end">0</text>
				{#if mid > 0 && mid < line.total}<text class="tick" x={X0 - 6} y={lineY(line, mid) + 3} text-anchor="end">{mid}</text>{/if}
				<text class="tick" x={X0 - 6} y={Y1 + 3} text-anchor="end">{line.total}</text>
				<text class="tick" x={X0} y={H - 8}>{short(line.start)}</text>
				<text class="tick" x={X1} y={H - 8} text-anchor="end">{short(line.end)}</text>
				{#if hover}<line class="cross" x1={hover.x} y1={Y1} x2={hover.x} y2={Y0} />{/if}
			</svg>
			{#if hover}<span class="tip" style:left={`${(hover.x / W) * 100}%`}>{hover.text}</span>{/if}
		</div>
	{:else if weeks}
		<div class="plot">
			<svg
				role="img"
				aria-label={`Tasks done in each of the last ${weeks.length} weeks. This week is not over.`}
				viewBox={`0 0 ${W} ${H}`}
				onpointermove={onMove}
				onpointerleave={() => (hover = null)}
			>
				<line class="axis" x1={X0} y1={Y0} x2={X1} y2={Y0} />
				{#each weeks as w, i (w.start.getTime())}
					<path class="bar" class:current={w.current} class:hit={hover && Math.abs(hover.x - (barX(i, weeks.length) + BAR / 2)) < 1} d={barPath(i, weeks.length, w.done, weekMax)} />
				{/each}
				<text class="tick" x={X0 - 6} y={Y0 + 3} text-anchor="end">0</text>
				<text class="tick" x={X0 - 6} y={Y1 + 3} text-anchor="end">{weekMax}</text>
				<text class="tick" x={barX(0, weeks.length)} y={H - 8}>{short(weeks[0].start)}</text>
				<text class="tick" x={X1} y={H - 8} text-anchor="end">This week</text>
			</svg>
			{#if hover}<span class="tip" style:left={`${(hover.x / W) * 100}%`}>{hover.text}</span>{/if}
		</div>
	{/if}
{/snippet}

{#snippet small()}
	{#if line && line.total > 0}
		{@const p = linePath(line)}
		<svg class="mini" width="88" height="22" viewBox={`${X0} ${Y1} ${X1 - X0} ${Y0 - Y1}`} preserveAspectRatio="none" aria-hidden="true">
			<line class="axis" x1={X0} y1={Y0} x2={X1} y2={Y0} vector-effect="non-scaling-stroke" />
			<line class="pace" x1={X0} y1={Y0} x2={X1} y2={Y1} vector-effect="non-scaling-stroke" />
			<path class="done" d={p.d} vector-effect="non-scaling-stroke" />
		</svg>
	{:else if weeks}
		<svg class="mini" width="88" height="22" viewBox={`${X0} ${Y1} ${X1 - X0} ${Y0 - Y1}`} preserveAspectRatio="none" aria-hidden="true">
			{#each weeks as w, i (w.start.getTime())}
				<path class="bar" class:current={w.current} d={barPath(i, weeks.length, w.done, weekMax)} />
			{/each}
		</svg>
	{/if}
{/snippet}

{#snippet body()}
	{#if !on}
		<p class="off">
			{canSwitch || archived ? 'Turn it on to see your progress toward the goal.' : 'Virtues Tracking needs an end date on this server.'}
		</p>
	{:else}
		<p class="looks">{looksFor}</p>
		{@render chart()}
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
				{#if on}{@render small()}{/if}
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
	.plot {
		position: relative;
		margin-top: 16px;
	}
	.plot svg {
		display: block;
		width: 100%;
		height: auto;
		overflow: visible;
		touch-action: pan-y;
	}
	.axis {
		stroke: var(--color-border);
		stroke-width: 1;
	}
	.grid {
		stroke: var(--color-border);
		stroke-opacity: 0.5;
		stroke-width: 1;
	}
	.pace {
		stroke: var(--color-foreground-subtle);
		stroke-width: 1.25;
		stroke-dasharray: 4 3;
		stroke-linecap: round;
		fill: none;
	}
	.done {
		fill: none;
		stroke: var(--color-primary);
		stroke-width: 2;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.now {
		fill: var(--color-primary);
		stroke: var(--color-page);
		stroke-width: 2;
	}
	.bar {
		fill: var(--color-primary);
		fill-opacity: 0.6;
		transition: fill-opacity var(--motion-hover-out) var(--ease-premium);
	}
	.bar.current {
		fill-opacity: 0.25;
	}
	.bar.hit {
		fill-opacity: 0.85;
		transition-duration: var(--motion-hover-in);
	}
	.cross {
		stroke: var(--color-foreground-subtle);
		stroke-width: 1;
	}
	.tick {
		font-family: var(--font-mono);
		font-size: 9.5px;
		fill: var(--color-foreground-muted);
	}
	/* The hover's words, over the plot where the pointer is. */
	.tip {
		position: absolute;
		top: -14px;
		transform: translateX(-50%);
		padding: 0 8px;
		border-radius: var(--radius-sm, 4px);
		background: var(--color-surface);
		box-shadow: var(--shadow-float);
		font-size: var(--text-caption);
		line-height: 20px;
		color: var(--color-foreground);
		white-space: nowrap;
		pointer-events: none;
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
	.mini {
		flex: none;
	}
	.mini .done {
		stroke-width: 1.5;
	}
	.fold-body {
		padding: 4px 12px 16px;
	}
	/* The chart keeps the rail's size when the column is wider. */
	.fold-body .plot {
		max-width: 360px;
	}
	@media (prefers-reduced-motion: reduce) {
		.strip,
		.bar {
			transition: none;
		}
	}
</style>
