<!--
	The recovery screens' mark for "waiting on your server": three dots that
	brighten in turn. LoadingState is the app's spinner for a pane waiting on
	its data; these screens wait on the server itself, so they keep this mark.
-->
<div class="waiting" aria-hidden="true">
	<svg viewBox="0 0 24 24" width="40" height="40">
		<circle cx="4.5" cy="18" r="2.85" />
		<circle cx="19.5" cy="18" r="2.85" />
		<circle cx="12" cy="5" r="2.85" />
	</svg>
</div>

<style>
	/* At the column's start, with the title and text above it. */
	.waiting {
		display: flex;
		padding: 24px 0;
	}
	.waiting circle {
		fill: var(--color-foreground);
		animation: seek 1.4s var(--ease-premium) infinite;
	}
	.waiting circle:nth-child(2) {
		animation-delay: 0.18s;
	}
	.waiting circle:nth-child(3) {
		animation-delay: 0.36s;
	}
	@keyframes seek {
		0%,
		100% {
			opacity: 0.25;
		}
		40% {
			opacity: 1;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.waiting circle {
			animation: none;
			opacity: 0.6;
		}
	}
</style>
