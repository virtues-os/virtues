<script lang="ts">
	/**
	 * A card led by one large figure: a total, a heart rate, a temperature.
	 * A short note sits under the figure ("Refund", "Overcast"), and the rest
	 * of the record follows as label and value lines.
	 */
	import type { Fact } from "./format";
	import Panel from "./Panel.svelte";

	let {
		label,
		figure,
		note = null,
		lines = [],
	}: { label: string; figure: string | null; note?: string | null; lines?: (Fact | null)[] } = $props();
	const shown = $derived(lines.filter((l): l is Fact => !!l && !!l.value));
</script>

<Panel {label}>
	{#if figure || note}
		<div class="figure" class:alone={!shown.length}>
			{#if figure}<span class="value">{figure}</span>{/if}
			{#if note}<span class="note">{note}</span>{/if}
		</div>
	{/if}
	{#if shown.length}
		<dl class="lines">
			{#each shown as l (l.label)}
				<div>
					<dt>{l.label}</dt>
					<dd>{#if l.href}<a href={l.href} target="_blank" rel="noopener noreferrer">{l.value}</a>{:else}{l.value}{/if}</dd>
				</div>
			{/each}
		</dl>
	{/if}
</Panel>

<style>
	.figure {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.35rem;
		padding: 2rem 1.4rem 1.6rem;
		border-bottom: 1px dashed var(--color-border);
	}
	.figure.alone {
		border-bottom: 0;
	}
	.value {
		font-family: var(--font-serif);
		font-size: 2.75rem;
		line-height: 1;
		color: var(--color-foreground);
		font-variant-numeric: lining-nums;
		text-align: center;
	}
	.note {
		font-size: 0.85rem;
		color: var(--color-foreground-muted);
	}
	.lines {
		margin: 0;
		padding: 0.6rem 1.4rem 1rem;
	}
	.lines div {
		display: flex;
		justify-content: space-between;
		gap: 1.5rem;
		padding: 0.55rem 0;
		font-size: 0.9rem;
	}
	.lines div + div {
		border-top: 1px solid var(--color-border);
	}
	dt {
		color: var(--color-foreground-subtle);
		flex: none;
	}
	dd {
		margin: 0;
		color: var(--color-foreground);
		text-align: right;
		overflow-wrap: anywhere;
	}
	a {
		color: var(--color-primary);
		text-decoration: none;
	}
	a:hover {
		text-decoration: underline;
	}
</style>
