<script lang="ts">
	/**
	 * A calendar event (`data_calendar_event`): when and where, your reply, the
	 * people invited, and the event's notes. Attendees arrive as raw handles
	 * (an address or a number), so they are listed as the calendar sent them.
	 */
	import { initials } from "$lib/utils/initials";
	import Facts from "./Facts.svelte";
	import { date, minutesBetween, minutesLabel, plainText, str, strings, timeRange } from "./format";
	import type { RecordViewProps } from "./index";
	import Section from "./Section.svelte";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	const start = $derived(date(row, "started_at"));
	const end = $derived(date(row, "ended_at"));
	const allDay = $derived(row.is_all_day === true);

	/** Calendar reply codes as words. A code this list does not know shows as sent. */
	const REPLY: Record<string, string> = {
		accepted: "Going",
		declined: "Not going",
		tentative: "Maybe",
		needsaction: "No reply",
	};
	const reply = $derived.by(() => {
		const r = str(row, "response_status");
		return r ? (REPLY[r.toLowerCase().replace(/[\s_]/g, "")] ?? r) : null;
	});
	const cancelled = $derived(str(row, "status")?.toLowerCase() === "cancelled");

	const organizer = $derived(str(row, "organizer_identifier"));
	const attendees = $derived(strings(row, "attendee_identifiers"));
	const link = $derived.by(() => {
		const u = str(row, "external_url");
		return u && /^https?:\/\//.test(u) ? u : null;
	});
	const notes = $derived.by(() => {
		const d = str(row, "description");
		return d ? plainText(d) : "";
	});

	/** An address's letters come from the part before the @, "david.okafor" as DO. */
	function badge(handle: string): string {
		return initials(handle.split("@")[0].replace(/[._-]+/g, " "));
	}

	const length = $derived(allDay ? null : minutesBetween(start, end));
</script>

<div class="view">
	<Facts
		facts={[
			{ label: "When", value: allDay ? "All day" : (timeRange(start, end) ?? "") },
			length ? { label: "Length", value: minutesLabel(length) } : null,
			cancelled ? { label: "Status", value: "Cancelled" } : null,
			reply ? { label: "Your reply", value: reply } : null,
			{ label: "Where", value: str(row, "location_name") ?? "" },
			{ label: "Calendar", value: str(row, "calendar_name") ?? "" },
			row.series_id ? { label: "Repeats", value: "Yes" } : null,
			link ? { label: "Link", value: "Open the event", href: link } : null,
		]}
	/>

	{#if attendees.length || organizer}
		<Section title="People">
			<ul class="people">
				{#if organizer && !attendees.includes(organizer)}
					<li><span class="avatar" aria-hidden="true">{badge(organizer)}</span><span class="who">{organizer}</span><span class="role">Organizer</span></li>
				{/if}
				{#each attendees as a (a)}
					<li>
						<span class="avatar" aria-hidden="true">{badge(a)}</span>
						<span class="who">{a}</span>
						{#if a === organizer}<span class="role">Organizer</span>{/if}
					</li>
				{/each}
			</ul>
		</Section>
	{/if}

	{#if notes}
		<Section title="Notes">
			<p class="notes">{notes}</p>
		</Section>
	{/if}
</div>

<style>
	.view {
		display: flex;
		flex-direction: column;
		gap: 2.25rem;
	}
	.people {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.people li {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		padding: 0.55rem 0;
		border-top: 1px solid var(--color-border);
		font-size: 0.9rem;
		min-width: 0;
	}
	.avatar {
		flex: none;
		width: 1.9rem;
		height: 1.9rem;
		border-radius: 50%;
		display: grid;
		place-items: center;
		background: var(--color-surface-elevated);
		color: var(--color-foreground-muted);
		font-size: 0.7rem;
	}
	.who {
		flex: 1;
		min-width: 0;
		color: var(--color-foreground);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.role {
		font-size: 0.8rem;
		color: var(--color-foreground-subtle);
	}
	.notes {
		margin: 0;
		font-size: 0.95rem;
		line-height: 1.6;
		color: var(--color-foreground);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
</style>
