<script lang="ts">
	/**
	 * The + at the end of a create dialog's chips: a light round outline that
	 * opens a menu of the properties not set yet. `anchor` is the element a
	 * search opened from the menu sits under.
	 */
	import type { Snippet } from 'svelte';
	import Icon from '$lib/components/Icon.svelte';
	import Popover from '$lib/floating/primitives/Popover.svelte';

	let {
		label,
		open = $bindable(false),
		anchor = $bindable(null),
		items,
	}: {
		/** What the menu adds, for a screen reader: "Add a date, duration, priority, project or link". */
		label: string;
		open?: boolean;
		anchor?: HTMLElement | null;
		/** The menu's entries. */
		items: Snippet<[{ close: () => void }]>;
	} = $props();
</script>

<span class="anchor" bind:this={anchor}>
	<Popover bind:open placement="bottom-start" offset={4}>
		{#snippet trigger({ toggle })}
			<button type="button" class="plus" class:open aria-label={label} title="Add a property" aria-haspopup="menu" onclick={() => toggle()}>
				<Icon icon="mynaui:plus" width="14" height="14" aria-hidden="true" />
			</button>
		{/snippet}
		{#snippet children({ close })}
			<div class="menu">{@render items({ close })}</div>
		{/snippet}
	</Popover>
</span>

<style>
	.anchor {
		display: inline-flex;
	}
	.plus {
		display: grid;
		place-items: center;
		width: 28px;
		height: 28px;
		padding: 0;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-full);
		background: transparent;
		color: var(--color-foreground-subtle);
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}
	.plus:hover,
	.plus:focus-visible,
	.plus.open {
		background: var(--hover-bg);
		color: var(--color-foreground-muted);
		outline: none;
		transition-duration: var(--motion-hover-in);
	}
	.plus:active {
		transform: scale(0.96);
		transition-duration: var(--motion-press);
	}
	/* The picker's surface, as a chip's menu draws it. */
	.menu {
		display: flex;
		flex-direction: column;
		min-width: 200px;
		padding: 4px;
		border-radius: var(--radius-lg);
		background: var(--color-background);
		box-shadow: var(--shadow-float); /* design-ok: a floating menu, as CreateChip's */
	}
	@media (prefers-reduced-motion: reduce) {
		.plus {
			transition: none;
		}
	}
</style>
