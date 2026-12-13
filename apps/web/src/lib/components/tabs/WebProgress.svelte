<script lang="ts">
	/**
	 * WebProgress: how far a web page's load has come, as a 2px line in the
	 * accent along the main header's rule. It shows only once a load has
	 * taken SHOW_AFTER_MS, so a fast page never flashes it. Between the core's
	 * readings it creeps on toward the end on its own; when the load ends it
	 * runs to the edge and fades. It moves only while a page loads.
	 */
	import { untrack } from "svelte";
	import { webPages } from "$lib/stores/webPages.svelte";

	let { id }: { id: string } = $props();

	const SHOW_AFTER_MS = 150;
	/** Where the line creeps toward with no reading, and how often it steps. */
	const CREEP_TO = 0.88;
	const CREEP_MS = 320;
	/** The run to the edge, then the fade (the CSS below uses the same). */
	const FILL_MS = 200;
	const FADE_MS = 200;

	const loading = $derived(!!webPages.get(id)?.loading);
	const reading = $derived(webPages.progress[id] ?? 0);

	let shown = $state(false);
	let crept = $state(0);
	let ending = $state(false);
	let fading = $state(false);
	let endTimers: ReturnType<typeof setTimeout>[] = [];

	const width = $derived(ending ? 1 : Math.max(crept, reading * 0.98, 0.08));

	$effect(() => {
		const on = loading;
		return untrack(() => (on ? start() : end()));
	});

	function start(): () => void {
		for (const t of endTimers) clearTimeout(t);
		endTimers = [];
		ending = false;
		fading = false;
		if (!shown) crept = 0;
		let creep: ReturnType<typeof setInterval> | undefined;
		const wait = setTimeout(
			() => {
				shown = true;
				creep = setInterval(() => (crept += (CREEP_TO - Math.max(crept, reading)) * 0.07), CREEP_MS);
			},
			shown ? 0 : SHOW_AFTER_MS,
		);
		return () => {
			clearTimeout(wait);
			clearInterval(creep);
		};
	}

	function end(): void {
		if (!shown) return;
		ending = true;
		endTimers = [
			setTimeout(() => (fading = true), FILL_MS),
			setTimeout(() => {
				shown = false;
				ending = false;
				fading = false;
				crept = 0;
			}, FILL_MS + FADE_MS),
		];
	}
</script>

{#if shown}
	<div class="web-progress" class:fading style:transform="scaleX({width})" aria-hidden="true"></div>
{/if}

<style>
	.web-progress {
		/* It fills its rail: WebBar's .progress-rail, over the header's rule. */
		position: absolute;
		inset: 0;
		background: var(--color-primary);
		transform-origin: 0 50%;
		pointer-events: none;
		transition:
			transform 200ms var(--ease-premium),
			opacity 200ms var(--ease-premium);
		animation: web-progress-in var(--motion-enter) var(--ease-premium);
	}

	.web-progress.fading {
		opacity: 0;
	}

	@keyframes web-progress-in {
		from {
			opacity: 0;
		}
	}

	/* The line keeps saying how far the load is; it jumps instead of gliding. */
	@media (prefers-reduced-motion: reduce) {
		.web-progress {
			transition: opacity 200ms var(--ease-premium);
		}
	}
</style>
