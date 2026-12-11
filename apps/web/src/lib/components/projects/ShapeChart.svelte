<script lang="ts">
	/**
	 * The chart of a goal's shape (`$lib/projects/shape`), drawn from the
	 * moments something was done. It has two forms:
	 *
	 *   toward   what was done rising toward the line by the end date,
	 *            against an even pace
	 *   periods  a bar for each recent day, week or month, the current one
	 *            lighter, with the line across them when the shape has one
	 *
	 * Pointing at the plot says the day or the period under the pointer in
	 * words. `mini` is the small plot in the rail's folded row, with no axes
	 * and no hover. `example` draws made-up marks in gray, for a project that
	 * does not exist yet; the caller labels it as an example.
	 */
	import { chartForm, dayOf, lineNumber, shortDay, type GoalShape } from '$lib/projects/shape';
	import { periodsDone, toward, type PeriodDone, type Toward } from '$lib/projects/tracking';

	let {
		shape,
		events = [],
		start,
		mini = false,
		example = false,
	}: {
		shape: GoalShape;
		/** When each thing was done. */
		events?: Date[];
		/** The first day the chart covers, for a shape with an end date. */
		start?: Date;
		mini?: boolean;
		example?: boolean;
	} = $props();

	const PERIODS = 8;
	/** Made-up counts for the example, around the line when there is one. */
	const EXAMPLE_PERIODS = [2, 3, 1, 4, 3, 2, 4, 2];

	const form = $derived(chartForm(shape));
	const target = $derived(lineNumber(shape));

	const rise = $derived.by<Toward | null>(() => {
		if (form !== 'toward' || !shape.until) return null;
		const end = dayOf(shape.until);
		if (example) {
			// Six of ten done, two thirds of the way to the end date.
			const from = new Date(end.getTime() - 30 * 86_400_000);
			return toward(
				Array.from({ length: 6 }, (_, i) => new Date(from.getTime() + (i + 1) * 3 * 86_400_000)),
				from,
				end,
				10,
			);
		}
		return toward(events, start ?? events[0] ?? new Date(), end, target ?? 0);
	});
	const periods = $derived.by<PeriodDone[] | null>(() => {
		if (form !== 'periods') return null;
		const each = shape.each ?? 'week';
		const made = periodsDone(example ? [] : events, each, PERIODS);
		if (!example) return made;
		const lift = target !== null ? Math.max(0, Math.round(target) - 3) : 0;
		return made.map((p, i) => ({ ...p, done: EXAMPLE_PERIODS[i % EXAMPLE_PERIODS.length] + lift }));
	});
	/** The example's "today": two thirds along, so its line stops short of the end. */
	const today = $derived(example && rise ? new Date(rise.start.getTime() + 20 * 86_400_000) : new Date());

	// One plot box for both forms, in the chart's own units; the svg scales to its column.
	const W = 268;
	const H = 150;
	const X0 = 22;
	const X1 = 262;
	const Y0 = 126;
	const Y1 = 10;
	const DAY = 86_400_000;

	function riseX(b: Toward, at: Date): number {
		const span = Math.max(1, b.end.getTime() + DAY - b.start.getTime());
		return X0 + Math.min(1, Math.max(0, (at.getTime() - b.start.getTime()) / span)) * (X1 - X0);
	}
	function riseY(b: Toward, n: number): number {
		return Y0 - (n / Math.max(1, b.total)) * (Y0 - Y1);
	}
	/** The steps of what was done, carried on to today while the end date is still ahead. */
	function risePath(b: Toward): { d: string; x: number; y: number } {
		let d = `M${X0},${Y0}`;
		for (const s of b.steps) d += ` H${riseX(b, s.at).toFixed(1)} V${riseY(b, s.done).toFixed(1)}`;
		const x = riseX(b, today);
		d += ` H${x.toFixed(1)}`;
		return { d, x, y: riseY(b, b.done) };
	}

	const BAR = 16;
	function barX(i: number, n: number): number {
		const step = (X1 - X0) / n;
		return X0 + step * i + (step - BAR) / 2;
	}
	/** The top of the periods' scale: the tallest bar, or the line when it is higher. */
	const top = $derived(periods ? Math.max(1, target ?? 0, ...periods.map((p) => p.done)) : 1);
	/** A bar with its top corners rounded, standing on the baseline. */
	function barPath(i: number, n: number, value: number): string {
		const h = (value / top) * (Y0 - Y1);
		if (h <= 0) return '';
		const x = barX(i, n);
		const r = Math.min(3, h, BAR / 2);
		const y = Y0 - h;
		return `M${x},${Y0} V${y + r} Q${x},${y} ${x + r},${y} H${x + BAR - r} Q${x + BAR},${y} ${x + BAR},${y + r} V${Y0} Z`;
	}
	const lineY = $derived(target !== null ? Y0 - (target / top) * (Y0 - Y1) : null);

	const THIS: Record<string, string> = { day: 'Today', week: 'This week', month: 'This month' };
	function periodName(p: PeriodDone): string {
		const each = shape.each ?? 'week';
		if (p.current) return THIS[each];
		if (each === 'month') return p.start.toLocaleDateString('en-US', { month: 'long' });
		return each === 'week' ? `Week of ${shortDay(p.start)}` : shortDay(p.start);
	}

	// The hover: the day or the period under the pointer, said in words above the plot.
	let hover = $state<{ x: number; text: string } | null>(null);
	function onMove(e: PointerEvent) {
		if (example) return;
		const box = (e.currentTarget as SVGSVGElement).getBoundingClientRect();
		const x = ((e.clientX - box.left) / box.width) * W;
		const along = Math.min(1, Math.max(0, (x - X0) / (X1 - X0)));
		if (rise) {
			const span = rise.end.getTime() + DAY - rise.start.getTime();
			const at = new Date(rise.start.getTime() + along * span);
			const px = X0 + along * (X1 - X0);
			if (at.getTime() > Date.now()) {
				// A day still ahead has nothing done yet; it says where an even pace would be.
				hover = { x: px, text: `${shortDay(at)}: an even pace is ${Math.round(along * rise.total)}` };
				return;
			}
			const done = rise.steps.filter((s) => s.at.getTime() <= at.getTime()).length;
			hover = { x: px, text: `${shortDay(at)}: ${done} ${shape.counted}` };
		} else if (periods) {
			const i = Math.min(periods.length - 1, Math.floor(along * periods.length));
			hover = { x: barX(i, periods.length) + BAR / 2, text: `${periodName(periods[i])}: ${periods[i].done} ${shape.counted}` };
		}
	}
