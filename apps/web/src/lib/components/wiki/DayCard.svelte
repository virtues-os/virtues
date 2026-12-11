<!--
	DayCard: the ground a day page sets a figure on. A white sheet with a
	hairline, on a quiet outer ground with its own hairline. A map, a chart,
	a table and the day line use it, so every figure on the page stands apart
	from the prose the same way.

	`flush` is for a figure that fills the sheet to its edge (a map).
-->
<script lang="ts">
	import type { Snippet } from "svelte";

	let { children, flush = false }: { children: Snippet; flush?: boolean } = $props();
</script>

<div class="day-card"><div class="sheet" class:flush>{@render children()}</div></div>

<style>
	.day-card {
		padding: 0.375rem;
		border: 1px solid var(--color-border-subtle);
		border-radius: var(--radius-xl);
		background: var(--color-surface-elevated);
	}

	.sheet {
		padding: 0.75rem 1rem;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-md);
		background: var(--color-surface);
		overflow: hidden;
	}

	.sheet.flush {
		padding: 0;
	}
</style>
