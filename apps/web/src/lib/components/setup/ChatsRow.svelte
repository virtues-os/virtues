<!--
	One row of Chats' framed list: the assistant's mark (MarkTile), its name
	and one line under it, the row's action at the right when it has one,
	and a chevron that opens a line or two of detail. StepChats draws ChatGPT and Claude with it, and
	LocalAgentImport draws Hermes Agent and OpenClaw.

	The chevron is the row's only toggle, and its hit area covers the whole
	row (the ::after below), so a tap anywhere on the row opens the detail.
	The action sits above that area, so pressing it never toggles the row.
	`below` holds lines that are always shown, such as an import's progress.
	On a narrow row, such as on a phone, the action moves under the words so
	the line keeps the row's width.
-->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import MarkTile from '$lib/components/sources/MarkTile.svelte';
	import type { Mark } from '$lib/sources/brands';

	let {
		id,
		mark,
		name,
		line,
		delay = 0,
		action,
		detail,
		below
	}: {
		/** Unique on the page; names the detail for `aria-controls`. */
		id: string;
		mark: Mark;
		name: string;
		line: string;
		/** When the row rises in, in seconds. */
		delay?: number;
		action?: Snippet;
		detail: Snippet;
		below?: Snippet;
	} = $props();

	let open = $state(false);
</script>

<div class="row" style="--row-d: {delay}s">
	<div class="row-head">
		<MarkTile {mark} class="row-mark" />
		<span class="row-words">
			<span class="row-name">{name}</span>
			<span class="row-line">{line}</span>
		</span>
		{#if action}<span class="row-action">{@render action()}</span>{/if}
		<button
			type="button"
			class="row-toggle"
			aria-expanded={open}
			aria-controls="{id}-more"
			aria-label="More about {name}"
			onclick={() => (open = !open)}
		>
			<svg
				class="row-chevron"
				class:is-open={open}
				aria-hidden="true"
				width="16"
				height="16"
				viewBox="0 0 24 24"
				fill="none"
				stroke="currentColor"
				stroke-width="1.5"
				stroke-linecap="round"
				stroke-linejoin="round"><path d="M6 9l6 6 6-6"></path></svg
			>
		</button>
	</div>
	{#if open}
		<div id="{id}-more" class="row-more">{@render detail()}</div>
	{/if}
	{#if below}
		<div class="row-below">{@render below()}</div>
	{/if}
</div>

<style>
	.row {
		container-type: inline-size;
		animation: row-rise 0.5s var(--ease-premium) var(--row-d) backwards;
	}
	.row-head {
		position: relative;
		display: flex;
		align-items: center;
		gap: 12px;
		min-height: 44px;
		padding: 12px 12px 12px 16px;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.row-head:has(.row-toggle:hover) {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.row-head:has(.row-toggle:active) {
		background: var(--press-bg);
		transition-duration: var(--motion-press);
	}
	/* At the top of a row whose line wraps. */
	.row-head :global(.row-mark) {
		align-self: flex-start;
	}
	.row-words {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.row-name {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
	}
	.row-line {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
	}
	/* Above the toggle's hit area. */
	.row-action {
		position: relative;
		z-index: 1;
		flex: none;
	}
	.row-toggle {
		flex: none;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 24px;
		height: 24px;
		margin: 0;
		padding: 0;
		border: 0;
		background: transparent;
		color: var(--color-foreground-subtle);
		cursor: pointer;
	}
	.row-toggle::after {
		content: '';
		position: absolute;
		inset: 0;
	}
	.row-chevron {
		transition: transform 0.25s var(--ease-premium);
	}
	.row-chevron.is-open {
		transform: rotate(180deg);
	}

	/* A narrow row: the words and the chevron on the first line, the action
	   on a line of its own under them. */
	@container (max-width: 440px) {
		.row-head {
			flex-wrap: wrap;
			row-gap: 8px;
		}
		.row-toggle {
			order: 1;
		}
		/* Under the words, past the mark and its gap. */
		.row-action {
			order: 2;
			flex-basis: 100%;
			padding-left: 52px;
		}
	}

	/* In line with the words, past the mark and its gap. */
	.row-more,
	.row-below {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 0 16px 12px 68px;
	}
	.row-more {
		animation: row-rise 0.35s var(--ease-premium) backwards;
	}
	/* Outweighs Setup's margin under every paragraph. */
	.row-more :global(p),
	.row-below :global(p) {
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		text-wrap: pretty;
	}
	/* No weight of its own, so a caller's class on a line sets its color. */
	:where(.row-more, .row-below) :global(p) {
		color: var(--color-foreground-muted);
	}

	@keyframes row-rise {
		from {
			opacity: 0;
			transform: translateY(8px);
		}
		to {
			opacity: 1;
			transform: translateY(0);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.row,
		.row-more {
			animation: none;
		}
		.row-head,
		.row-chevron {
			transition: none;
		}
	}
</style>
