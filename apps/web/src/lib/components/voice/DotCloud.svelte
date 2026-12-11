<script lang="ts">
	/**
	 * Live mode's dot cloud on a canvas (`$lib/voice/cloud.ts` draws it).
	 * The phase, steps and lines change a few times a second and come in as
	 * props; the levels change every frame and are read straight from
	 * `levels`, so a frame never passes through Svelte.
	 */
	import { onMount } from "svelte";
	import { LIVE, runCloud, type CloudInput, type CloudPhase, type Density } from "$lib/voice/cloud";
	import { levels } from "$lib/voice/voice.svelte";

	let {
		phase,
		steps,
		spoken,
		words,
		reduced,
		density = LIVE,
	}: {
		phase: CloudPhase;
		steps: CloudInput["steps"];
		spoken: CloudInput["spoken"];
		words: number;
		reduced: boolean;
		/** Read once, when the canvas mounts. */
		density?: Density;
	} = $props();

	let canvas: HTMLCanvasElement;

	onMount(() =>
		runCloud(canvas, () => ({ phase, steps, spoken, words, reduced, mic: levels.mic, out: levels.out }), density),
	);
</script>

<canvas bind:this={canvas} class="dot-cloud" aria-hidden="true"></canvas>

<style>
	.dot-cloud {
		display: block;
		width: 100%;
		height: 100%;
	}
</style>
