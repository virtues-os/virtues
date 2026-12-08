<script lang="ts">
	/**
	 * Something you listened to (`data_activity_listening`): a song or an
	 * episode, who made it, and how much of it you played.
	 */
	import Facts from "./Facts.svelte";
	import { date, num, secondsLabel, str, timeRange } from "./format";
	import type { RecordViewProps } from "./index";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	const played = $derived(num(row, "played_ms"));
	const link = $derived.by(() => {
		const u = str(row, "uri");
		return u && /^https?:\/\//.test(u) ? u : null;
	});
</script>

<Facts
	facts={[
		str(row, "artist_name") ? { label: "By", value: str(row, "artist_name") ?? "" } : null,
		str(row, "album_name") ? { label: "Album", value: str(row, "album_name") ?? "" } : null,
		played ? { label: "Played for", value: secondsLabel(played / 1000) } : null,
		row.is_skipped === true ? { label: "Skipped", value: "Yes" } : null,
		row.is_shuffle === true ? { label: "Shuffle", value: "On" } : null,
		{ label: "When", value: timeRange(date(row, "started_at"), date(row, "ended_at")) ?? "" },
		link ? { label: "Link", value: "Open it", href: link } : null,
	]}
/>
