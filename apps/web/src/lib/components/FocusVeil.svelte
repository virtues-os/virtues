<script lang="ts" module>
	import { cubicIn, cubicOut } from 'svelte/easing';
	import { reducedMotion } from '$lib/stores/motion.svelte';
	import { timing } from '$lib/utils/transitions';

	/** Handing off to a page: the card drops, the veil fades without its blur moving. */
	const HANDOFF_CARD_MS = 160;
	const HANDOFF_VEIL_MS = 260;

	const still = () => reducedMotion();

	/**
	 * The card fades in on the motion scale's entrance and nothing else moves.
	 * ⌘K opens this many times an hour (design.md, "Should it move at all"),
	 * so it is readable within the first few frames and never makes you wait.
	 */
	export function cardIn(_node: HTMLElement) {
		if (still()) return { duration: 160, css: (t: number) => `opacity: ${t}` };
		return { ...timing('in'), css: (t: number) => `opacity: ${t}` };
	}

	/** The card fades out on the exit. Sinking, it drops away as a page comes up. */
	export function cardOut(_node: HTMLElement, opts: { sinking?: boolean } = {}) {
		if (still()) return { duration: 120, css: (t: number) => `opacity: ${t}` };
		if (opts.sinking) {
			return {
				duration: HANDOFF_CARD_MS,
				easing: cubicIn,
				css: (t: number) => `opacity: ${t}; transform: translateY(${(1 - t) * 18}px) scale(${0.96 + 0.04 * t})`,
			};
		}
		return { ...timing('out'), css: (t: number) => `opacity: ${t}` };
	}
</script>

<script lang="ts">
	/**
	 * The veil a focused card opens over, as ⌘K's search does: the window
	 * behind goes soft under a light tint. The card inside uses `cardIn` and
	 * `cardOut` from this file.
	 *
	 * The veil fades in and out at its full blur. The blur radius does not
	 * animate: growing it repainted the whole window every frame, on a
	 * surface opened many times an hour. The phone and reduced transparency
	 * draw the veil without a blur.
	 */
	import type { Snippet } from 'svelte';
	import type { Action } from 'svelte/action';
	import { portal as toBody } from '$lib/actions/portal';

	let {
		open,
		onBackdrop,
		portal = false,
		sinking = () => false,
		children,
	}: {
		open: boolean;
		/** A click on the veil itself, outside the card. */
		onBackdrop: () => void;
		/** Move the veil to `<body>`, for a host declared inside the page. */
		portal?: boolean;
		/** Read as it closes: true when the card hands off to a page, so the veil only fades. */
		sinking?: () => boolean;
		children: Snippet;
	} = $props();

	/** Moves the veil to `<body>` when `on`, and takes it away with the veil. */
	const lift: Action<HTMLElement, boolean> = (node, on) => {
		if (!on) return;
		const moved = toBody(node);
		return { destroy: () => moved?.destroy?.() };
	};

	function veilIn(_node: HTMLElement) {
		if (still()) return { duration: 160, css: (t: number) => `opacity: ${t}` };
		return { ...timing('in'), css: (t: number) => `opacity: ${t}` };
	}

	/** Svelte runs an outro from t = 1 down to 0. */
	function veilOut(_node: HTMLElement) {
		if (sinking()) return { duration: HANDOFF_VEIL_MS, easing: cubicOut, css: (t: number) => `opacity: ${t}` };
		if (still()) return { duration: 120, css: (t: number) => `opacity: ${t}` };
		return { ...timing('out'), css: (t: number) => `opacity: ${t}` };
	}
</script>

{#if open}
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class="veil" onclick={(e) => e.target === e.currentTarget && onBackdrop()} use:lift={portal} in:veilIn out:veilOut>
		{@render children()}
	</div>
{/if}

<style>
	/* Centred on the window, both ways, with the window's air on both sides. */
	.veil {
		position: fixed;
		inset: 0;
		display: flex;
		align-items: center;
		justify-content: center;
		padding: 16px var(--window-air);
		z-index: var(--z-modal);
		/* The veil's shade over the tint dims the window a little. */
		background:
			linear-gradient(var(--veil-shade), var(--veil-shade)),
			color-mix(in srgb, var(--color-background) 28%, transparent);
		backdrop-filter: blur(4px) saturate(0.9);
		-webkit-backdrop-filter: blur(4px) saturate(0.9);
	}

	@media (prefers-reduced-transparency: reduce) {
		.veil {
			backdrop-filter: none;
			-webkit-backdrop-filter: none;
			background: color-mix(in srgb, var(--color-background) 70%, transparent);
		}
	}

	@media (hover: none) {
		.veil {
			/* Clears the notch on top, and at the bottom the home indicator and
			   the keyboard this raises the moment it opens. `--keyboard-inset`
			   is 0 anywhere there isn't one. */
			align-items: flex-start;
			padding: max(6vh, env(safe-area-inset-top)) 16px
				max(16px, env(safe-area-inset-bottom), var(--keyboard-inset, 0px));
			background: rgba(0, 0, 0, 0.4);
			backdrop-filter: none;
			-webkit-backdrop-filter: none;
		}
	}
</style>
