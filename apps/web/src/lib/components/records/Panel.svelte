<script lang="ts">
	/**
	 * The bordered card a record view puts its main object in: the transcript,
	 * the receipt, the letter. An optional head and foot sit above and below it
	 * on thin rules.
	 */
	import type { Snippet } from "svelte";

	let {
		label,
		head,
		foot,
		children,
	}: { label: string; head?: Snippet; foot?: Snippet; children: Snippet } = $props();
</script>

<section class="panel" aria-label={label}>
	{#if head}<div class="head">{@render head()}</div>{/if}
	{@render children()}
	{#if foot}<div class="foot">{@render foot()}</div>{/if}
</section>

<style>
	.panel {
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-surface);
		overflow: hidden;
	}
	.head,
	.foot {
		display: flex;
		align-items: center;
		justify-content: space-between;
		flex-wrap: wrap;
		gap: 0.25rem 1rem;
		padding: 0.85rem 1.4rem;
		font-size: 0.9rem;
		color: var(--color-foreground);
	}
	.head {
		border-bottom: 1px solid var(--color-border);
	}
	.foot {
		border-top: 1px solid var(--color-border);
		font-size: 0.8rem;
		color: var(--color-foreground-subtle);
	}
	.head :global(a),
	.foot :global(a),
	.foot :global(button) {
		color: var(--color-primary);
		text-decoration: none;
		font-size: 0.85rem;
		background: none;
		border: 0;
		padding: 0.4rem 0;
		cursor: pointer;
		font-family: inherit;
		white-space: nowrap;
	}
	.head :global(a:hover),
	.foot :global(a:hover),
	.foot :global(button:hover) {
		text-decoration: underline;
	}
</style>
