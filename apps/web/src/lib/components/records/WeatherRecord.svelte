<script lang="ts">
	/**
	 * The weather at one hour (`data_environment_weather`): the temperature,
	 * the sky, and the rest of the reading in your units. A forecast says so.
	 */
	import { units } from "$lib/stores/units.svelte";
	import { formatTemperature } from "$lib/utils/units";
	import FigurePanel from "./FigurePanel.svelte";
	import { date, num, timeOfDay } from "./format";
	import type { RecordViewProps } from "./index";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	function temp(key: string): string | null {
		const c = num(row, key);
		return c === null ? null : formatTemperature(c, units.current, { scale: true });
	}

	// The sky is the page title (records/index.ts), so the note only marks a forecast.
	const note = $derived(row.is_forecast === true ? "Forecast" : null);

	const highLow = $derived.by(() => {
		const hi = num(row, "temp_max_c");
		const lo = num(row, "temp_min_c");
		return hi === null || lo === null ? null : `${formatTemperature(hi, units.current)} / ${formatTemperature(lo, units.current)}`;
	});
	const rain = $derived.by(() => {
		const mm = num(row, "precipitation_mm");
		if (mm === null) return null;
		return units.current === "metric" ? `${mm.toFixed(1)} mm` : `${(mm / 25.4).toFixed(2)} in`;
	});
	const wind = $derived.by(() => {
		const kph = num(row, "wind_kph");
		if (kph === null) return null;
		return units.current === "metric" ? `${Math.round(kph)} km/h` : `${Math.round(kph / 1.609344)} mph`;
	});
	const humidity = $derived(num(row, "humidity_pct"));
	const sunrise = $derived(date(row, "sunrise"));
	const sunset = $derived(date(row, "sunset"));
</script>

<FigurePanel
	label="Weather"
	figure={temp("temperature_c")}
	{note}
	lines={[
		temp("apparent_c") ? { label: "Feels like", value: temp("apparent_c") ?? "" } : null,
		highLow ? { label: "High and low", value: highLow } : null,
		humidity !== null ? { label: "Humidity", value: `${Math.round(humidity)}%` } : null,
		rain ? { label: "Rain", value: rain } : null,
		wind ? { label: "Wind", value: wind } : null,
		sunrise ? { label: "Sunrise", value: timeOfDay(sunrise) } : null,
		sunset ? { label: "Sunset", value: timeOfDay(sunset) } : null,
	]}
/>
