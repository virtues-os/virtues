<!--
	A source's or assistant's mark in its tile: a rounded square with a
	hairline border and the mark in its brand color, or in the text ink when
	it has none (lib/sources/brands.ts). The Sources page, its connect window,
	Setup's Connections and Chats all draw marks with it, so the tile looks
	the same everywhere. It is decoration: the name beside it is what a
	screen reader hears.
-->
<script lang="ts">
	import Icon from '$lib/components/Icon.svelte';
	import type { Mark } from '$lib/sources/brands';

	let {
		mark,
		size = 40,
		class: className = ''
	}: {
		mark: Mark;
		/** The tile's side, in px. The mark is about half of it. */
		size?: 40 | 44;
		class?: string;
	} = $props();
</script>

<span class="mark-tile {className}" style="--tile: {size}px" aria-hidden="true">
	<Icon icon={mark.icon} width={size === 44 ? 22 : 20} style={mark.color ? `color: ${mark.color}` : undefined} />
</span>

<style>
	.mark-tile {
		flex: none;
		width: var(--tile);
		height: var(--tile);
		box-sizing: border-box;
		display: flex;
		align-items: center;
		justify-content: center;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		background: var(--color-background);
		color: var(--color-foreground);
	}
</style>
