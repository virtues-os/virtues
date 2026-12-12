<!--
	Places from a query's lat, lon and label columns, as labelled pins on the
	box's own atlas (lib/map/atlas): the tiles come from the box, so no tile
	provider learns where anyone has been. When the box has no map files, the
	box cannot be reached, or the map cannot draw, the pins stand at the same
	fit on a plain ground with a dotted grid. Scroll passes through to the
	chat; the map moves with two fingers, or with the modifier key on a wheel.

	The readout says how many places there are and how spread out they are
	("5 places, within 1.5 mi of each other", "12 places, across 40 mi"),
	from the two places farthest apart, in miles where the reader's region
	uses them. With eight places or fewer every pin carries its name, placed
	beside it so no two names overlap; a name with no room is left off rather
	than drawn over another. Resting on a pin, or the left and right arrow
	keys, names it in the readout, and a pin whose row has its own record
	opens that record beside the chat.
-->
<script lang="ts">
	import { onMount } from "svelte";
	import type { Map as MlMap, StyleSpecification } from "maplibre-gl";
	import { atlasStyle } from "$lib/map/atlas";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { rowRef, type Row } from "./show";

	interface Props {
		rows: Row[];
		/** The count-and-spread line above the map. A record page showing its one place leaves it off. */
		readout?: boolean;
	}
	let { rows, readout = true }: Props = $props();
	const uid = $props.id();
	const hintId = `${uid}-hint`;

	interface Place {
		lat: number;
		lon: number;
		label: string;
		ref: string | null;
	}
	interface Point {
		x: number;
		y: number;
	}
	/** Where each place sits on screen, and the world's width in px at this zoom (for the scale). */
	interface View {
		pts: Point[];
		worldPx: number;
		lat: number;
	}
	type Anchor = "start" | "middle" | "end";
	type Rect = [number, number, number, number];

	const HEIGHT = 260;
	/* Room around the places when they are fitted to the box: the scale sits
	   in the bottom pad, and the side pads leave a name room on either side. */
	const PAD = { top: 28, right: 32, bottom: 36, left: 32 };
	const TILE = 512; // MapLibre's tile size, so the plain fit and the map agree on a zoom
	const MAX_ZOOM = 15;
	const ONE_ZOOM = 13; // one place, or places at one point
	const LABELLED = 8;
	const PIN_R = 6;
	const LABEL_PX = 12;
	const NAME_MAX = 160;
	const GRID = 56;
	const SCALE_MAX = 96;
	const WEB_MERCATOR_R = 6378137;
	const MEAN_R = 6371008.8;
	const MILE = 1609.344;
	const FOOT = 0.3048;
	/* Under this, places are "within" a distance of each other; past it, they spread "across" it. */
	const NEAR = 20 * MILE;

	const places = $derived<Place[]>(
		rows.flatMap((r) => {
			const { lat, lon } = r;
			if (typeof lat !== "number" || typeof lon !== "number" || !Number.isFinite(lat) || !Number.isFinite(lon)) return [];
			return [{ lat, lon, label: typeof r.label === "string" ? r.label.trim() : "", ref: rowRef(r) }];
		}),
	);

	/* ---------- the readout's words ---------- */

	// Miles where the reader's region measures road distance in them.
	const MILE_REGIONS = new Set(["US", "GB", "LR", "MM"]);
	const miles = (() => {
		try {
			const lang = typeof navigator === "undefined" ? "en-US" : navigator.language;
			return MILE_REGIONS.has(new Intl.Locale(lang).maximize().region ?? "");
		} catch {
			return true;
		}
	})();
	const oneDecimal = new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 });
	const whole = new Intl.NumberFormat(undefined, { maximumFractionDigits: 0 });

	/** Meters between two places, on the mean sphere. */
	function apart(a: Place, b: Place): number {
		const rad = Math.PI / 180;
		const h =
			Math.sin(((b.lat - a.lat) * rad) / 2) ** 2 +
			Math.cos(a.lat * rad) * Math.cos(b.lat * rad) * Math.sin(((b.lon - a.lon) * rad) / 2) ** 2;
		return 2 * MEAN_R * Math.asin(Math.min(1, Math.sqrt(h)));
	}

	/** A distance as a person reads it: 300 ft, 1.5 mi, 40 mi (or 400 m, 2.4 km). `up` rounds up, for "within". */
	function distance(m: number, up: boolean): string {
		const r = up ? Math.ceil : Math.round;
		if (miles) {
			const mi = m / MILE;
			if (mi < 0.1) return `${whole.format(Math.max(50, r(m / FOOT / 50) * 50))} ft`;
			if (mi < 10) return `${oneDecimal.format(r(mi * 10) / 10)} mi`;
			return `${whole.format(r(mi))} mi`;
		}
		if (m < 1000) {
			const v = Math.max(50, r(m / 50) * 50);
			return v >= 1000 ? "1 km" : `${v} m`;
		}
		const km = m / 1000;
		if (km < 10) return `${oneDecimal.format(r(km * 10) / 10)} km`;
		return `${whole.format(r(km))} km`;
	}

	// The two places farthest apart. Past a few thousand places, the corners of
	// their extent stand in for the pairs.
	const widest = $derived.by(() => {
		const n = places.length;
		if (n < 2) return 0;
		if (n > 2000) {
			const lats = places.map((p) => p.lat), lons = places.map((p) => p.lon);
			const corner = (lat: number, lon: number): Place => ({ lat, lon, label: "", ref: null });
			return apart(corner(Math.min(...lats), Math.min(...lons)), corner(Math.max(...lats), Math.max(...lons)));
		}
		let d = 0;
		for (let i = 0; i < n; i++) for (let j = i + 1; j < n; j++) d = Math.max(d, apart(places[i], places[j]));
		return d;
	});
	const count = $derived(places.length === 0 ? "No places" : places.length === 1 ? "1 place" : `${places.length} places`);
	const spread = $derived.by(() => {
		const n = places.length;
		if (n < 2) return "";
		if (n === 2) return `${distance(widest, false)} apart`;
		return widest < NEAR ? `within ${distance(widest, true)} of each other` : `across ${distance(widest, false)}`;
	});
	const summary = $derived(spread ? `${count}, ${spread}` : count);
	const ariaLabel = $derived.by(() => {
		const names = places.map((p) => p.label).filter(Boolean);
		return names.length && names.length <= LABELLED ? `Map of ${summary}: ${names.join(", ")}` : `Map of ${summary}`;
	});

	/* ---------- where the places sit ---------- */

	let width = $state(0);
	let mapEl: HTMLDivElement | undefined = $state();
	let tilesEl: HTMLDivElement | undefined = $state();
	/** The box's tiles are drawn under the pins; false while they load, and for good when they cannot. */
	let tiles = $state(false);
	/** Bumped when the map moves, so the pins follow it. */
	let moved = $state(0);
	let map: MlMap | null = null;

	const mx = (lon: number) => (lon + 180) / 360;
	const my = (lat: number) => {
		const s = Math.sin((Math.max(-85.05, Math.min(85.05, lat)) * Math.PI) / 180);
		return 0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI);
	};
	const latOf = (y: number) => (Math.atan(Math.sinh(Math.PI * (1 - 2 * y))) * 180) / Math.PI;

	/** The places fitted to the box in Web Mercator, as the map's own fit would place them. */
	function fit(list: Place[], w: number, h: number): View {
		if (!list.length || !w) return { pts: [], worldPx: 0, lat: 0 };
		const xs = list.map((p) => mx(p.lon)), ys = list.map((p) => my(p.lat));
		const x0 = Math.min(...xs), x1 = Math.max(...xs), y0 = Math.min(...ys), y1 = Math.max(...ys);
		const iw = Math.max(1, w - PAD.left - PAD.right), ih = Math.max(1, h - PAD.top - PAD.bottom);
		const worldPx =
			x1 > x0 || y1 > y0
				? Math.min(TILE * 2 ** MAX_ZOOM, iw / Math.max(x1 - x0, 1e-12), ih / Math.max(y1 - y0, 1e-12))
				: TILE * 2 ** ONE_ZOOM;
		const cx = (x0 + x1) / 2, cy = (y0 + y1) / 2;
		const ox = PAD.left + iw / 2, oy = PAD.top + ih / 2;
		return {
			pts: list.map((_, k) => ({ x: ox + (xs[k] - cx) * worldPx, y: oy + (ys[k] - cy) * worldPx })),
			worldPx,
			lat: latOf(cy),
		};
	}

	const view = $derived.by((): View => {
		void moved;
		const m = map;
		if (tiles && m) {
			return {
				pts: places.map((p) => {
					const q = m.project([p.lon, p.lat]);
					return { x: q.x, y: q.y };
				}),
				worldPx: TILE * 2 ** m.getZoom(),
				lat: m.getCenter().lat,
			};
		}
		return fit(places, width, HEIGHT);
	});

	/* ---------- the scale ---------- */

	const SCALE_STEPS: [number, string][] = miles
		? [
				...[50, 100, 200, 500, 1000].map((f): [number, string] => [f * FOOT, `${whole.format(f)} ft`]),
				...[0.5, 1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000].map((v): [number, string] => [v * MILE, `${oneDecimal.format(v)} mi`]),
			]
		: [
				...[50, 100, 200, 500].map((v): [number, string] => [v, `${v} m`]),
				...[1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000].map((v): [number, string] => [v * 1000, `${whole.format(v)} km`]),
			];
	// The longest round distance that fits in SCALE_MAX px. A plain ground
	// with every place at one point has no distances to show.
	const scale = $derived.by(() => {
		if (!view.worldPx || (!tiles && widest === 0)) return null;
		const mpp = (2 * Math.PI * WEB_MERCATOR_R * Math.cos((view.lat * Math.PI) / 180)) / view.worldPx;
		let best: { px: number; text: string } | null = null;
		for (const [m, text] of SCALE_STEPS) if (m / mpp <= SCALE_MAX) best = { px: m / mpp, text };
		return best && best.px >= 24 ? best : null;
	});

	/* ---------- the names ---------- */

	let measure: CanvasRenderingContext2D | null = null;
	let fontFamily = "";
	const widths = new Map<string, number>();
	function textWidth(text: string): number {
		let w = widths.get(text);
		if (w !== undefined) return w;
		measure ??= document.createElement("canvas").getContext("2d");
		if (!measure) return text.length * LABEL_PX * 0.55;
		fontFamily ||= getComputedStyle(document.documentElement).getPropertyValue("--font-sans").trim() || "sans-serif";
		measure.font = `${LABEL_PX}px ${fontFamily}`;
		w = measure.measureText(text).width;
		widths.set(text, w);
		return w;
	}
	/** A name cut to `room` px with an ellipsis, or "" when not even a letter fits. */
	function cut(text: string, room: number): string {
		if (textWidth(text) <= room) return text;
		let n = text.length;
		while (n > 1 && textWidth(`${text.slice(0, n).trimEnd()}…`) > room) n--;
		return n > 1 ? `${text.slice(0, n).trimEnd()}…` : "";
	}
	const names = $derived.by(() => {
		if (places.length > LABELLED || !width) return [];
		const room = Math.min(NAME_MAX, width * 0.4);
		return places.map((p) => {
			const text = p.label ? cut(p.label, room) : "";
			return { text, w: text ? textWidth(text) : 0 };
		});
	});

	/* Where a name may go, tried in order: right of its pin, left of it, then
	   above and below on either side, then centered above and below. dy is the
	   baseline from the pin's center. */
	const SPOTS: [number, number, Anchor][] = [
		[12, 4, "start"],
		[-12, 4, "end"],
		[9, -11, "start"],
		[9, 21, "start"],
		[-9, -11, "end"],
		[-9, 21, "end"],
		[0, -14, "middle"],
		[0, 24, "middle"],
	];
	const overlaps = (a: Rect, b: Rect) => a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];

	const labels = $derived.by(() => {
		if (!names.length) return [];
		const w = width, h = HEIGHT, pts = view.pts;
		const pins: Rect[] = pts.map((p) => [p.x - PIN_R - 2, p.y - PIN_R - 2, p.x + PIN_R + 2, p.y + PIN_R + 2]);
		const taken: Rect[] = [];
		if (scale) taken.push([0, h - 28, 20 + scale.px + 60, h]);
		if (tiles) taken.push([w - 32, h - 32, w, h]); // the map data credit
		return pts.map((p, k) => {
			const { text, w: tw } = names[k] ?? { text: "", w: 0 };
			if (!text || p.x < 0 || p.x > w || p.y < 0 || p.y > h) return null;
			for (const [dx, dy, anchor] of SPOTS) {
				const x = p.x + dx, y = p.y + dy;
				const left = anchor === "start" ? x : anchor === "end" ? x - tw : x - tw / 2;
				const r: Rect = [left - 2, y - 11, left + tw + 2, y + 4];
				if (r[0] < 2 || r[2] > w - 2 || r[1] < 2 || r[3] > h - 2) continue;
				if (taken.some((t) => overlaps(r, t)) || pins.some((q, j) => j !== k && overlaps(r, q))) continue;
				taken.push(r);
				return { x, y, anchor, text };
			}
			return null;
		});
	});

	const gridX = $derived(Array.from({ length: Math.max(0, Math.floor(width / GRID)) }, (_, i) => GRID / 2 + i * GRID));
	const gridY = Array.from({ length: Math.floor(HEIGHT / GRID) }, (_, i) => GRID / 2 + i * GRID);

	/* ---------- resting on a pin, pressing it, and the keys ---------- */

	let hovered = $state<number | null>(null);
	let press: Point | null = null;

	function local(e: PointerEvent): Point {
		const r = mapEl!.getBoundingClientRect();
		return { x: e.clientX - r.left, y: e.clientY - r.top };
	}
	function pinAt(p: Point, slop: number): number | null {
		let best: number | null = null;
		let bd = PIN_R + slop;
		for (let k = 0; k < view.pts.length; k++) {
			const d = Math.hypot(p.x - view.pts[k].x, p.y - view.pts[k].y);
			if (d < bd) {
				best = k;
				bd = d;
			}
		}
		return best;
	}
	function openPlace(k: number): boolean {
		const place = places[k];
		if (!place?.ref) return false;
		windowShellStore.openBeside(place.ref, { label: place.label || "Place" });
		return true;
	}
	function onMove(e: PointerEvent) {
		if (e.pointerType !== "mouse") return;
		const k = pinAt(local(e), 4);
		hovered = k;
		mapEl!.style.cursor = k !== null && places[k]?.ref ? "pointer" : "";
	}
	function onLeave(e: PointerEvent) {
		if (e.pointerType === "mouse") hovered = null;
	}
	function onDown(e: PointerEvent) {
		press = e.button === 0 ? local(e) : null;
	}
	function onUp(e: PointerEvent) {
		const from = press;
		press = null;
		if (!from) return;
		const p = local(e);
		if (Math.hypot(p.x - from.x, p.y - from.y) > 6) return;
		const k = pinAt(p, e.pointerType === "touch" ? 14 : 4);
		if (k !== null && openPlace(k)) return;
		if (k !== null || e.pointerType !== "mouse") hovered = k;
	}
	function onKey(e: KeyboardEvent) {
		if (e.altKey || e.ctrlKey || e.metaKey) return;
		const n = places.length;
		if (!n) return;
		let next: number | null;
		switch (e.key) {
			case "ArrowRight":
				next = hovered === null ? 0 : Math.min(n - 1, hovered + 1);
				break;
			case "ArrowLeft":
				next = hovered === null ? n - 1 : Math.max(0, hovered - 1);
				break;
			case "Home":
				next = 0;
				break;
			case "End":
				next = n - 1;
				break;
			case "Escape":
				if (hovered === null) return;
				next = null;
				break;
			case "Enter":
				if (hovered !== null && openPlace(hovered)) e.preventDefault();
				return;
			default:
				return;
		}
		e.preventDefault();
		hovered = next;
	}

	/* ---------- the box's tiles ---------- */

	const isDark = () =>
		getComputedStyle(document.documentElement).getPropertyValue("--identity-dark").trim() === "1";

	/* The map follows the places and the box's width until you move it yourself. */
	let refit: (() => void) | null = null;
	let userMoved = false;
	let lastPlaces: Place[] | null = null;
	$effect(() => {
		const list = places;
		void width;
		if (list !== lastPlaces) {
			lastPlaces = list;
			userMoved = false;
		}
		if (!userMoved) refit?.();
	});

	onMount(() => {
		let cancelled = false;

		function drop() {
			map?.remove();
			map = null;
			refit = null;
			tiles = false;
		}

		async function build() {
			let style: StyleSpecification | null = null;
			try {
				style = await atlasStyle(isDark() ? "dark" : "light");
			} catch {
				style = null;
			}
			// No map files, or the box cannot be reached: the plain ground stays.
			if (cancelled || !style || !tilesEl) return;
			if (map) {
				map.setStyle(style);
				return;
			}
			let ml: typeof import("maplibre-gl");
			try {
				const [mod, workerUrl] = await Promise.all([
					import("maplibre-gl"),
					import("maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url").then((m) => m.default),
					import("maplibre-gl/dist/maplibre-gl.css"),
				]);
				mod.setWorkerUrl(workerUrl as string);
				ml = mod;
			} catch {
				return;
			}
			if (cancelled || !tilesEl) return;
			let m: MlMap;
			try {
				m = new ml.Map({
					container: tilesEl,
					style,
					center: [0, 20],
					zoom: 1,
					attributionControl: { compact: true },
					cooperativeGestures: true,
					dragRotate: false,
					pitchWithRotate: false,
					keyboard: false,
				});
			} catch {
				return;
			}
			map = m;
			m.touchZoomRotate.disableRotation();
			// The figure is the one stop for the keys; the map's canvas is not a second.
			m.getCanvas().tabIndex = -1;
			const camera = () => {
				const coords = places.map((p) => [p.lon, p.lat] as [number, number]);
				if (!coords.length) return;
				const b = new ml.LngLatBounds(coords[0], coords[0]);
				for (const c of coords) b.extend(c);
				if (widest === 0) m.jumpTo({ center: coords[0], zoom: ONE_ZOOM });
				else m.fitBounds(b, { padding: PAD, maxZoom: MAX_ZOOM, duration: 0 });
			};
			let drew = false;
			m.on("sourcedata", (e) => {
				if ((e as { tile?: unknown }).tile) drew = true;
			});
			// Before it has drawn, any error (a worker that will not start, a style
			// the box could not serve) leaves the plain ground. Later ones are tiles
			// that failed, which leave the style's own ground under the pins.
			m.on("error", () => {
				if (!tiles && !cancelled) drop();
			});
			m.on("load", () => {
				if (cancelled) return;
				camera();
				refit = () => {
					m.resize();
					camera();
				};
				// The tiles show once a tile has drawn; a map with no tile at these
				// places would be an empty ground, so the plain one stays.
				m.once("idle", () => {
					if (cancelled || map !== m) return;
					if (drew) tiles = true;
					else drop();
				});
			});
			m.on("move", () => moved++);
			m.on("resize", () => moved++);
			m.on("movestart", (e) => {
				if ((e as { originalEvent?: unknown }).originalEvent) userMoved = true;
			});
		}

		void build();
		const onTheme = () => void build();
		window.addEventListener("themechange", onTheme);
		return () => {
			cancelled = true;
			window.removeEventListener("themechange", onTheme);
			drop();
		};
	});
