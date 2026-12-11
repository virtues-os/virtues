<script lang="ts">
	/**
	 * One location fix (`data_location_point`): where your phone was, on your
	 * server's own map, with how sure it was and how fast it moved.
	 */
	import ShowMap from "$lib/components/chat/show/ShowMap.svelte";
	import { units } from "$lib/stores/units.svelte";
	import { formatDistance } from "$lib/utils/units";
	import Facts from "./Facts.svelte";
	import { date, num, timeOfDay } from "./format";
	import type { RecordViewProps } from "./index";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	const lat = $derived(num(row, "latitude"));
	const lon = $derived(num(row, "longitude"));
	const at = $derived(date(row, "occurred_at"));
	const accuracy = $derived(num(row, "horizontal_accuracy"));
	const altitude = $derived(num(row, "altitude"));
	/** Speed arrives in meters per second; a negative one means the phone could not tell. */
	const speed = $derived.by(() => {
		const ms = num(row, "speed");
		if (ms === null || ms < 0) return null;
		return units.current === "metric" ? `${Math.round(ms * 3.6)} km/h` : `${Math.round(ms * 2.236936)} mph`;
	});
</script>

<div class="view">
	{#if lat !== null && lon !== null}
		<div class="map"><ShowMap rows={[{ lat, lon, label: at ? timeOfDay(at) : "Here" }]} readout={false} /></div>
	{/if}
	<Facts
		facts={[
			accuracy !== null ? { label: "Accurate to", value: formatDistance(accuracy, units.current) } : null,
			speed ? { label: "Speed", value: speed } : null,
			altitude !== null ? { label: "Altitude", value: formatDistance(altitude, units.current) } : null,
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
