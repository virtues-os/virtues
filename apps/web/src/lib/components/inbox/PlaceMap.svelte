<script lang="ts">
	/**
	 * The map a place question is asked on. It draws where your phone was
	 * during the place's stays (`points`), the place itself, and the named
	 * places nearby as pins you can choose. The question sits in a callout on
	 * the chosen pin, or on the place when none is chosen, and follows it as
	 * the map moves. The basemap is the box's own (`$lib/map/atlas`); a box
	 * with no map files yet draws the points alone.
	 */
	import { browser } from '$app/environment';
	import { onDestroy, onMount, type Snippet } from 'svelte';
	import 'leaflet/dist/leaflet.css';
	import { atlasLayer, compactCredit } from '$lib/map/atlas';

	let {
		center,
		points = [],
		pins = [],
		chosen = null,
		onChoose,
		height = 420,
		callout,
	}: {
		/** The place asked about. */
		center: { lat: number; lon: number };
		/** Where your phone was, `[lat, lon]`. */
		points?: [number, number][];
		/** Named places nearby. */
		pins?: { name: string; lat: number; lon: number }[];
		/** The pin the callout is on, by name, or null for the place itself. */
		chosen?: string | null;
		/** A pin was pressed. Unset, pins are labels only. */
		onChoose?: (name: string | null) => void;
		height?: number;
		callout: Snippet;
	} = $props();

	/** Street level: the building and its neighbors. */
	const ZOOM = 17;

	let container = $state<HTMLDivElement | null>(null);
	let map: any = null;
	let L: any = null;
	let layer: any = null;
	/** The callout's anchor in the map's own pixels. */
	let at = $state<{ x: number; y: number } | null>(null);

	const target = $derived.by(() => {
		const p = chosen ? pins.find((x) => x.name === chosen) : null;
		return p ? { lat: p.lat, lon: p.lon } : center;
	});

	function place() {
		if (!map) return;
		const pt = map.latLngToContainerPoint([target.lat, target.lon]);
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
			const icon = L.divIcon({
				className: 'place-pin',
				html: `<span class="dot${on ? ' on' : ''}"></span>${on ? '' : `<span class="name">${escape(p.name)}</span>`}`,
				iconSize: null,
				iconAnchor: [6, 6],
			});
			const m = L.marker([p.lat, p.lon], { icon, keyboard: !!onChoose, interactive: !!onChoose, title: p.name }).addTo(layer);
			if (onChoose) m.on('click', () => onChoose(on ? null : p.name));
		}
		// The place itself, while no pin is chosen.
		if (!chosen) {
			L.circleMarker([center.lat, center.lon], { radius: 7, weight: 3, color: 'var(--color-page)', fillColor: 'var(--color-primary)', fillOpacity: 1, interactive: false }).addTo(layer);
		}
		place();
	}

	/** Center on the place with room above it for the callout. */
	function frame() {
		if (!map) return;
		map.setView([center.lat, center.lon], ZOOM, { animate: false });
		map.panBy([0, -height * 0.18], { animate: false });
		place();
	}

	onMount(async () => {
		if (!browser || !container) return;
		const leaflet = await import('leaflet');
		L = (leaflet as any).default ?? leaflet;
		if (!container) return;
		map = L.map(container, { zoomControl: true, attributionControl: true, scrollWheelZoom: false });
		map.attributionControl.setPrefix(false);
		compactCredit(map);
		map.on('move zoom resize', place);
		frame();
		draw();
		const basemap = await atlasLayer('light');
		if (basemap && map) basemap.addTo(map);
	});

	$effect(() => {
		void points;
		void pins;
		void chosen;
		void center;
		draw();
	});

	onDestroy(() => {
		layer?.remove();
		map?.remove();
		map = null;
	});
</script>

<div class="wrap" style:height="{height}px">
	<div class="map" bind:this={container}></div>
	{#if at}
		<div class="callout" style:left="{at.x}px" style:top="{at.y}px">
			<div class="card">{@render callout()}</div>
		</div>
	{/if}
</div>

<style>
	.wrap {
		position: relative;
		overflow: hidden;
		border-radius: var(--radius-lg);
		background: var(--fill-bg);
	}
	.map {
		position: absolute;
		inset: 0;
	}
	/* The callout hangs above its pin, its tail on the point. */
	.callout {
		position: absolute;
		z-index: 500;
		width: 0;
		height: 0;
		pointer-events: none;
	}
	.card {
		position: absolute;
		left: 0;
		bottom: 16px;
		transform: translateX(-50%);
		width: min(340px, calc(100vw - 48px));
		box-sizing: border-box;
		padding: 16px 18px;
		border-radius: var(--radius-lg);
		background: var(--color-page);
		box-shadow: var(--shadow-float);
		pointer-events: auto;
	}
	.card::after {
		content: '';
		position: absolute;
		left: 50%;
		bottom: -6px;
		width: 12px;
		height: 12px;
		background: var(--color-page);
		transform: translateX(-50%) rotate(45deg);
		border-radius: 2px;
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
	.wrap :global(.place-pin .name) {
		padding: 1px 6px;
		border-radius: var(--radius-sm);
		background: color-mix(in srgb, var(--color-page) 88%, transparent);
		font-size: var(--text-caption);
		line-height: 18px;
		color: var(--color-foreground);
	}
</style>
