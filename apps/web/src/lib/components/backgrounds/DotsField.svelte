<script lang="ts">
	/**
	 * The dots style, moving: a scene from lib/backgrounds/dots.ts drawn as
	 * halftone in the shared canvas (DrawnField), in the current theme's ink.
	 */
	import { DOTS_STILL_AT, drawDots, dotsOpacity } from "$lib/backgrounds/dots";
	import type { Appearance, DotsParams } from "$lib/backgrounds/resolve";
	import DrawnField from "./DrawnField.svelte";

	let { params, appearance }: { params: DotsParams; appearance: Appearance } = $props();

	const draw = $derived((ctx: CanvasRenderingContext2D, w: number, h: number, t: number, ink: string, dark: boolean) =>
		drawDots(ctx, w, h, params, t, ink, dotsOpacity(dark), dark),
	);
</script>

<DrawnField {draw} stillAt={DOTS_STILL_AT / params.speed} dark={appearance === "dark"} />
