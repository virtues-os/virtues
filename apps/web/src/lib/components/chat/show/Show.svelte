<!--
	A `show` call, drawn where the model made it in the reply.

	The kinds are a fixed set, each its own component; the model chose one
	and wrote a query, and the box ran the query and sent the rows
	(virtues-core tools/show.rs). So this never renders anything the model
	wrote as markup, and every figure on it came out of the record.

	Unframed, like the rest of the box's turn (design.md, "Framed and unframed blocks"): no border
	and no ground of its own, a chart at the full width of the column. A
	next step (choices) draws nothing here: the row under the reply shows it
	(ReplyFoot.svelte).
-->
<script lang="ts">
	import { isKitMark, isShowOutput, type ShowOutput } from "./show";
	import Drawing from "./Drawing.svelte";
	import ShowMark from "./ShowMark.svelte";
	import ShowNumbers from "./ShowNumbers.svelte";
	import ShowSeries from "./ShowSeries.svelte";
	// The chart, table and map load with the first reply that draws one,
	// so they are not part of the app's first paint. Drawing stands in
	// while one loads.

	interface Props {
		part: { state?: string; input?: Record<string, unknown>; output?: unknown };
		/** Read by nothing. TODO(2026-12-10): remove once DayFigure and ChartBlock stop passing it. */
		active?: boolean;
		/** The turn is still running, so a call without a result is in progress. */
		working: boolean;
		/** Open the rows a figure was drawn from, where the chat can. */
		onOpenRows?: (ref: string) => void;
		/** Draw the line under the figure. A page's chart block draws its own. */
		foot?: boolean;
	}
	let { part, working, onOpenRows, foot = true }: Props = $props();

	const out = $derived(part.state === "output-available" && isShowOutput(part.output) ? (part.output as ShowOutput) : null);
	// A call the turn ended without answering (stopped, cut off) draws
	// nothing, rather than a shimmer that never resolves.
	const drawing = $derived(working && (part.state === "input-streaming" || part.state === "input-available"));
	const title = $derived(out ? out.title : typeof part.input?.title === "string" ? part.input.title : null);
	const columns = $derived(out?.columns ?? []);
	const rows = $derived(out?.rows ?? []);
	// While a call runs, its kind comes from the call: `chart` (the field the
	// tool offers, virtues_registry::chart_marks), or `kind` and `purpose` from
	// calls written before it. Numbers hold the short placeholder, so the
	// reply doesn't jump.
	function kindOfCall(input: Record<string, unknown> | undefined): string | undefined {
		const chart = input?.chart ?? input?.purpose;
		// Figures with series stay in the sentence, so nothing holds space here.
		if (input?.series && typeof input.series === "object") return "series";
		if (typeof input?.kind === "string") return input.kind;
		if (chart === "choices") return "choices";
		if (chart === "in_sentence" || chart === "numbers") return "numbers";
		return undefined;
	}
	const kind = $derived(out?.kind ?? kindOfCall(part.input as Record<string, unknown> | undefined));
	// Figures that carry their rows open from the sentence; when none of them
	// can be found there, the plain row of figures is drawn here instead.
	let unplaced = $state(false);
	const inSentence = $derived(!!out && out.kind === "numbers" && !!out.series && Object.keys(out.series).length > 0 && !unplaced);
</script>

{#if out && inSentence}
	<ShowSeries {out} {working} {onOpenRows} onUnplaced={() => (unplaced = true)} />
{:else if kind !== "choices" && (out || (drawing && kind !== "series"))}
	<figure class="show" aria-busy={drawing}>
		{#if title}
			<figcaption class="title">{title}</figcaption>
		{/if}

		{#if !out}
			<Drawing short={kind === "numbers"} />
		{:else if isKitMark(out.mark)}
			<ShowMark out={{ ...out, mark: out.mark }} {onOpenRows} />
		{:else if out.kind === "chart"}
			{#await import("./ShowChart.svelte")}
				<Drawing />
			{:then { default: ShowChart }}
				<ShowChart {columns} {rows} />
			{/await}
		{:else if out.kind === "numbers" && rows[0]}
			<ShowNumbers {columns} row={rows[0]} />
		{:else if out.kind === "table"}
			{#await import("./ShowTable.svelte")}
				<Drawing />
			{:then { default: ShowTable }}
				<ShowTable {columns} {rows} more={!!out.more} />
			{/await}
		{:else if out.kind === "map"}
			{#await import("./ShowMap.svelte")}
				<Drawing />
			{:then { default: ShowMap }}
				<ShowMap {rows} />
			{/await}
		{:else if out.kind === "timeline"}
			<ShowMark out={{ ...out, mark: "timeline" }} {onOpenRows} />
		{/if}

		{#if foot && out}
			<div class="source">
				<span>{out.kind === "numbers" ? "From your records" : `From ${rows.length === 1 ? "1 row" : `${rows.length} rows`} of your records`}</span>
				{#if out.ref && onOpenRows && out.kind !== "table"}
					<button type="button" onclick={() => onOpenRows(out.ref!)}>See the rows</button>
				{/if}
			</div>
		{/if}
	</figure>
{/if}

<style>
	.show {
		margin: 1.25rem 0 1.5rem;
		min-width: 0;
	}
	.title {
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 1.125rem;
		line-height: 1.35;
		color: var(--color-foreground);
		margin-bottom: 0.5rem;
	}
	.source {
		display: flex;
		flex-wrap: wrap;
		gap: 0.25rem 0.75rem;
		margin-top: 0.5rem;
		font-family: var(--font-sans);
		font-size: 0.75rem;
		color: var(--color-foreground-muted);
	}
	.source button {
		all: unset;
		cursor: pointer;
		color: var(--color-primary);
	}
</style>
