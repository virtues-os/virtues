<script lang="ts">
	/**
	 * One health measurement: a heart rate, a heart rate variability, a step
	 * count or a wrist temperature. The number leads, in your units, with when
	 * it was measured under it.
	 */
	import { units } from "$lib/stores/units.svelte";
	import FigurePanel from "./FigurePanel.svelte";
	import { date, longDate, num, str, timeOfDay, timeRange } from "./format";
	import type { RecordViewProps } from "./index";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);
	const table = $derived((record.table_name || record.ontology).replace(/^data_/, ""));

	const figure = $derived.by(() => {
		switch (table) {
			case "health_heart_rate": {
				const v = num(row, "bpm");
				return v === null ? null : `${Math.round(v)} bpm`;
			}
			case "health_hrv": {
				const v = num(row, "hrv_ms");
				return v === null ? null : `${Math.round(v)} ms`;
			}
			case "health_steps": {
				const v = num(row, "step_count");
				return v === null ? null : `${Math.round(v).toLocaleString()} ${v === 1 ? "step" : "steps"}`;
			}
			case "health_wrist_temperature": {
				const v = num(row, "temperature_celsius");
				// A wrist temperature moves by tenths of a degree, so it keeps one decimal.
				if (v === null) return null;
				return units.current === "metric" ? `${v.toFixed(1)} °C` : `${((v * 9) / 5 + 32).toFixed(1)} °F`;
			}
			default:
				return null;
		}
	});

	const when = $derived.by(() => {
		const at = date(row, "occurred_at");
		if (at) return `Measured at ${timeOfDay(at)}`;
		const night = str(row, "night_of");
		if (night) {
			const d = new Date(`${night}T12:00:00`);
			return Number.isNaN(d.getTime()) ? null : `The night of ${longDate(d)}`;
		}
		const span = timeRange(date(row, "started_at"), date(row, "ended_at"));
		return span ? `From ${span}` : null;
	});
</script>

<FigurePanel label="Measurement" {figure} note={when} />
