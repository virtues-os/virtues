<script lang="ts">
	/**
	 * The animated gradients style: a field of color from
	 * lib/backgrounds/animatedGradients.ts that drifts slowly under a film
	 * grain, drawn in the shared canvas (DrawnField).
	 */
	import { drawAnimatedGradient } from "$lib/backgrounds/animatedGradients";
	import type { AnimatedGradientParams, Appearance } from "$lib/backgrounds/resolve";
	import DrawnField from "./DrawnField.svelte";

	let { params, appearance }: { params: AnimatedGradientParams; appearance: Appearance } = $props();

	const dark = $derived(appearance === "dark");
	const draw = $derived((ctx: CanvasRenderingContext2D, w: number, h: number, t: number) => drawAnimatedGradient(ctx, w, h, params, dark, t));
</script>

<!-- Under Reduce motion the field shows its first frame, the same still as its thumbnail. -->
<DrawnField {draw} stillAt={0} {dark} />
