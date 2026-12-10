<!--
	Chip.svelte

	A small pill: a filter you pick, a step you take, a link to somewhere, or
	a plain label.

	One element per job, chosen by the props given:
	- `href`: a link, in the accent because it is pressable. An `onclick` with
	  it runs first, so a view can open an in-app route in a tab.
	- `onclick` alone: a button. With `selected` it is a filter in a row of
	  filters, and says so through `aria-pressed`.
	- `onclick` with `variant`: a step that does something when pressed, such
	  as a next step under a chat reply. `primary` is the main one of its row,
	  filled with ink like `Button`'s primary; `secondary` has an edge.
	- neither: a label on the fill, read and never pressed.

	Selected is the selected wash (`--active-bg`), never weight or the accent:
	design.md, "Grays" and "Type".
-->
<script lang="ts">
	import type { Snippet } from 'svelte';

	let {
		selected = false,
		variant,
		disabled = false,
		href,
		onclick,
		children,
	}: {
		selected?: boolean;
		/** Makes the chip a step. At most one `primary` in a row. */
		variant?: 'primary' | 'secondary';
		disabled?: boolean;
		href?: string;
		onclick?: (e: MouseEvent) => void;
		children: Snippet;
	} = $props();
</script>

{#if href}
	<a class="chip link" {href} {onclick}>{@render children()}</a>
{:else if onclick && variant}
	<button type="button" class="chip step" data-variant={variant} {disabled} {onclick}>
		{@render children()}
	</button>
{:else if onclick}
	<button type="button" class="chip filter" class:selected aria-pressed={selected} {onclick}>
		{@render children()}
	</button>
{:else}
	<span class="chip label">{@render children()}</span>
{/if}

<style>
	.chip {
		display: inline-flex;
		align-items: center;
		height: 28px;
		box-sizing: border-box;
		padding: 0 12px;
		border: 1px solid transparent;
		border-radius: var(--radius-full);
		font: inherit;
		font-size: var(--text-small);
		line-height: 1;
		white-space: nowrap;
		text-decoration: none;
	}

	.filter {
		border-color: var(--color-border);
		background: none;
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition:
			background var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}

	.filter:hover:not(.selected) {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}

	.filter.selected {
		border-color: transparent;
		background: var(--active-bg);
		color: var(--color-foreground);
	}

	.filter:active {
		background: var(--press-bg);
	}

	/* A chip you can press gives under the press, as a key does. */
	.filter:active,
	.step:active:not(:disabled) {
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press);
	}

	.step {
		cursor: pointer;
		transition:
			background var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}

	.step:disabled {
		opacity: 0.5;
		cursor: not-allowed;
	}

	/* The same ink fill and steps as Button's primary. */
	.step[data-variant='primary'] {
		background: var(--color-foreground);
		color: var(--color-surface);
	}

	.step[data-variant='primary']:hover:not(:disabled) {
		background: color-mix(in srgb, var(--color-foreground) 86%, var(--color-surface));
	}

	.step[data-variant='primary']:active:not(:disabled) {
		background: color-mix(in srgb, var(--color-foreground) 78%, var(--color-surface));
	}

	/* The strong edge: on Dark the plain border is too close to the page for
	   a pill that stands alone under a reply. */
	.step[data-variant='secondary'] {
		border-color: var(--color-border-strong);
		background: none;
		color: var(--color-foreground-muted);
	}

	.step[data-variant='secondary']:hover:not(:disabled) {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}

	.step[data-variant='secondary']:active:not(:disabled) {
		background: var(--press-bg);
	}

	.link {
		background: var(--fill-bg);
		color: var(--color-primary);
	}

	.link:hover {
		color: var(--color-primary-hover);
	}

	.label {
		background: var(--fill-bg);
		color: var(--color-foreground-muted);
	}

	@media (prefers-reduced-motion: reduce) {
		.filter,
		.step {
			transition: none;
		}
	}
</style>
