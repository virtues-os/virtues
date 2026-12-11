<script lang="ts">
	/**
	 * A record's figures as a grid of cells under thin rules: a small label over
	 * a serif value. Shared by every record view, so a length or a count reads
	 * the same on each.
	 */
	import type { Fact } from "./format";

	let { facts }: { facts: (Fact | null)[] } = $props();
	const shown = $derived(facts.filter((f): f is Fact => !!f && !!f.value));
</script>

{#if shown.length}
	<dl class="facts">
		{#each shown as f (f.label)}
			<div>
				<dt>{f.label}</dt>
				<dd>
					{#if f.href}<a href={f.href} target="_blank" rel="noopener noreferrer">{f.value}</a>{:else}{f.value}{/if}
				</dd>
			</div>
		{/each}
	</dl>
{/if}

<style>
	.facts {
		margin: 0;
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(9.5rem, 1fr));
		column-gap: 1.5rem;
	}
	.facts div {
		display: flex;
		flex-direction: column;
		gap: 0.3rem;
		padding: 0.85rem 0;
		border-top: 1px solid var(--color-border);
		min-width: 0;
	}
	dt {
		font-size: 0.8rem;
		color: var(--color-foreground-subtle);
	}
	dd {
		margin: 0;
		font-family: var(--font-serif);
		font-size: 1.3rem;
		line-height: 1.2;
		color: var(--color-foreground);
		font-variant-numeric: lining-nums;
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
