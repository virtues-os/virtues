<!--
	ListRow: one row of the list beside a wiki page (DaysList, SubjectsList),
	in the Inbox list's shape: label-size text in a 36px row, the fill under
	it from the list's glide, and a little give under the press. `under` puts
	a second, smaller line beneath, as a search hit's line; `detail` puts a
	quiet word at the far end. `veiled` blurs the row's name, picture and
	word while the veil is on; pointing at the row brings them back.
-->
<script lang="ts">
	import type { Snippet } from "svelte";

	interface Props {
		/** The row's key, for the list to find it: a date or a subject's id. */
		id: string;
		/** The page beside the list is this row's. */
		on?: boolean;
		/** Today, in the accent, or a row with nothing written yet, quieter. */
		tone?: "today" | "quiet" | null;
		onclick: () => void;
		leading?: Snippet;
		children: Snippet;
		under?: Snippet;
		/** A quiet word at the far end, such as what kind of place it is. */
		detail?: string | null;
		/** The veil is on and this row names someone or somewhere. */
		veiled?: boolean;
	}

	let { id, on = false, tone = null, onclick, leading, children, under, detail = null, veiled = false }: Props = $props();
</script>

<button
	type="button"
	class="trow"
	class:on
	class:today={tone === "today"}
	class:quiet={tone === "quiet"}
	class:veiled
	data-row={id}
	aria-current={on ? "page" : undefined}
	{onclick}
>
	{#if leading}<span class="lead">{@render leading()}</span>{/if}
	<span class="main">
		<span class="tt">{@render children()}</span>
		{#if under}<span class="under">{@render under()}</span>{/if}
	</span>
	{#if detail}<span class="trail">{detail}</span>{/if}
</button>

<style>
	.trow {
		display: flex;
		align-items: center;
		gap: 12px;
		width: 100%;
		min-height: 36px;
		padding: 8px 12px;
		box-sizing: border-box;
		border: 0;
		border-radius: var(--radius-lg);
		background: none;
		font: inherit;
		font-size: var(--text-label);
		line-height: 20px;
		text-align: left;
		color: var(--color-foreground);
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			scale var(--motion-release) var(--ease-premium);
	}
	.trow:active {
		scale: 0.99;
		transition-duration: var(--motion-press);
	}
	.trow.on {
		background: var(--active-bg);
	}
	.trow.quiet {
		color: var(--color-foreground-muted);
	}
	/* Today keeps the accent whether or not it has a page yet. */
	.trow.today {
		color: var(--color-primary);
	}

	.lead {
		display: flex;
		flex: none;
	}
	.main {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	.tt,
	.under,
	.trail {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.tt {
		font-variant-numeric: tabular-nums;
	}
	.under {
		font-size: var(--text-caption);
		line-height: 18px;
		color: var(--color-foreground-muted);
	}
	.trail {
		flex: none;
		max-width: 45%;
		font-size: var(--text-caption);
		line-height: 18px;
		color: var(--color-foreground-subtle);
	}

	/* The veil: the words keep their place and lose their shape until the
	   pointer rests on the row. */
	.trow .lead,
	.trow .tt,
	.trow .trail {
		transition: filter var(--motion-hover-out) var(--ease-premium);
	}
	.trow.veiled .lead,
	.trow.veiled .tt,
	.trow.veiled .trail {
		filter: blur(5px);
	}
	.trow.veiled:hover .lead,
	.trow.veiled:hover .tt,
	.trow.veiled:hover .trail {
		filter: none;
		transition-duration: var(--motion-hover-in);
	}

	@media (prefers-reduced-motion: reduce) {
		.trow,
		.trow .lead,
		.trow .tt,
		.trow .trail {
			transition: none;
		}
		.trow:active {
			scale: none;
		}
	}
</style>
