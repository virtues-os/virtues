<script lang="ts">
	/**
	 * The gradients style: soft fields of color under a fine grain
	 * (lib/backgrounds/gradients.ts). It never moves, so it draws once for a
	 * size, a theme and a picture, and does not use DrawnField.
	 */
	import { drawGradient } from "$lib/backgrounds/gradients";
	import type { Appearance, GradientParams } from "$lib/backgrounds/resolve";

	let { params, appearance }: { params: GradientParams; appearance: Appearance } = $props();

	let canvas = $state<HTMLCanvasElement | null>(null);
	let width = $state(0);
	let height = $state(0);

	$effect(() => {
		if (!canvas || width === 0 || height === 0) return;
		// The canvas's pixels follow its size on screen, up to twice for sharp displays.
		const dpr = Math.min(window.devicePixelRatio || 1, 2);
		canvas.width = Math.round(width * dpr);
		canvas.height = Math.round(height * dpr);
		const ctx = canvas.getContext("2d");
		if (!ctx) return;
		ctx.setTransform(canvas.width / width, 0, 0, canvas.height / height, 0, 0);
		drawGradient(ctx, width, height, params, appearance === "dark", dpr);
	});
</script>

<div class="field" bind:clientWidth={width} bind:clientHeight={height}>
	<canvas bind:this={canvas} aria-hidden="true"></canvas>
</div>

<style>
	.field {
		width: 100%;
		height: 100%;
		pointer-events: none;
	}

	canvas {
		display: block;
		width: 100%;
		height: 100%;
	}
</style>
