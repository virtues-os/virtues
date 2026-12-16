<script lang="ts">
	/**
	 * The map a place question is asked on. It draws where your phone was
	 * during the place's stays (`points`), the place itself, and the named
	 * places nearby as pins you can choose, each with the letter of its row
	 * in the question. It fills its container, or `height` px when given.
	 *
	 * The basemap is the box's own (`$lib/map/atlas`), which has street
	 * detail only in home's squares and less elsewhere, so the map opens at
	 * the deepest zoom that still has detail at the place (`detailZoomAt`),
	 * closer only as far as the points need. A box with no map files draws
	 * the points alone.
	 *
	 * One map serves every question: when the place changes it flies there,
	 * and on arrival the points fade in and a ring goes out from the place
	 * once.
	 */
	import { browser } from '$app/environment';
	import { onDestroy, onMount, untrack } from 'svelte';
	import 'leaflet/dist/leaflet.css';
	import Icon from '$lib/components/Icon.svelte';
	import { compactCredit, detailZoomAt, themedBasemap } from '$lib/map/atlas';
	import { wheelSource } from '$lib/map/wheel';
	import { reducedMotion } from '$lib/stores/motion.svelte';

	let {
		center,
		points = [],
		pins = [],
		chosen = null,
		onChoose,
		height,
	}: {
		/** The place asked about. */
		center: { lat: number; lon: number };
		/** Where your phone was, `[lat, lon]`. */
		points?: [number, number][];
		/** Named places nearby, each with the letter of its row. */
		pins?: { name: string; lat: number; lon: number; letter?: string }[];
		/** The pin chosen, by name. */
		chosen?: string | null;
		/** A pin was pressed. Unset, pins are labels only. */
		onChoose?: (name: string | null) => void;
		/** A fixed height in px. Unset, the map fills its container. */
		height?: number;
	} = $props();

	let container = $state<HTMLDivElement | null>(null);
	let map: any = null;
	let unfollow: (() => void) | null = null;
	let L: any = null;
	let layer: any = null;
	let resize: ResizeObserver | null = null;
	/** Mounted and framed once: later places fly in. */
	let ready = $state(false);
	/** The place in the map's own pixels, for the ring. */
	let at = $state<{ x: number; y: number } | null>(null);
	/** The map is flying to a new place: the points wait. */
	let moving = $state(true);
	/** Counts arrivals, so the ring plays once each. */
	let arrivals = $state(0);
	/** The place the map was last framed on. */
	let framedOn = '';

	function place() {
		if (!map) return;
		const pt = map.latLngToContainerPoint([center.lat, center.lon]);
		at = { x: pt.x, y: pt.y };
	}

	const escape = (s: string) => s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

	function draw() {
		if (!map || !L) return;
		layer?.remove();
		layer = L.layerGroup().addTo(map);
		for (const [lat, lon] of points) {
			L.circleMarker([lat, lon], { radius: 2.5, stroke: false, fillColor: 'var(--color-foreground)', fillOpacity: 0.28, interactive: false }).addTo(layer);
		}
		for (const p of pins) {
			const on = p.name === chosen;
			const mark = p.letter ? `<span class="letter${on ? ' on' : ''}">${escape(p.letter)}</span>` : `<span class="dot${on ? ' on' : ''}"></span>`;
			const icon = L.divIcon({
				className: 'place-pin',
				html: `${mark}<span class="name">${escape(p.name)}</span>`,
				iconSize: null,
				iconAnchor: p.letter ? [12, 12] : [6, 6],
			});
			const m = L.marker([p.lat, p.lon], { icon, keyboard: !!onChoose, interactive: !!onChoose, title: p.name }).addTo(layer);
			if (onChoose) m.on('click', () => onChoose(on ? null : p.name));
		}
		// The place itself.
		L.circleMarker([center.lat, center.lon], { radius: 7, weight: 3, color: 'var(--color-page)', fillColor: 'var(--color-primary)', fillOpacity: 1, interactive: false }).addTo(layer);
		place();
	}

	/**
	 * Center on the place at the deepest zoom with detail there, or further
	 * out when the points spread wider than that shows. After the first place
	 * the map flies there.
	 */
	async function frame() {
		if (!map || !L) return;
		const key = `${center.lat},${center.lon}`;
		const first = framedOn === '';
		framedOn = key;
		moving = true;
		const detail = await detailZoomAt(center.lat, center.lon);
		if (!map || framedOn !== key) return;
		let zoom = detail;
		if (points.length >= 2) zoom = Math.min(detail, map.getBoundsZoom(L.latLngBounds(points).pad(0.4)));
		const view = L.latLng(center.lat, center.lon);
		const arrive = () => {
			if (framedOn !== key || !moving) return;
			moving = false;
			arrivals += 1;
			place();
		};
		if (first || reducedMotion()) {
			map.setView(view, zoom, { animate: false });
			arrive();
		} else {
			map.once('moveend', arrive);
			map.flyTo(view, zoom, { duration: 0.9 });
			// Should the end of the flight go unreported, the points come back anyway.
			setTimeout(arrive, 1600);
		}
	}
	const zoomBy = (d: number) => map?.setZoom(Math.round(map.getZoom()) + d);

	/** Zoom change per pixel of a pinch, so the map follows the fingers. */
	const PINCH_RATE = 0.01;
	/** A mouse notch moves this many zoom levels. */
	const NOTCH_ZOOM = 0.5;
	/** A line of a line-counted wheel (Firefox), in pixels. */
	const LINE_PX = 16;
	const source = wheelSource();
	/**
	 * Two fingers pan and a pinch zooms, as in Apple Maps; a mouse wheel
	 * zooms, since a mouse can't pinch. A Mac browser sends a pinch as a
	 * wheel event with `ctrlKey` set. Leaflet's own scroll zoom is off
	 * because it would zoom on a two-finger swipe too.
	 */
	function onWheel(e: WheelEvent) {
		if (!map || !container) return;
		e.preventDefault();
		const scale = e.deltaMode === 1 ? LINE_PX : 1;
		const box = container.getBoundingClientRect();
		const around = map.containerPointToLatLng([e.clientX - box.left, e.clientY - box.top]);
		const clamp = (z: number) => Math.min(map.getMaxZoom(), Math.max(map.getMinZoom(), z));
		if (e.ctrlKey) {
			map.setZoomAround(around, clamp(map.getZoom() - e.deltaY * scale * PINCH_RATE), { animate: false });
		} else if (source(e) === 'mouse') {
			if (e.deltaY !== 0) map.setZoomAround(around, clamp(map.getZoom() - Math.sign(e.deltaY) * NOTCH_ZOOM), { animate: false });
		} else {
			map.panBy([e.deltaX * scale, e.deltaY * scale], { animate: false });
		}
	}

	onMount(async () => {
		if (!browser || !container) return;
		const leaflet = await import('leaflet');
		L = (leaflet as any).default ?? leaflet;
		if (!container) return;
		// zoomSnap 0 lets a pinch rest between levels; the buttons still step whole levels.
		map = L.map(container, { zoomControl: false, attributionControl: true, scrollWheelZoom: false, doubleClickZoom: false, boxZoom: false, keyboard: false, zoomSnap: 0 });
		container.addEventListener('wheel', onWheel, { passive: false });
		map.attributionControl.setPrefix(false);
		compactCredit(map);
		map.on('move zoom resize', place);
		// The pane can be resized by its divider, which Leaflet does not see.
		resize = new ResizeObserver(() => {
			map?.invalidateSize({ animate: false });
			place();
		});
		// A view now, so the marks can be placed; `frame`
		// moves to the right zoom once it knows the map's detail there.
		map.setView([center.lat, center.lon], 16, { animate: false });
		resize.observe(container);
		draw();
		await frame();
		ready = true;
		if (map) unfollow = themedBasemap(map);
	});

	$effect(() => {
		void points;
		void pins;
		void chosen;
		void center;
		draw();
	});
	// A new place: fly to it.
	$effect(() => {
		const key = `${center.lat},${center.lon}`;
		if (ready && key !== untrack(() => framedOn)) void frame();
	});

	onDestroy(() => {
		container?.removeEventListener('wheel', onWheel);
		unfollow?.();
		resize?.disconnect();
		layer?.remove();
		map?.remove();
		map = null;
	});
