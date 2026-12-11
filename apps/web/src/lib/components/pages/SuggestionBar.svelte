<!--
	SuggestionBar: Accept and Reject for the proposal the caret is in
	(lib/document/suggestions.ts), under it; ⌘⌥Enter and ⌘⌥Backspace do the
	same from the keyboard. With more than one proposal on the page, the same
	for all of them.
-->
<script lang="ts">
	import Button from "$lib/components/Button.svelte";
	import { FloatingContent, type VirtualAnchor } from "$lib/floating";

	interface Props {
		position: { x: number; y: number };
		/** How many proposals the page holds. */
		count: number;
		onAccept: () => void;
		onReject: () => void;
		onAcceptAll: () => void;
		onRejectAll: () => void;
	}

	let { position, count, onAccept, onReject, onAcceptAll, onRejectAll }: Props = $props();

	const virtualAnchor = $derived<VirtualAnchor>({ x: position.x, y: position.y, width: 0, height: 0 });
</script>

<FloatingContent
	anchor={virtualAnchor}
	options={{ placement: "bottom-start", offset: 8, flip: true, shift: true, padding: 8 }}
	class="suggestion-bar-container"
>
	<div class="suggestion-bar" role="toolbar" aria-label="Suggested edit" tabindex="-1" data-print="hide" onmousedown={(e) => e.preventDefault()}>
		<Button variant="secondary" icon="mynaui:check" onclick={onAccept}>Accept</Button>
		<Button variant="ghost" icon="mynaui:x" onclick={onReject}>Reject</Button>
		{#if count > 1}
			<span class="sep"></span>
			<Button variant="ghost" onclick={onAcceptAll}>Accept all</Button>
			<Button variant="ghost" onclick={onRejectAll}>Reject all</Button>
		{/if}
	</div>
</FloatingContent>

<style>
	:global(.suggestion-bar-container) {
		--z-floating: calc(var(--z-overlay) + 2);
		padding: 0;
		background: transparent;
		border: none;
		box-shadow: none;
	}

	.suggestion-bar {
		display: flex;
		align-items: center;
		gap: 4px;
		padding: 4px;
		border: 1px solid var(--color-border-subtle, var(--color-border));
		border-radius: var(--card-radius);
		background: var(--color-surface);
		box-shadow: var(--shadow-float);
	}

	.sep {
		width: 1px;
		align-self: stretch;
		margin: 4px;
		background: var(--color-border-subtle, var(--color-border));
	}
</style>
