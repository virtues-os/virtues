<script lang="ts">
	/**
	 * A workout (`data_health_workout`): how long, how far, the energy burned
	 * and the heart rate, in your units. A run, walk or hike also gets its pace.
	 */
	import { units } from "$lib/stores/units.svelte";
	import { formatDistance } from "$lib/utils/units";
	import Facts from "./Facts.svelte";
	import { date, minutesBetween, minutesLabel, num, str, timeRange } from "./format";
	import type { RecordViewProps } from "./index";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	const start = $derived(date(row, "started_at"));
	const end = $derived(date(row, "ended_at"));
	const minutes = $derived(num(row, "duration_minutes") ?? minutesBetween(start, end));
	const km = $derived(num(row, "distance_km"));

	const pace = $derived.by(() => {
		if (!minutes || !km || km <= 0 || !/run|walk|hik/i.test(str(row, "workout_type") ?? "")) return null;
		const per = units.current === "metric" ? km : km / 1.609344;
		const m = minutes / per;
		const whole = Math.floor(m);
		const sec = Math.round((m - whole) * 60);
		const [mm, ss] = sec === 60 ? [whole + 1, 0] : [whole, sec];
		return `${mm}:${String(ss).padStart(2, "0")} per ${units.current === "metric" ? "km" : "mile"}`;
	});

	const calories = $derived(num(row, "calories_burned"));
	const avg = $derived(num(row, "avg_heart_rate"));
	const max = $derived(num(row, "max_heart_rate"));
</script>

<Facts
	facts={[
		minutes ? { label: "Time", value: minutesLabel(minutes) } : null,
		km ? { label: "Distance", value: formatDistance(km * 1000, units.current) } : null,
		pace ? { label: "Pace", value: pace } : null,
		calories ? { label: "Energy", value: `${Math.round(calories).toLocaleString()} kcal` } : null,
		avg ? { label: "Average heart rate", value: `${Math.round(avg)} bpm` } : null,
		max ? { label: "Highest heart rate", value: `${Math.round(max)} bpm` } : null,
		{ label: "When", value: timeRange(start, end) ?? "" },
	]}
/>
