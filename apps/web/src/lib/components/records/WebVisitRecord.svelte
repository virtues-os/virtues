<script lang="ts">
	/** A web page you opened (`data_activity_web_browsing`): the site, the time, and a link back. */
	import Facts from "./Facts.svelte";
	import { date, str, timeOfDay } from "./format";
	import type { RecordViewProps } from "./index";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	const url = $derived.by(() => {
		const u = str(row, "url");
		return u && /^https?:\/\//.test(u) ? u : null;
	});
	const at = $derived(date(row, "occurred_at"));
</script>

<Facts
	facts={[
		str(row, "domain") ? { label: "Site", value: str(row, "domain") ?? "" } : null,
		at ? { label: "Opened at", value: timeOfDay(at) } : null,
		url ? { label: "Page", value: "Open the page", href: url } : null,
	]}
/>
