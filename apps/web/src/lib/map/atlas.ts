/**
 * The basemap for a Leaflet map, drawn from the box's own map files.
 *
 * The box holds Protomaps archives in three tiers (virtues-core/src/maps,
 * agents/record/map-tiles.md): a world overview, the regions you have
 * visited at street level, and home at full detail. Every tile, font and icon
 * comes from the box, so no tile provider ever learns which streets anyone
 * looks at, and the maps work offline.
 *
 * The tiles are vector, so the browser draws them: MapLibre GL, bound into
 * Leaflet as one layer, so the tracks, pins and tooltips the maps already draw
 * keep working unchanged. The three tiers are three MapLibre sources stacked
 * world, visited, home, so each keeps its own max zoom and MapLibre overzooms
 * it. The upper two drop their background layer: otherwise it paints over the
 * tier underneath everywhere outside their squares.
 *
 * The data credit rides on the world source and the binding copies it into
 * Leaflet's attribution control. Keep `attributionControl: true` on any map
 * that uses this.
 */
import type * as Leaflet from "leaflet";
import type { LayerSpecification, StyleSpecification } from "maplibre-gl";
import { request } from "$lib/api/client";
import { backendUrl } from "$lib/config/backend";
import { isDarkTheme } from "$lib/sidebar/pin-colors";

export type AtlasStyle = "light" | "dark";

/** What `/api/map/sources` reports the box holds. */
type Sources = {
	world: boolean;
	visited: number[][];
	home: number[][];
	attribution: string;
};

/**
 * Absolute URL for a box path. MapLibre fetches from a worker, which resolves
 * nothing against the page and never sees the mobile fetch shim. Not
 * `new URL()`: it would percent-encode the `{z}`/`{fontstack}` placeholders.
 */
function absolute(path: string): string {
	const url = backendUrl(path);
	return url.startsWith("/") ? window.location.origin + url : url;
}

/** One box of bounds around every square of a tier. */
function union(squares: number[][]): [number, number, number, number] {
	return [
		Math.min(...squares.map((b) => b[0])),
		Math.min(...squares.map((b) => b[1])),
		Math.max(...squares.map((b) => b[2])),
		Math.max(...squares.map((b) => b[3])),
	];
}

let sources: Promise<Sources> | null = null;

function loadSources(): Promise<Sources> {
	sources ??= request<Sources>("/map/sources");
	// A failure (the box restarting) must not stick for the session.
	sources.catch(() => (sources = null));
	return sources;
}

async function buildStyle(style: AtlasStyle, have: Sources): Promise<StyleSpecification | null> {
	if (!have.world && !have.visited.length && !have.home.length) return null;
	const { layers, namedFlavor } = await import("@protomaps/basemaps");
	const flavor = namedFlavor(style);

	const tiers = [
		// World first: the bottom of the stack, and the only background.
		have.world && { id: "world", maxzoom: 7, bounds: undefined, keepBackground: true },
		have.visited.length && { id: "visited", maxzoom: 13, bounds: union(have.visited), keepBackground: false },
		have.home.length && { id: "home", maxzoom: 15, bounds: union(have.home), keepBackground: false },
	].filter(Boolean) as { id: string; maxzoom: number; bounds?: number[]; keepBackground: boolean }[];

	const shapes: LayerSpecification[] = [];
	const labels: LayerSpecification[] = [];
	for (const t of tiers) {
		for (const l of layers(t.id, flavor, { lang: "en" }) as LayerSpecification[]) {
			if (l.type === "background" && !t.keepBackground) continue;
			// Ids must be unique across the stacked copies of one layer set.
			const layer = { ...l, id: `${t.id}:${l.id}` } as LayerSpecification;
			// Every label above every shape, and within labels the most
			// detailed tier last, so it wins placement where tiers overlap.
			(l.type === "symbol" ? labels : shapes).push(layer);
		}
	}

	return {
		version: 8,
		glyphs: absolute("/api/map/fonts/{fontstack}/{range}.pbf"),
		sprite: absolute(`/api/map/sprite/${style}`),
		sources: Object.fromEntries(
			tiers.map((t, i) => [
				t.id,
				{
					type: "vector",
					tiles: [absolute(`/api/map/vt/${t.id}/{z}/{x}/{y}`)],
					minzoom: 0,
					maxzoom: t.maxzoom,
					...(t.bounds ? { bounds: t.bounds } : {}),
					// One credit for the whole map, not one per tier.
					...(i === 0 ? { attribution: have.attribution } : {}),
				},
			]),
		),
		layers: [...shapes, ...labels],
	} as StyleSpecification;
}

