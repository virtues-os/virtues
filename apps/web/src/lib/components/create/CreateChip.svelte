<script lang="ts">
	/**
	 * One property in a create dialog (New task): a pill with an icon and its
	 * value that opens a picker anchored under it. A set value is a filled
	 * pill; one your server guessed (`guessed`) is an outline in a darker
	 * edge, kept unless you change it; an unset one (a property you are
	 * adding) is a light outline. It
	 * slides up into place when it appears. With no `menu` it is a plain
	 * button, for a property that opens something else (a search).
	 */
	import type { Snippet } from 'svelte';
	import Icon from '$lib/components/Icon.svelte';
	import Popover from '$lib/floating/primitives/Popover.svelte';

	let {
		icon,
		label,
		quiet = false,
		guessed = false,
		color = null,
		open = $bindable(false),
		onclick,
		menu,
		surface = true,
	}: {
		icon: string;
		label: string;
		quiet?: boolean;
		/** Your server filled this in from what you typed. */
		guessed?: boolean;
		/** The icon's own color, such as a project's. */
		color?: string | null;
		open?: boolean;
		onclick?: (e: MouseEvent) => void;
		/** The picker it opens. */
		menu?: Snippet<[{ close: () => void }]>;
		/** False for a picker that draws its own surface (the date picker). */
		surface?: boolean;
	} = $props();
</script>

{#snippet pill(toggle: (e: MouseEvent) => void)}
	<button
		type="button"
		class="chip"
		class:quiet
		class:guessed
		class:open
		title={guessed ? 'Virtues filled this in' : undefined}
		aria-haspopup={menu ? 'menu' : undefined}
		onclick={toggle}
	>
		<span class="icon" style={color ? `color: ${color}` : undefined}><Icon {icon} width="14" /></span>
		<span class="label">{label}</span>
	</button>
{/snippet}

{#if menu}
	<Popover bind:open placement="bottom-start" offset={4}>
		{#snippet trigger({ toggle })}{@render pill(() => toggle())}{/snippet}
		{#snippet children({ close })}
			{#if surface}
				<div class="menu">{@render menu?.({ close })}</div>
			{:else}
				{@render menu?.({ close })}
			{/if}
		{/snippet}
	</Popover>
{:else}
	{@render pill((e) => onclick?.(e))}
{/if}

<style>
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		max-width: 240px;
		height: 28px;
		padding: 0 12px 0 8px;
		border: 1px solid transparent;
		border-radius: var(--radius-full);
		background: var(--fill-bg);
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground);
		cursor: pointer;
		animation: chip-in 160ms var(--ease-premium) both;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			border-color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}
	.chip:hover,
	.chip:focus-visible,
	.chip.open {
		background: var(--active-bg);
		outline: none;
		transition-duration: var(--motion-hover-in);
	}
	.chip:active {
		transform: scale(0.96);
		transition-duration: var(--motion-press);
	}
	.chip.quiet {
		border-color: var(--color-border-strong);
		background: transparent;
		color: var(--color-foreground-muted);
	}
	.chip.guessed {
		border-color: var(--color-foreground-subtle);
		background: transparent;
	}
	.chip.guessed:hover,
	.chip.guessed:focus-visible,
	.chip.guessed.open {
		background: var(--hover-bg);
	}
	.chip.quiet:hover,
	.chip.quiet:focus-visible,
	.chip.quiet.open {
		background: var(--hover-bg);
	}
	@keyframes chip-in {
		from {
			opacity: 0;
			transform: translateY(4px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}
	.icon {
		display: grid;
		place-items: center;
		flex: none;
		color: var(--color-foreground-muted);
	}
	.label {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	/* The picker's surface: the floating shadow, no border. */
	.menu {
		display: flex;
		flex-direction: column;
		min-width: 224px;
		max-height: 320px;
		overflow-y: auto;
		padding: 4px;
		border-radius: var(--radius-lg);
		background: var(--color-background);
		box-shadow: var(--shadow-float);
	}
	@media (prefers-reduced-motion: reduce) {
		.chip {
			animation: none;
			transition: none;
		}
	}
</style>
