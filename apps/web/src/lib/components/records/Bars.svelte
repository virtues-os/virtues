<script lang="ts">
	/**
	 * A short list of parts of a whole, one bar each: who spoke how much, how
	 * long each stage of sleep ran. The bar is the part's share of the longest
	 * whole the caller gives, so the bars of one list compare to each other.
	 */
	import type { BarItem } from "./format";

	let { items }: { items: BarItem[] } = $props();
</script>

<ul class="bars">
	{#each items as item (item.label)}
		<li>
			<span class="label">{item.label}</span>
			<span class="bar" aria-hidden="true"><span style:width="{Math.round(Math.min(1, Math.max(0, item.share)) * 100)}%"></span></span>
			<span class="value">{item.value}</span>
		</li>
	{/each}
</ul>

<style>
	.bars {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	li {
		display: grid;
		grid-template-columns: minmax(6rem, 10rem) 1fr auto;
		gap: 1rem;
		align-items: center;
		padding: 0.6rem 0;
		border-top: 1px solid var(--color-border);
		font-size: 0.9rem;
	}
	.label {
		color: var(--color-foreground);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.bar {
		height: 6px;
		border-radius: var(--radius-full);
		background: var(--color-surface-elevated);
		overflow: hidden;
	}
	.bar span {
		display: block;
		height: 100%;
		border-radius: var(--radius-full);
		background: var(--color-primary);
	}
	.value {
		font-size: 0.8rem;
		color: var(--color-foreground-subtle);
		font-variant-numeric: tabular-nums;
	}
	@media (max-width: 640px) {
		li {
			grid-template-columns: 1fr auto;
		}
		.bar {
			grid-column: 1 / -1;
			grid-row: 2;
		}
	}
</style>
