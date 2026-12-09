<script lang="ts">
	/**
	 * A stretch of time in one app on your Mac (`data_activity_app_session`):
	 * which window, and for how long.
	 */
	import Facts from "./Facts.svelte";
	import { date, minutesBetween, minutesLabel, str, timeRange } from "./format";
	import type { RecordViewProps } from "./index";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	const start = $derived(date(row, "started_at"));
	const end = $derived(date(row, "ended_at"));
	const length = $derived(minutesBetween(start, end));
</script>

<Facts
	facts={[
		str(row, "window_title") ? { label: "Window", value: str(row, "window_title") ?? "" } : null,
		length ? { label: "Length", value: minutesLabel(length) } : null,
		{ label: "When", value: timeRange(start, end) ?? "" },
		row.is_open === true ? { label: "Still open", value: "Yes" } : null,
	]}
/>
