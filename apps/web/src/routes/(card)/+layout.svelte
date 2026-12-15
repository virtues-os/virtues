<script lang="ts">
	/**
	 * Pages the Mac app shows in a small window of their own, with no app
	 * around them: the morning card (src-tauri/src/morning_card.rs). The
	 * window is see-through, so the page paints no ground of its own.
	 */
	import "../../app.css";
	import { onMount } from "svelte";
	import { initTheme } from "$lib/utils/theme";

	let { children } = $props();

	onMount(() => {
		document.documentElement.classList.add("card-window");
		initTheme();
	});
</script>

{@render children?.()}

<style>
	/* The pre-paint script in app.html and the theme both paint the page's
	   ground on <html>; here the window shows only the card. */
	:global(html.card-window),
	:global(html.card-window body) {
		background: transparent !important;
		overflow: hidden;
	}
</style>
