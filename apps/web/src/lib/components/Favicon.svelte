<script lang="ts">
	// A web page's own icon, in the place a page's tab or row would show the
	// globe. `src` is the 32-pixel PNG data address the Mac's browser core
	// sends after the page loads (browser-core Icons.swift), kept with the page
	// in `stores/webPages`.
	let { src, size = 16 } = $props<{ src: string; size?: number }>();
</script>

<img class="favicon" {src} alt="" width={size} height={size} draggable="false" />

<style>
	.favicon {
		display: block;
		flex: none;
		object-fit: contain;
		border-radius: var(--radius-xs);
	}
</style>
