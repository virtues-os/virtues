<!--
	One step's page: a title, at most one sentence under it, the step itself,
	then the ways on. Setup and the recovery screens use it. It draws nothing
	of its own; setup.css sets the column and the buttons. Inside Setup's
	sheet the ways on stand at the sheet's bottom right, the main one last,
	so Continue is in the same place on every step.
-->
<script lang="ts">
	import type { Snippet } from "svelte";

	interface Props {
		title?: string;
		/** One sentence. Longer than that belongs in the step itself or nowhere. */
		subtitle?: string;
		children?: Snippet;
		actions?: Snippet;
		/** What comes after this step, said at the left of the ways on. */
		next?: string;
	}

	let { title, subtitle, children, actions, next }: Props = $props();
</script>

<section class="setup-column">
	{#if title}<h1>{title}</h1>{/if}
	{#if subtitle}<p class="setup-lead">{subtitle}</p>{/if}
	{@render children?.()}
	{#if actions}
		<div class="setup-actions setup-ways">
			{#if next}<p class="setup-next">{next}</p>{/if}
			{@render actions()}
		</div>
	{/if}
</section>
