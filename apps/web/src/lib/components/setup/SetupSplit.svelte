<!--
	The one layout of a Setup step that asks for a choice: the options on the
	left (SetupChoices), and on the right what goes with the picked one: its
	command, its form, its picture or the reason it is not recommended. The
	right side changes as the pick does and is announced politely. In a
	narrow sheet the right side comes under the options.
-->
<script lang="ts">
	import type { Snippet } from "svelte";

	let { choices, detail }: { choices: Snippet; detail: Snippet } = $props();
</script>

<div class="split">
	<div class="split-choices">{@render choices()}</div>
	<div class="split-detail" aria-live="polite">{@render detail()}</div>
</div>

<style>
	.split {
		container-type: inline-size;
		display: grid;
		grid-template-columns: var(--setup-split);
		gap: var(--setup-split-gap);
		align-items: start;
	}
	.split-detail > :global(:last-child) {
		margin-bottom: 0;
	}
	@container (max-width: 720px) {
		.split-choices,
		.split-detail {
			grid-column: 1 / -1;
		}
	}
</style>