/**
 * Collapse the map's data credit to an ⓘ that opens on hover, focus or tap
 * (styles in app.css). The OSMF attribution guidelines accept a collapsed
 * credit as long as it opens for anyone who looks for it.
 */
export function compactCredit(map: Leaflet.Map): void {
	const el = map.attributionControl?.getContainer();
	if (!el) return;
	el.classList.add("atlas-credit");
	el.tabIndex = 0;
	el.setAttribute("role", "button");
	el.setAttribute("aria-label", "Map data credit");
	el.addEventListener("click", (e) => {
		// A tap on the open credit's link follows it; anywhere else toggles.
		if ((e.target as HTMLElement).closest("a")) return;
		el.classList.toggle("is-open");
	});
}

let engine: Promise<typeof import("@maplibre/maplibre-gl-leaflet")> | null = null;

function loadEngine() {
	engine ??= (async () => {
		const [maplibre, workerUrl] = await Promise.all([
			import("maplibre-gl"),
			// MapLibre finds its worker next to its own module by default, which
			// is not where the bundler puts either of them.
			import("maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url").then((m) => m.default),
			import("maplibre-gl/dist/maplibre-gl.css"),
		]);
		maplibre.setWorkerUrl(workerUrl);
		return import("@maplibre/maplibre-gl-leaflet");
	})();
	engine.catch(() => (engine = null));
	return engine;
}

/**
 * The MapLibre style for `style`, or null when the box holds no map files yet.
 * Throws when the box cannot be reached (a restart, say), so the caller can
 * ask again rather than conclude there are no maps. For a MapLibre map that
 * draws the atlas directly, rather than the Leaflet-wrapped `atlasLayer` below.
 */
export async function atlasStyle(style: AtlasStyle): Promise<StyleSpecification | null> {
	return buildStyle(style, await loadSources());
}

/**
 * The deepest zoom at which the box's maps still have detail at a point:
 * street level with buildings in home's squares, streets in the regions you
 * have visited, only the world's big roads elsewhere. A map opened closer
 * than this shows an empty gray square. With no map files at all, the map
 * draws its own marks alone, at street level.
 */
export async function detailZoomAt(lat: number, lon: number): Promise<number> {
	const have = await loadSources().catch(() => null);
	if (!have) return 16;
	const inside = (squares: number[][]) => squares.some(([w, s, e, n]) => lon >= w && lon <= e && lat >= s && lat <= n);
	if (inside(have.home)) return 17;
	if (inside(have.visited)) return 15;
	return have.world ? 10 : 16;
}

/**
 * The basemap layer for `style`, or null when the box holds no map files yet
 * (or cannot be reached): the container's own background shows and every
 * overlay still draws. The caller adds and removes the layer, so a map torn
 * down while this was loading is not resurrected.
 */
export async function atlasLayer(style: AtlasStyle): Promise<Leaflet.Layer | null> {
	try {
		const spec = await buildStyle(style, await loadSources());
		if (!spec) return null;
		const { maplibreGL } = await loadEngine();
		return maplibreGL({ style: spec, interactive: false });
	} catch (e) {
		console.warn("atlas: basemap unavailable", e);
		return null;
	}
}

/**
 * Put the basemap for the app's theme on `map`, and change it when the theme
 * changes. `onChange` runs each time with the layer now on the map, or null
 * when the box holds no map files. Returns a function that stops following
 * the theme; call it before removing the map.
 */
export function themedBasemap(map: Leaflet.Map, onChange?: (layer: Leaflet.Layer | null) => void): () => void {
	let current: Leaflet.Layer | null = null;
	let turn = 0;
	let stopped = false;
	const dress = async () => {
		const mine = ++turn;
		const layer = await atlasLayer(isDarkTheme() ? "dark" : "light");
		// A later theme change, or the map's removal, overtook this load.
		if (stopped || mine !== turn) return;
		current?.remove();
		current = layer;
		layer?.addTo(map);
		onChange?.(layer);
	};
	const restyle = () => void dress();
	window.addEventListener("themechange", restyle);
	void dress();
	return () => {
		stopped = true;
		window.removeEventListener("themechange", restyle);
	};
}
