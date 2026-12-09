<script lang="ts" module>
	/** A chip on a row: what it says, and whether your server guessed it. */
	export interface RowChip {
		/** What the chip is, for removing a guess: `home`, `minutes`, `person`, or a read one. */
		kind: 'when' | 'priority' | 'minutes' | 'home' | 'person';
		icon: string;
		label: string;
		color?: string | null;
		guessed?: boolean;
	}
	export interface Row {
		key: string;
		title: string;
		chips: RowChip[];
		/** You left it out: it stays listed, faded, and is not added. */
		left: boolean;
	}
</script>

<script lang="ts">
	/**
	 * New task's several at once: one row a line, each the task that line
	 * will add, with the chips read from it and the ones your server guessed
	 * (outlined). A guessed chip's menu removes it. The button at the end of
	 * a row leaves that task out, and again puts it back.
	 */
	import CreateChip from '$lib/components/create/CreateChip.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import MenuItem from '$lib/components/MenuItem.svelte';

	let {
		rows,
		onLeave,
		onDropGuess,
	}: {
		rows: Row[];
		/** Leave a row out, or put it back. */
		onLeave: (key: string) => void;
		onDropGuess: (key: string, kind: RowChip['kind']) => void;
	} = $props();
</script>

<ul class="rows" aria-label="Tasks to add">
	{#each rows as row (row.key)}
		<li class="row" class:left={row.left}>
			<span class="dot" aria-hidden="true"></span>
			<div class="main">
				<span class="title">{row.title}</span>
				{#each row.chips as chip (chip.kind)}
					{#if chip.guessed && !row.left}
						<CreateChip icon={chip.icon} label={chip.label} color={chip.color ?? null} guessed>
							{#snippet menu({ close })}
								<MenuItem
									role="menuitemcheckbox"
									icon={chip.icon}
									checked
									label={chip.label}
									onclick={() => {
										onDropGuess(row.key, chip.kind);
										close();
									}}
								/>
							{/snippet}
						</CreateChip>
					{:else}
						<span class="chip">
							<span class="icon" style={chip.color ? `color: ${chip.color}` : undefined}><Icon icon={chip.icon} width="14" height="14" aria-hidden="true" /></span>
							{chip.label}
						</span>
					{/if}
				{/each}
			</div>
			<button
				type="button"
				class="leave"
				aria-label={row.left ? `Put back ${row.title}` : `Leave out ${row.title}`}
				title={row.left ? 'Put back' : 'Leave out'}
				onclick={() => onLeave(row.key)}
			>
				<Icon icon={row.left ? 'mynaui:undo' : 'mynaui:x'} width="14" height="14" aria-hidden="true" />
			</button>
		</li>
	{/each}
</ul>

<style>
	.rows {
		display: flex;
		flex-direction: column;
		gap: 4px;
		margin: 0;
		padding: 12px 0 0;
		border-top: 1px solid var(--color-border);
		list-style: none;
	}
	/* The circle, the task with its chips (wrapping under the title when
	   they do not fit), and the button, which stays on the first line. */
	.row {
		display: flex;
		align-items: flex-start;
		gap: 12px;
		padding: 4px 0;
		transition: opacity var(--motion-state) var(--ease-premium);
	}
	.row.left {
		opacity: 0.4;
	}
	.row.left .title {
		text-decoration: line-through;
	}
	/* The open circle a task wears in a list. */
	.dot {
		flex: none;
		margin-top: 6px;
		width: 16px;
		height: 16px;
		border: 1px solid var(--color-border-strong);
		border-radius: var(--radius-full);
	}
	.main {
		display: flex;
		flex: 1 1 auto;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}
	.title {
		min-width: 0;
		margin-right: 4px;
		font-size: var(--text-body);
		line-height: 28px;
		color: var(--color-foreground);
	}
	/* A read chip, as a set CreateChip looks, with nothing to open. */
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: 28px;
		padding: 0 12px;
		border-radius: var(--radius-full);
		background: var(--fill-bg);
		font-size: var(--text-small);
		color: var(--color-foreground);
	}
	.leave {
		display: grid;
		place-items: center;
		flex: none;
		width: 28px;
		height: 28px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-full);
		background: transparent;
		color: var(--color-foreground-subtle);
		cursor: pointer;
		opacity: 0;
		transition:
			opacity var(--motion-hover-out) var(--ease-premium),
			background-color var(--motion-hover-out) var(--ease-premium);
	}
	.icon {
		display: inline-flex;
	}
	.row:hover .leave,
	.row.left .leave,
	.leave:focus-visible {
		opacity: 1;
		transition-duration: var(--motion-hover-in);
	}
	.leave:hover,
	.leave:focus-visible {
		background: var(--hover-bg);
		color: var(--color-foreground);
		outline: none;
	}
	/* No hover on a touch screen: the button is always there. */
	@media (hover: none) {
		.leave {
			opacity: 1;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.row,
		.leave {
			transition: none;
		}
	}
</style>
