<!--
	The bar chart, drawn from a query's rows: the first column is the x axis,
	the rest are one to three series. Bars start at zero. One accent: the
	first series is the primary and the others are ink, told apart by
	strength, because a second hue would claim a kinship the record does not
	have (design.md, "Color"). Every other chart mark, the line included, is
	drawn by a chart-kit module through ShowMark.svelte.
-->
<script lang="ts">
	import {
		columnLabel,
		formatNumber,
		formatX,
		isDateColumn,
		isTimeColumn,
		labelIndices,
		niceTicks,
		type Row,
	} from "./show";

	interface Props {
		columns: string[];
		rows: Row[];
	}
	let { columns, rows }: Props = $props();

	const HEIGHT = 200;
	const PAD = { top: 8, right: 8, bottom: 22, left: 40 };

	let width = $state(0);
	let hover = $state<number | null>(null);

	const xKey = $derived(columns[0]);
	const series = $derived(columns.slice(1));
	const xs = $derived(rows.map((r) => r[xKey]));
	const dates = $derived(isDateColumn(xs) || isTimeColumn(xs));

	const values = $derived(
		series.flatMap((s) => rows.map((r) => r[s])).filter((v): v is number => typeof v === "number"),
	);
	const ticks = $derived.by(() => {
		if (!values.length) return [0, 1];
		const lo = Math.min(...values);
		const hi = Math.max(...values);
		return niceTicks(Math.min(0, lo), Math.max(0, hi));
	});
	const yMin = $derived(ticks[0]);
	const yMax = $derived(ticks[ticks.length - 1]);

	const plotW = $derived(Math.max(0, width - PAD.left - PAD.right));
	const plotH = HEIGHT - PAD.top - PAD.bottom;
	const y = (v: number) => PAD.top + plotH - ((v - yMin) / (yMax - yMin || 1)) * plotH;

	const band = $derived(plotW / Math.max(1, rows.length));
	const xAt = (i: number): number => PAD.left + band * (i + 0.5);

	/** Bars side by side within a band, 2px apart, never wider than 40px. */
	const GAP = 2;
	const barW = $derived(Math.max(1, Math.min(40, (band - GAP * (series.length + 1)) / series.length)));
	const barX = (i: number, s: number) =>
		xAt(i) - (barW * series.length + GAP * (series.length - 1)) / 2 + s * (barW + GAP);

	/** A bar with its data end rounded and its baseline end square. */
	function barPath(x: number, v: number): string {
		const y0 = y(Math.max(yMin, Math.min(0, yMax)));
		const y1 = y(v);
		const h = Math.abs(y1 - y0);
		const r = Math.min(4, barW / 2, h);
		if (v >= 0) {
			const top = y1;
			return `M${x},${y0}V${top + r}Q${x},${top} ${x + r},${top}H${x + barW - r}Q${x + barW},${top} ${x + barW},${top + r}V${y0}Z`;
		}
		const bottom = y1;
		return `M${x},${y0}V${bottom - r}Q${x},${bottom} ${x + r},${bottom}H${x + barW - r}Q${x + barW},${bottom} ${x + barW},${bottom - r}V${y0}Z`;
	}

	// A short date label is about 44px of 9.5px mono; give each one 52.
	const LABEL_W = 52;
	const labelled = $derived(labelIndices(rows.length, Math.max(2, Math.floor(plotW / LABEL_W))));
	/** A category name cut to the room a label has (about 6px a character). */
	const fit = (text: string) => {
		const room = Math.max(4, Math.floor(Math.max(LABEL_W, band) / 6) - 1);
		return text.length > room ? `${text.slice(0, room - 1)}…` : text;
	};

	function onMove(e: PointerEvent) {
		const box = (e.currentTarget as SVGElement).getBoundingClientRect();
		const px = e.clientX - box.left;
		let best = 0;
		let dist = Infinity;
		for (let i = 0; i < rows.length; i++) {
			const d = Math.abs(xAt(i) - px);
			if (d < dist) [best, dist] = [i, d];
		}
		hover = best;
	}

	const readout = $derived(
		hover === null
			? null
			: {
					x: formatX(xs[hover], dates),
					values: series.map((s) => {
						const v = rows[hover!][s];
						return { name: s, value: typeof v === "number" ? formatNumber(v) : "-" };
					}),
				},
	);