</script>

<div class="wrap" class:sized={!!height} class:moving style:height={height ? `${height}px` : undefined}>
	<div class="map" bind:this={container}></div>
	<div class="zoom">
		<button type="button" aria-label="Zoom in" onclick={() => zoomBy(1)}><Icon icon="mynaui:plus" width="16" /></button>
		<button type="button" aria-label="Zoom out" onclick={() => zoomBy(-1)}><Icon icon="mynaui:minus" width="16" /></button>
	</div>
	{#if at}
		{#key arrivals}
			{#if arrivals > 0}<span class="ring" style:left="{at.x}px" style:top="{at.y}px" aria-hidden="true"></span>{/if}
		{/key}
	{/if}
</div>

<style>
	.wrap {
		position: relative;
		height: 100%;
		overflow: hidden;
		background: var(--fill-bg);
	}
	/* A map with a set height sits in a column of other things, so it has corners. */
	.wrap.sized {
		border-radius: var(--radius-lg);
	}
	.zoom {
		position: absolute;
		top: 16px;
		right: 16px;
		z-index: 500;
		display: flex;
		flex-direction: column;
		border-radius: var(--radius-md);
		background: var(--color-page);
		box-shadow: var(--shadow-float);
		overflow: hidden;
	}
	.zoom button {
		display: grid;
		place-items: center;
		width: 34px;
		height: 34px;
		margin: 0;
		padding: 0;
		border: 0;
		background: none;
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.zoom button:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}
	.zoom button + button {
		border-top: 1px solid var(--color-border-subtle);
	}
	.map {
		position: absolute;
		inset: 0;
	}
	/* The points fade in once the map has arrived. */
	.wrap :global(.leaflet-overlay-pane) {
		transition: opacity 400ms var(--ease-premium);
	}
	.moving :global(.leaflet-overlay-pane) {
		opacity: 0;
		transition-duration: 100ms;
	}
	/* One ring goes out from the place as you arrive. */
	.ring {
		position: absolute;
		z-index: 450;
		width: 14px;
		height: 14px;
		margin: -7px 0 0 -7px;
		border-radius: 50%;
		border: 2px solid var(--color-primary);
		pointer-events: none;
		animation: ring 900ms ease-out 1 both;
	}
	@keyframes ring {
		from {
			opacity: 0.7;
			transform: scale(1);
		}
		to {
			opacity: 0;
			transform: scale(4.5);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.ring {
			display: none;
		}
	}
	.wrap :global(.place-pin) {
		display: flex;
		align-items: center;
		gap: 6px;
		white-space: nowrap;
	}
	.wrap :global(.place-pin .dot) {
		flex: none;
		width: 8px;
		height: 8px;
		border-radius: 50%;
		background: var(--color-page);
		border: 2px solid var(--color-foreground-muted);
	}
	.wrap :global(.place-pin .dot.on) {
		width: 10px;
		height: 10px;
		background: var(--color-primary);
		border: 3px solid var(--color-page);
	}
	/* A pin with a row's letter: the letter in a ring, filled once chosen. */
	.wrap :global(.place-pin .letter) {
		display: grid;
		place-items: center;
		flex: none;
		box-sizing: border-box;
		width: 24px;
		height: 24px;
		border-radius: 50%;
		border: 1.5px solid var(--color-primary);
		background: var(--color-page);
		color: var(--color-primary);
		font-size: var(--text-caption);
		line-height: 1;
		cursor: pointer;
	}
	.wrap :global(.place-pin .letter.on) {
		border-color: var(--color-foreground);
		background: var(--color-foreground);
		color: var(--color-page);
	}
	.wrap :global(.place-pin .name) {
		padding: 1px 6px;
		border-radius: var(--radius-sm);
		background: color-mix(in srgb, var(--color-page) 88%, transparent);
		font-size: var(--text-caption);
		line-height: 18px;
		color: var(--color-foreground);
	}
</style>