</script>

{#if mini}
	{#if rise && rise.total > 0}
		{@const p = risePath(rise)}
		<svg class="mini" width="88" height="22" viewBox={`${X0} ${Y1} ${X1 - X0} ${Y0 - Y1}`} preserveAspectRatio="none" aria-hidden="true">
			<line class="axis" x1={X0} y1={Y0} x2={X1} y2={Y0} vector-effect="non-scaling-stroke" />
			<line class="pace" x1={X0} y1={Y0} x2={X1} y2={Y1} vector-effect="non-scaling-stroke" />
			<path class="done" d={p.d} vector-effect="non-scaling-stroke" />
		</svg>
	{:else if periods}
		<svg class="mini" width="88" height="22" viewBox={`${X0} ${Y1} ${X1 - X0} ${Y0 - Y1}`} preserveAspectRatio="none" aria-hidden="true">
			{#each periods as p, i (p.start.getTime())}
				<path class="bar" class:current={p.current} d={barPath(i, periods.length, p.done)} />
			{/each}
		</svg>
	{/if}
{:else if rise && rise.total > 0}
	{@const p = risePath(rise)}
	{@const mid = Math.round(rise.total / 2)}
	<div class="plot" class:example>
		<svg
			role="img"
			aria-label={example
				? 'Example chart: a count rising toward its line by the end date'
				: `${shape.counted} since ${shortDay(rise.start)}, against ${rise.total} by ${shortDay(rise.end)}`}
			viewBox={`0 0 ${W} ${H}`}
			onpointermove={onMove}
			onpointerleave={() => (hover = null)}
		>
			<line class="axis" x1={X0} y1={Y0} x2={X1} y2={Y0} />
			<line class="grid" x1={X0} y1={riseY(rise, mid)} x2={X1} y2={riseY(rise, mid)} />
			<line class="axis" x1={X0} y1={Y1} x2={X1} y2={Y1} />
			<line class="axis" x1={X1} y1={Y1} x2={X1} y2={Y0} />
			<line class="pace" x1={X0} y1={Y0} x2={X1} y2={Y1} />
			<text class="tick" x={X0 + (X1 - X0) * 0.74 + 6} y={Y0 - (Y0 - Y1) * 0.74 + 12}>even pace</text>
			<path class="done" d={p.d} />
			<circle class="now" cx={p.x} cy={p.y} r="4" />
			<text class="tick" x={X0 - 6} y={Y0 + 3} text-anchor="end">0</text>
			{#if mid > 0 && mid < rise.total}<text class="tick" x={X0 - 6} y={riseY(rise, mid) + 3} text-anchor="end">{mid}</text>{/if}
			<text class="tick" x={X0 - 6} y={Y1 + 3} text-anchor="end">{rise.total}</text>
			{#if !example}
				<text class="tick" x={X0} y={H - 8}>{shortDay(rise.start)}</text>
				<text class="tick" x={X1} y={H - 8} text-anchor="end">{shortDay(rise.end)}</text>
			{/if}
			{#if hover}<line class="cross" x1={hover.x} y1={Y1} x2={hover.x} y2={Y0} />{/if}
		</svg>
		{#if hover}<span class="tip" style:left={`${(hover.x / W) * 100}%`}>{hover.text}</span>{/if}
	</div>
{:else if periods}
	<div class="plot" class:example>
		<svg
			role="img"
			aria-label={example
				? `Example chart: a count for each of ${periods.length} ${shape.each ?? 'week'}s, the current one lighter`
				: `${shape.counted} in each of the last ${periods.length} ${shape.each ?? 'week'}s. ${THIS[shape.each ?? 'week']} is not over.`}
			viewBox={`0 0 ${W} ${H}`}
			onpointermove={onMove}
			onpointerleave={() => (hover = null)}
		>
			<line class="axis" x1={X0} y1={Y0} x2={X1} y2={Y0} />
			{#each periods as p, i (p.start.getTime())}
				<path
					class="bar"
					class:current={p.current}
					class:hit={hover && Math.abs(hover.x - (barX(i, periods.length) + BAR / 2)) < 1}
					d={barPath(i, periods.length, p.done)}
				/>
			{/each}
			{#if lineY !== null}<line class="pace" x1={X0} y1={lineY} x2={X1} y2={lineY} />{/if}
			<text class="tick" x={X0 - 6} y={Y0 + 3} text-anchor="end">0</text>
			{#if lineY !== null && target !== top}<text class="tick" x={X0 - 6} y={lineY + 3} text-anchor="end">{target}</text>{/if}
			<text class="tick" x={X0 - 6} y={Y1 + 3} text-anchor="end">{top}</text>
			{#if !example}
				<text class="tick" x={barX(0, periods.length)} y={H - 8}>{shortDay(periods[0].start)}</text>
				<text class="tick" x={X1} y={H - 8} text-anchor="end">{THIS[shape.each ?? 'week']}</text>
			{/if}
		</svg>
		{#if hover}<span class="tip" style:left={`${(hover.x / W) * 100}%`}>{hover.text}</span>{/if}
	</div>
{/if}

<style>
	.plot {
		position: relative;
		--mark: var(--color-primary);
	}
	/* An example is gray: it shows the form, and none of the numbers are yours. */
	.plot.example {
		--mark: var(--color-foreground-muted);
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
		stroke: var(--mark, var(--color-primary));
		stroke-width: 2;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.now {
		fill: var(--mark, var(--color-primary));
		stroke: var(--color-page);
		stroke-width: 2;
	}
	.bar {
		fill: var(--mark, var(--color-primary));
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
	.mini {
		flex: none;
	}
	.mini .done {
		stroke-width: 1.5;
	}
	@media (prefers-reduced-motion: reduce) {
		.bar {
			transition: none;
		}
	}
</style>
