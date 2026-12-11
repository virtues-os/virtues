<script lang="ts">
	/**
	 * A night of sleep (`data_health_sleep`): how long you slept, a chart of
	 * the stages through the night when Apple Health sent their times, and how
	 * long each stage ran. Time awake or merely in bed does not count as sleep.
	 */
	import Bars from "./Bars.svelte";
	import Facts from "./Facts.svelte";
	import { date, minutesBetween, minutesLabel, num, sleepStages, stageTotals, timeRange, type Stage } from "./format";
	import type { RecordViewProps } from "./index";
	import Section from "./Section.svelte";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	const start = $derived(date(row, "started_at"));
	const end = $derived(date(row, "ended_at"));
	const spans = $derived(sleepStages(row.sleep_stages));
	const totals = $derived(stageTotals(spans));

	const AWAKE: Stage[] = ["awake", "in bed"];
	const asleep = $derived.by(() => {
		const sum = totals.filter((t) => !AWAKE.includes(t.stage)).reduce((a, t) => a + t.minutes, 0);
		return sum || num(row, "duration_minutes");
	});
	const inBed = $derived(minutesBetween(start, end));

	const NAME: Record<Stage, string> = { deep: "Deep", core: "Core", rem: "REM", asleep: "Asleep", awake: "Awake", "in bed": "In bed" };

	/** The chart's rows, top to bottom, as sleep charts draw them: awake above, deep below. */
	const ROWS: Stage[] = ["awake", "rem", "core", "asleep", "deep"];
	const chart = $derived.by(() => {
		if (!start || !end) return null;
		const t0 = start.getTime();
		const span = end.getTime() - t0;
		const timed = spans.filter((s) => s.start && s.stage !== "in bed");
		if (span <= 0 || timed.length < 2) return null;
		const rows = ROWS.filter((r) => timed.some((s) => s.stage === r));
		return {
			rows,
			blocks: timed.map((s) => ({
				row: rows.indexOf(s.stage),
				stage: s.stage,
				left: Math.max(0, ((s.start as Date).getTime() - t0) / span),
				width: Math.max(0.002, (s.minutes * 60000) / span),
			})),
		};
	});

	const longest = $derived(Math.max(1, ...totals.map((t) => t.minutes)));
	const quality = $derived(num(row, "sleep_quality_score"));
</script>

<div class="view">
	<Facts
		facts={[
			asleep ? { label: "Asleep", value: minutesLabel(asleep) } : null,
			inBed ? { label: "In bed", value: minutesLabel(inBed) } : null,
			{ label: "Night", value: timeRange(start, end) ?? "" },
			quality !== null ? { label: "Quality", value: String(Math.round(quality)) } : null,
		]}
	/>

	{#if chart}
		<Section title="Through the night">
			<div class="chart" role="img" aria-label="Sleep stages from {timeRange(start, end)}">
				{#each chart.rows as r, i (r)}
					<div class="lane" style:grid-row={i + 1}>
						<span class="lane-name">{NAME[r]}</span>
						<span class="track">
							{#each chart.blocks.filter((b) => b.row === i) as b, j (j)}
								<span class="block {b.stage === 'awake' ? 'awake' : ''}" style:left="{b.left * 100}%" style:width="{b.width * 100}%" style:opacity={0.45 + 0.55 * (i / Math.max(1, chart.rows.length - 1))}></span>
							{/each}
						</span>
					</div>
				{/each}
				{#if start && end}
					<div class="ends"><span>{timeRange(start, null)}</span><span>{timeRange(end, null)}</span></div>
				{/if}
			</div>
		</Section>
	{/if}

	{#if totals.length > 1}
		<Section title="Stages">
			<Bars items={totals.map((t) => ({ label: NAME[t.stage], share: t.minutes / longest, value: minutesLabel(t.minutes) }))} />
		</Section>
	{/if}
</div>

<style>
	.view {
		display: flex;
		flex-direction: column;
		gap: 2.25rem;
	}
	.chart {
		display: grid;
		gap: 0.35rem;
	}
	.lane {
		display: grid;
		grid-template-columns: 4rem 1fr;
		align-items: center;
		gap: 0.75rem;
	}
	.lane-name {
		font-size: 0.8rem;
		color: var(--color-foreground-subtle);
	}
	.track {
		position: relative;
		height: 1.1rem;
		border-radius: var(--radius-sm);
		background: var(--color-surface-elevated);
		overflow: hidden;
	}
	.block {
		position: absolute;
		top: 0;
		bottom: 0;
		background: var(--color-primary);
	}
	.block.awake {
		background: var(--color-foreground-subtle);
	}
	.ends {
		display: flex;
		justify-content: space-between;
		margin-left: 4.75rem;
		font-size: 0.75rem;
		color: var(--color-foreground-subtle);
		font-variant-numeric: tabular-nums;
	}
</style>
