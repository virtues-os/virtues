<script lang="ts">
	/**
	 * The ASCII aquarium, moving: a world from lib/backgrounds/aquarium.js that
	 * steps on between frames, drawn in the shared canvas (DrawnField), which
	 * keeps the motion rules: 20 frames a second at most, none while hidden,
	 * one still frame under Reduce motion. A new size seeds a fresh world. It
	 * paints the desk color itself and takes its ink from the theme.
	 */
	import { createAquarium } from "$lib/backgrounds/aquarium.js";
	import { rgbOf } from "$lib/backgrounds/ascii";
	import type { Appearance } from "$lib/backgrounds/resolve";
	import DrawnField from "./DrawnField.svelte";

	let { appearance }: { params: unknown; appearance: Appearance } = $props();

	/** How far into a fresh world the first frame is: its animals under way. */
	const WARM_UP_S = 6;

	const world = createAquarium();
	let size = "";
	let theme = "";
	let last: number | null = null;

	function draw(ctx: CanvasRenderingContext2D, w: number, h: number, t: number, ink: string, dark: boolean) {
		const desk = getComputedStyle(ctx.canvas).getPropertyValue("--desk").trim() || (dark ? "#141416" : "#f4f4f4");
		// Colors are read back through a canvas, so only when they change.
		const colors = () => ({ dark, bg: rgbOf(desk), ink: rgbOf(ink) });
		const nextSize = `${w}x${h}x${ctx.canvas.width}`;
		const nextTheme = `${dark}/${desk}/${ink}`;
		if (nextSize !== size) {
			size = nextSize;
			theme = nextTheme;
			world.resize(w, h, ctx.canvas.width / w, colors());
			for (let s = 0; s < WARM_UP_S; s += 0.25) world.advance(0.25);
			last = t;
		} else if (nextTheme !== theme) {
			theme = nextTheme;
			world.setColors(colors());
		}
		if (last !== null) world.advance(t - last);
		last = t;
		world.draw(ctx);
	}
</script>

<DrawnField {draw} stillAt={0} dark={appearance === "dark"} />