</script>

<div class="chart" bind:clientWidth={width}>
	<div class="readout" aria-live="polite">
		{#if readout}
			<span class="when">{readout.x}</span>
			{#each readout.values as v, s}
				<span class="figure"><i class="swatch s{s}"></i>{series.length > 1 ? `${columnLabel(v.name)} ` : ""}<b>{v.value}</b></span>
			{/each}
		{:else if series.length > 1}
			{#each series as name, s}
				<span class="figure"><i class="swatch s{s}"></i>{columnLabel(name)}</span>
			{/each}
		{:else}
			<span class="figure">{columnLabel(series[0])}</span>
		{/if}
	</div>
	{#if width > 0}
		<svg
			{width}
			height={HEIGHT}
			role="img"
			aria-label="Bar chart of {series.join(', ')} by {xKey}"
			onpointermove={onMove}
			onpointerleave={() => (hover = null)}
		>
			{#each ticks as t}
				<line class="grid" class:zero={t === 0} x1={PAD.left} x2={width - PAD.right} y1={y(t)} y2={y(t)} />
				<text class="tick" x={PAD.left - 6} y={y(t)} text-anchor="end" dominant-baseline="middle">{formatNumber(t)}</text>
			{/each}
			{#each labelled as i}
				<text
					class="tick"
					x={xAt(i)}
					y={HEIGHT - 6}
					text-anchor="middle"
					>{dates ? formatX(xs[i], dates) : fit(formatX(xs[i], dates))}</text
				>
			{/each}

			{#if hover !== null}
				<line class="cross" x1={xAt(hover)} x2={xAt(hover)} y1={PAD.top} y2={PAD.top + plotH} />
			{/if}

			{#each rows as r, i}
				{#each series as s, si}
					{#if typeof r[s] === "number"}
						<path class="bar s{si}" class:dim={hover !== null && hover !== i} d={barPath(barX(i, si), r[s] as number)} />
					{/if}
				{/each}
			{/each}
		</svg>
	{/if}
</div>

<style>
	.chart {
		width: 100%;
		touch-action: pan-y;
	}
	.readout {
		display: flex;
		flex-wrap: wrap;
		gap: 0.25rem 1rem;
		min-height: 1.25rem;
		margin-bottom: 0.375rem;
		font-family: var(--font-sans);
		font-size: 0.8125rem;
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
	}
	.readout .when {
		color: var(--color-foreground);
	}
	.readout b {
		font-weight: 500;
		color: var(--color-foreground);
	}
	.figure {
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
	}
	.swatch {
		display: inline-block;
		width: 8px;
		height: 8px;
		border-radius: var(--radius-xs);
		background: var(--color-primary);
	}
	.swatch.s1 {
		background: color-mix(in srgb, var(--color-foreground) 60%, transparent);
	}
	.swatch.s2 {
		background: var(--color-foreground-subtle);
	}
	svg {
		display: block;
		overflow: visible;
	}
	.grid {
		stroke: var(--color-border-subtle);
		stroke-width: 1;
	}
	.grid.zero {
		stroke: var(--color-border-strong);
	}
	.tick {
		font-family: var(--font-mono);
		font-size: 9.5px;
		fill: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
	}
	.cross {
		stroke: var(--color-border-strong);
		stroke-width: 1;
	}
	.bar {
		fill: var(--color-primary);
		transition: opacity var(--motion-exit);
	}
	.bar.s1 {
		fill: color-mix(in srgb, var(--color-foreground) 60%, transparent);
	}
	.bar.s2 {
		fill: var(--color-foreground-subtle);
	}
	.bar.dim {
		opacity: 0.45;
	}
</style>
