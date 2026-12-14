<!--
	PlaceMapBand: a place page opens on a map of the place, drawn as a band
	across the head of the page, where a day page has its painting. A place
	gets no picture: the map is its cover. The pin is the place, and its
	address, when your server has one, sits on the map in glass.

	On a desktop the map can be dragged, and a double-click zooms in (with
	Shift, out); the wheel and trackpad still scroll the page. On a phone it
	stays still, so a finger on it scrolls the page. A resize puts the place
	back in the middle. Every place your server's map files have streets for opens at one
	street scale, so two places read alike; elsewhere the map opens as close
	as it still has detail (`detailZoomAt`). The basemap is your server's own
	map files, in the app's theme. While the veil is on (`hidden`) the map is
	blurred and the address is left off, as a day's cover is blurred. When
	your server has no map files (or cannot be reached) the band calls
	`onmissing`, and the page opens without it.

	`full` is the band under the desktop's action toolbar: it runs from the
	pane's top edge and from side to side, like DayCover's, and the pin sits
	in the middle of what the toolbar leaves showing.
-->
<script lang="ts">
	import { browser } from "$app/environment";
	import { onDestroy, onMount } from "svelte";
	import "leaflet/dist/leaflet.css";
	import { compactCredit, detailZoomAt, themedBasemap } from "$lib/map/atlas";

	interface Props {
		lat: number;
		lon: number;
		/** The address, for the pill. Without one there is no pill. */
		label?: string | null;
		full?: boolean;
		/** The veil is on. */
		hidden?: boolean;
		/** There is no basemap to draw. */
		onmissing?: () => void;
	}

	let { lat, lon, label = null, full = false, hidden = false, onmissing }: Props = $props();

	/** One street scale for every place with street detail (home's squares
	 *  have more, the regions you visited have this much). */
	const STREET_ZOOM = 15;
	/** Half the toolbar's height, so the pin sits in the middle of the band below it. */
	const UNDER_TOOLBAR_PX = 26;

	let container = $state<HTMLDivElement | null>(null);
	let map: import("leaflet").Map | null = null;
	let pin: import("leaflet").Marker | null = null;
	let unfollow: (() => void) | null = null;
	let resize: ResizeObserver | null = null;
	let zoom = STREET_ZOOM;
	/** The band was removed, perhaps while Leaflet was still loading. */
	let gone = false;

	function frame() {
		if (!map) return;
		map.setView([lat, lon], zoom, { animate: false });
		if (full) map.panBy([0, -UNDER_TOOLBAR_PX], { animate: false });
		pin?.setLatLng([lat, lon]);
	}

	onMount(async () => {
		if (!browser || !container) return;
		const leaflet = await import("leaflet");
		const L = leaflet.default ?? leaflet;
		if (gone || !container) return;
		map = L.map(container, {
			zoomControl: false,
			attributionControl: true,
			scrollWheelZoom: false,
			dragging: !L.Browser.mobile,
			touchZoom: false,
			boxZoom: false,
			keyboard: false,
		});
		map.attributionControl.setPrefix(false);
		compactCredit(map);
		pin = L.marker([lat, lon], {
			icon: L.divIcon({ className: "band-pin", html: '<span class="dot"></span>', iconSize: [0, 0] }),
			interactive: false,
			keyboard: false,
		}).addTo(map);
		frame();
		// The pane can be resized by its divider, which Leaflet does not see.
		resize = new ResizeObserver(() => {
			map?.invalidateSize({ animate: false });
			frame();
		});
		resize.observe(container);
		unfollow = themedBasemap(map, (layer) => {
			if (!layer) onmissing?.();
		});
		zoom = Math.min(STREET_ZOOM, await detailZoomAt(lat, lon));
		frame();
	});

	// Another place opened in this page: the band moves to it.
	$effect(() => {
		const at = [lat, lon];
		if (!map) return;
		void detailZoomAt(at[0], at[1]).then((z) => {
			if (lat !== at[0] || lon !== at[1]) return;
			zoom = Math.min(STREET_ZOOM, z);
			frame();
		});
	});

	onDestroy(() => {
		gone = true;
		unfollow?.();
		resize?.disconnect();
		map?.remove();
		map = null;
	});
</script>

<figure class="band-wrap" class:full class:veiled={hidden} aria-label="A map of this place">
	<div class="band" bind:this={container}></div>
	{#if label && !hidden}
		<figcaption class="tag"><span class="chip lq">{label}</span></figcaption>
	{/if}
</figure>

<style>
	.band-wrap {
		position: relative;
		margin: 0 0 1.75rem;
	}

	.band {
		aspect-ratio: 3 / 1;
		overflow: hidden;
		border-radius: var(--radius-lg);
		background: var(--color-surface-elevated);
		/* Leaflet's panes stack to 700; the page's toolbar and menus sit above the band. */
		isolation: isolate;
		z-index: 0;
	}

	/* Under the veil the map keeps its colors and loses its streets and names. */
	.band :global(.leaflet-pane),
	.band :global(.leaflet-control-container) {
		transition: filter var(--motion-layout) var(--ease-premium);
	}
	.veiled .band :global(.leaflet-pane) {
		filter: blur(14px);
	}
	.veiled .band :global(.leaflet-control-container) {
		visibility: hidden;
	}

	/* On a phone a 3:1 band is too thin to show a street. */
	@media (max-width: 640px) {
		.band {
			aspect-ratio: 2 / 1;
		}
	}

	/* Edge to edge the band keeps the height DayCover's painting does. */
	.full .band {
		aspect-ratio: auto;
		height: clamp(13rem, 26cqi, 22rem);
		border-radius: 0;
	}

	/* The action toolbar lies over the band's top. A wash of the page's color
	   there keeps the toolbar's ink readable on the map, in either theme. */
	.full::after {
		content: "";
		position: absolute;
		inset: 0 0 auto;
		z-index: 1;
		height: 5rem;
		background: linear-gradient(to bottom, color-mix(in srgb, var(--color-page) 55%, transparent), transparent);
		pointer-events: none;
	}

	/* The pill, on the map's bottom edge. Full, it starts where the page's
	   column does (PlacePage's `.page-content`, inside the article's 2rem). */
	.tag {
		position: absolute;
		z-index: 1;
		left: 0.5rem;
		bottom: 0.5rem;
		max-width: calc(100% - 1rem);
		margin: 0;
	}
	.full .tag {
		left: calc(2rem + max(0px, (100% - 4rem - var(--place-col, 42.75rem)) / 2));
		bottom: 0.75rem;
		max-width: calc(100% - 4rem);
	}

	.chip {
		display: inline-flex;
		align-items: center;
		max-width: 100%;
		min-height: 1.625rem;
		padding: 0.1875rem 0.625rem;
		border-radius: var(--radius-full);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--color-foreground);
		font-family: var(--font-sans);
		font-size: 12px;
		line-height: 1.5;
	}

	/* The place: one dot in the accent, ringed in the page's color, on a soft halo. */
	.band :global(.band-pin) {
		position: relative;
	}
	.band :global(.band-pin .dot) {
		position: absolute;
		left: -8px;
		top: -8px;
		width: 16px;
		height: 16px;
		box-sizing: border-box;
		border-radius: 50%;
		background: var(--color-primary);
		border: 3px solid var(--color-page);
	}
	.band :global(.band-pin .dot::before) {
		content: "";
		position: absolute;
		z-index: -1;
		inset: -12px;
		border-radius: 50%;
		background: color-mix(in srgb, var(--color-primary) 18%, transparent);
	}
</style>
