<script lang="ts">
	/**
	 * The way back from a Settings page on the phone. It stands in the top
	 * bar's title slot beside the ∴ (`usePhoneTitle`), where a chat shows its
	 * project, so the page's title sits right under the bar the way a chat's
	 * headline does. The whole glass pill is the button.
	 */
	let { label, onclick }: { label: string; onclick: () => void } = $props();
</script>

<button type="button" class="back-chip" aria-label="Back to {label}" {onclick}>
	<svg viewBox="0 0 24 24" aria-hidden="true" width="16" height="16">
		<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.7" d="M15 6l-6 6l6 6" />
	</svg>
	<span class="label">{label}</span>
</button>

<style>
	/* As tall as the bar's pill, and out to its edges through the pill's
	   8px padding, so a tap anywhere on the pill goes back. */
	.back-chip {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		min-width: 0;
		max-width: calc(100% + 16px);
		height: 40px;
		margin: 0 -8px;
		padding: 0 14px 0 10px;
		border: 0;
		border-radius: var(--radius-lg);
		background: transparent;
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-foreground);
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
	}

	.back-chip:active {
		background: color-mix(in srgb, var(--wash-ink) 8%, transparent);
	}

	svg {
		flex: none;
	}

	.label {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
