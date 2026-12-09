<script lang="ts">
	/** A titled part of a record view, such as People or Who spoke. */
	import type { Snippet } from "svelte";

	let { title, children }: { title: string; children: Snippet } = $props();
</script>

<section>
	<h2>{title}</h2>
	{@render children()}
</section>

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
	}
	h2 {
		margin: 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 1.35rem;
		color: var(--color-foreground);
	}
</style>