</script>

{#if readout}
	<div class="readout" aria-live="polite">
		{#if hovered !== null && places[hovered]?.label}
			<span class="name">{places[hovered].label}</span>
		{:else}
			<b>{count}</b>{#if spread}<span>, {spread}</span>{/if}
		{/if}
	</div>
{/if}
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
	class="map"
	class:on-tiles={tiles}
	bind:this={mapEl}
	bind:clientWidth={width}
	role="img"
	aria-label={ariaLabel}
	aria-describedby={places.length ? hintId : undefined}
	tabindex="0"
	onpointermove={onMove}
	onpointerleave={onLeave}
	onpointerdown={onDown}
	onpointerup={onUp}
	onkeydown={onKey}
	onblur={() => (hovered = null)}
>
	<div class="tiles" class:shown={tiles} bind:this={tilesEl}></div>
	{#if width}
		<svg class="overlay" width={width} height={HEIGHT} aria-hidden="true">
			{#if !tiles}
				<g class="grid">
					{#each gridX as x}<line x1={x} y1={0} x2={x} y2={HEIGHT} />{/each}
					{#each gridY as y}<line x1={0} y1={y} x2={width} y2={y} />{/each}
				</g>
			{/if}
			{#if scale}
				<g class="scale">
					<line x1={20} y1={HEIGHT - 14} x2={20 + scale.px} y2={HEIGHT - 14} />
					<text x={26 + scale.px} y={HEIGHT - 10}>{scale.text}</text>
				</g>
			{/if}
			{#each view.pts as p, k}
				{#if hovered === k}<circle class="ring" cx={p.x} cy={p.y} r={PIN_R + 3.5} />{/if}
				<circle class="pin" cx={p.x} cy={p.y} r={hovered === k ? PIN_R + 1 : PIN_R} />
			{/each}
			{#each labels as l}
				{#if l}<text class="label" x={l.x} y={l.y} text-anchor={l.anchor}>{l.text}</text>{/if}
			{/each}
		</svg>
	{/if}
</div>
<span class="hint" id={hintId}>Use the left and right arrow keys to read each place.</span>

<style>
	.readout {
		display: flex;
		align-items: center;
		height: 20px;
		margin: 0 0 6px;
		font-family: var(--font-sans);
		font-size: 0.8125rem;
		line-height: 20px;
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
		overflow: hidden;
	}
	.readout b {
		flex: none;
		font-weight: 400;
		color: var(--color-foreground);
	}
	.readout span {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.readout .name {
		color: var(--color-foreground);
	}
	.map {
		--halo: var(--color-surface-elevated);
		position: relative;
		width: 100%;
		height: 260px;
		border-radius: var(--radius-xl);
		overflow: hidden;
		background: var(--color-surface-elevated);
		touch-action: pan-y;
	}
	.map.on-tiles {
		--halo: var(--color-background);
	}
	/* The map is drawn under the pins and stays hidden until a tile has drawn,
	   so a map that cannot draw never covers the plain ground. */
	.tiles {
		position: absolute;
		inset: 0;
		opacity: 0;
		transition: opacity var(--motion-hover-out) cubic-bezier(0.2, 0, 0, 1);
	}
	.tiles.shown {
		opacity: 1;
	}
	.overlay {
		position: absolute;
		left: 0;
		top: 0;
		pointer-events: none;
	}
	.grid line {
		stroke: var(--color-border-strong);
		stroke-width: 1.1;
		stroke-dasharray: 0 5;
		stroke-linecap: round;
	}
	.pin {
		fill: var(--color-primary);
		stroke: var(--color-surface);
		stroke-width: 2;
	}
	.ring {
		fill: none;
		stroke: var(--color-primary);
		stroke-width: 1;
	}
	.label {
		font-family: var(--font-sans);
		font-size: 12px;
		fill: var(--color-foreground);
		stroke: var(--halo);
		stroke-width: 4px;
		stroke-linejoin: round;
		paint-order: stroke;
	}
	.scale line {
		stroke: var(--color-foreground-subtle);
		stroke-width: 1;
	}
	.scale text {
		font-family: var(--font-sans);
		font-size: 11px;
		fill: var(--color-foreground-subtle);
	}
	.hint {
		position: absolute;
		width: 1px;
		height: 1px;
		margin: -1px; /* design-ok: the visually hidden pattern for screen-reader text */
		padding: 0;
		overflow: hidden;
		clip: rect(0 0 0 0);
		white-space: nowrap;
	}
</style>
