<script lang="ts">
	/**
	 * The wash style: a soft tint that rises from the bottom of its layer
	 * and thins out upward (lib/backgrounds/wash.ts). It is a gradient in a
	 * theme color, so it follows Light and Dark with no drawing, and it never
	 * moves.
	 */
	import type { Appearance, WashParams } from "$lib/backgrounds/resolve";

	// `appearance` is part of every renderer's props; the theme tokens already follow it.
	let { params }: { params: WashParams; appearance: Appearance } = $props();
</script>

<div class="wash" style:--wash="var(--wash-{params.tint})" aria-hidden="true"></div>

<style>
	.wash {
		width: 100%;
		height: 100%;
		pointer-events: none;
		background: linear-gradient(0deg, var(--wash) 0%, color-mix(in srgb, var(--wash) 60%, transparent) 40%, transparent 100%);
	}
</style>
