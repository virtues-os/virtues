<script lang="ts">
	/**
	 * The ASCII style, moving: a scene from lib/backgrounds/ascii.ts drawn as
	 * characters in the shared canvas (DrawnField), in the current theme's ink.
	 * The aquarium is a world that moves on between frames, so it has its own
	 * component.
	 */
	import { ASCII_STILL_AT, asciiOpacity, drawAscii } from "$lib/backgrounds/ascii";
	import type { AsciiParams, Appearance } from "$lib/backgrounds/resolve";
	import AquariumField from "./AquariumField.svelte";
	import DrawnField from "./DrawnField.svelte";

	let { params, appearance }: { params: AsciiParams; appearance: Appearance } = $props();

	const draw = $derived((ctx: CanvasRenderingContext2D, w: number, h: number, t: number, ink: string, dark: boolean) =>
		drawAscii(ctx, w, h, params, t, ink, asciiOpacity(dark)),
	);
</script>

{#if params.scene === "aquarium"}
	<AquariumField {params} {appearance} />
{:else}
	<DrawnField {draw} stillAt={ASCII_STILL_AT / params.speed} dark={appearance === "dark"} />
{/if}
