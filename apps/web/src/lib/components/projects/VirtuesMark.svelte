<script lang="ts">
	/**
	 * The small star that marks what your server did on a project's page: a
	 * row Smart folder added, a task it suggested, a task it checked off. It
	 * is the one mark for all three, in the primary color. `label` names it
	 * for screen readers; without one it is decoration beside words that
	 * say the same.
	 */
	let { label, size = 12 }: { label?: string; size?: number } = $props();
</script>

<svg
	class="mark"
	width={size}
	height={size}
	viewBox="0 0 14 14"
	role={label ? 'img' : undefined}
	aria-label={label}
	aria-hidden={label ? undefined : 'true'}
>
	<path d="M7 1.5 8.4 5.6 12.5 7 8.4 8.4 7 12.5 5.6 8.4 1.5 7 5.6 5.6Z" />
</svg>

<style>
	.mark {
		flex: none;
		fill: var(--color-primary);
	}
</style>
