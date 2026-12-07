<script lang="ts" generics="T extends string">
	/**
	 * A row of tabs drawn as fully rounded pills: the chosen one sits on a
	 * soft fill, the rest are muted text that takes the hover fill. For
	 * choosing what a list shows: a project's kinds (All, Tasks, Records,
	 * Story) and the Projects page's Active and Archived.
	 *
	 * Left and Right move the choice, as in a tablist. A setting's few
	 * options, seen side by side with the pick sliding between them, are
	 * `Segmented` instead.
	 */
	let {
		value,
		options,
		label,
		onchange,
	}: {
		value: T;
		options: readonly { value: T; label: string }[];
		/** The row's accessible name. */
		label: string;
		onchange: (value: T) => void;
	} = $props();

	function onkeydown(e: KeyboardEvent) {
		const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
		if (!step) return;
		e.preventDefault();
		const i = options.findIndex((o) => o.value === value);
		const next = options[(Math.max(i, 0) + step + options.length) % options.length];
		onchange(next.value);
		const row = e.currentTarget as HTMLElement;
		queueMicrotask(() => row.querySelector<HTMLElement>('[aria-selected="true"]')?.focus());
	}
</script>

<div class="pill-tabs" role="tablist" aria-label={label} tabindex="-1" {onkeydown}>
	{#each options as o (o.value)}
		<button
			type="button"
			role="tab"
			class="pill"
			aria-selected={value === o.value}
			tabindex={value === o.value ? 0 : -1}
			onclick={() => onchange(o.value)}>{o.label}</button
		>
	{/each}
</div>

<style>
	.pill-tabs {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px;
		min-width: 0;
		outline: none;
	}
	.pill {
		height: 24px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-full);
		background: transparent;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.pill:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	.pill[aria-selected='true'] {
		background: var(--fill-bg);
		color: var(--color-foreground);
	}
	@media (prefers-reduced-motion: reduce) {
		.pill {
			transition: none;
		}
	}
</style>
