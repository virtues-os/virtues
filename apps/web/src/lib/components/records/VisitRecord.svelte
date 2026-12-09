<script lang="ts">
	/**
	 * A place visit (`data_location_visit`): the place on your server's own map,
	 * when you arrived and left, and how long you stayed.
	 */
	import ShowMap from "$lib/components/chat/show/ShowMap.svelte";
	import Facts from "./Facts.svelte";
	import { date, minutesBetween, minutesLabel, num, str, timeOfDay } from "./format";
	import type { RecordViewProps } from "./index";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	const start = $derived(date(row, "started_at"));
	const end = $derived(date(row, "ended_at"));
	const stayed = $derived(num(row, "duration_minutes") ?? minutesBetween(start, end));
	const lat = $derived(num(row, "latitude"));
	const lon = $derived(num(row, "longitude"));
	const place = $derived(str(row, "place_name") ?? "This place");
</script>

<div class="view">
	{#if lat !== null && lon !== null}
		<div class="map">
			<ShowMap rows={[{ lat, lon, label: place }]} readout={false} />
		</div>
	{/if}

	<Facts
		facts={[
			start ? { label: "Arrived", value: timeOfDay(start) } : null,
			end ? { label: "Left", value: timeOfDay(end) } : null,
			stayed ? { label: "Stayed", value: minutesLabel(stayed) } : null,
		]}
	/>
</div>

<style>
	.view {
		display: flex;
		flex-direction: column;
		gap: 2.25rem;
	}
	.map {
		border-radius: var(--radius-xl);
		overflow: hidden;
	}
</style>
