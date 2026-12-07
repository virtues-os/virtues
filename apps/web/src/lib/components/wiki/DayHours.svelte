<!--
	DayHours: the day from midnight to midnight, under its story.

	The day line is the chart kit's `dayline` (chat/show/marks/dayline.js),
	drawn from the day's timeline events: a stretch for each event, a thin
	line for travel, bare track where nothing was recorded. "Show it as a
	list" opens the same stretches as rows, with the unrecorded hours named.
	Under the day line is the map of the day (DayRouteMaps), the page's one
	map of where the phone was. It pans and zooms with a mouse and stays
	still under a finger, so a touch on it scrolls the page. A day with no
	location has no map.
	Under it is the way on to every record of the day, with how many there
	are of each kind. A day with records and no events (a day still to come,
	with its calendar) has the link alone, and a day with more stretches than
	the chart reads has its list alone.

	The chart reads times on the day's own clock, so on a day the clocks
	change a stretch across the change is drawn by its clock times while the
	list gives the time it really took. On today, the hours still to come are
	not counted as unrecorded.

	With names hidden the chart, the list and the map are blurred and taken
	out of reach: an event's name can hold a person's or a place's, the chart
	draws on a canvas, with a spoken label, that the veil cannot reach, and
	the map shows where you were.
-->
<script lang="ts">
	import ShowMark from "$lib/components/chat/show/ShowMark.svelte";
	import type { ShowOutput } from "$lib/components/chat/show/show";
	import { veil } from "$lib/stores/veil.svelte";
	import { stepDay } from "$lib/timeline/day";
	import { dayStartIn } from "$lib/wiki/dayArticle";
	import { DAYLINE_MAX_ROWS, dayStretches, daylineRows, lengthWords, wallClock } from "$lib/wiki/dayHours";
	import { usableZone } from "$lib/wiki/dayLine";
	import type { DayRoute } from "$lib/wiki/dayRoute";
	import type { DayEvent } from "$lib/wiki/types";
	import DayCard from "./DayCard.svelte";
	import DayRouteMaps from "./DayRouteMaps.svelte";
	import TextAction from "$lib/components/TextAction.svelte";

	interface Props {
		events: DayEvent[];
		/** The page's day, `YYYY-MM-DD`. */
		date: string;
		/** The zone the day was windowed in; null reads it in this device's zone. */
		timezone: string | null;
		/** How many records the day has of each kind, as the records table names them. */
		kinds: { name: string; count: number }[];
		/** Where the phone was this day; null on a day with no location. */
		route?: DayRoute | null;
		/** Open every record of the day. */
		onrecords: () => void;
	}

	let { events, date, timezone, kinds, route = null, onrecords }: Props = $props();

	const mapped = $derived(!!route && (!!route.city || !!route.long));
	/** A map that pans under a finger would hold the page's scroll. */
	const finePointer = typeof window !== "undefined" && window.matchMedia("(pointer: fine)").matches;

	/** A zone this device does not know reads as this device's, as a missing one does. */
	const zone = $derived(usableZone(timezone) ?? Intl.DateTimeFormat().resolvedOptions().timeZone);
	const dayStart = $derived(dayStartIn(date, zone));
	const dayEnd = $derived(dayStartIn(stepDay(date, 1), zone));

	const stretches = $derived(dayStretches(events, dayStart, dayEnd));
	const rows = $derived(daylineRows(stretches, zone, dayEnd));

	const drawn = $derived(rows.length > 0 && rows.length <= DAYLINE_MAX_ROWS);
	/** Now on the day's clock while the day is still going, else nothing. */
	const until = $derived.by(() => {
		const now = Date.now();
		return now >= dayStart && now < dayEnd ? wallClock(now, zone) : undefined;
	});

	const line = $derived<ShowOutput & { mark: "dayline" }>({
		kind: "timeline",
		mark: "dayline",
		columns: ["start", "end", "label", "mode"],
		rows,
		until,
	});

	const clock = (t: number) => new Date(t).toLocaleTimeString("en-US", { timeZone: zone, hour: "numeric", minute: "2-digit" });

	const total = $derived(kinds.reduce((n, k) => n + k.count, 0));
	/** "Messages 63 · Email 62": each kind kept whole, so a line breaks only between kinds. */
	const counts = $derived(
		[...kinds]
			.sort((a, b) => b.count - a.count || a.name.localeCompare(b.name))
			.map((k) => `${k.name} ${k.count.toLocaleString("en-US")}`.replaceAll(" ", " "))
			.join(" · "),
	);

	let listed = $state(false);
	let records: HTMLParagraphElement | null = $state(null);

	/** Bring the way to the records back into view with focus on it, for whoever returns from them. */
	export function focusRecords() {
		const all = records?.querySelector("button");
		all?.scrollIntoView({ block: "center" });
		all?.focus({ preventScroll: true });
	}
</script>

{#if rows.length || mapped || total}
	<section class="day-hours" aria-labelledby={rows.length || mapped ? "day-hours-title" : undefined} aria-label={rows.length || mapped ? undefined : "This day's records"}>
		{#if rows.length || mapped}
			<h2 id="day-hours-title">The day, hour by hour</h2>
		{/if}
		{#if rows.length}
			<DayCard>
				<div class:hidden-names={veil.hiding} inert={veil.hiding} aria-hidden={veil.hiding ? "true" : undefined}>
					{#if drawn}<ShowMark out={line} />{/if}
					{#if listed || !drawn}
						<ol class="list">
							{#each stretches as s (s.id)}
								<li class:quiet={s.unknown}>
									<span class="at">{clock(s.start)}</span>
									<span class="what">{s.unknown ? "Nothing recorded" : s.label}</span>
									<span class="for">{lengthWords(s.end - s.start)}</span>
								</li>
							{/each}
						</ol>
					{/if}
				</div>
				{#if drawn}
					<button type="button" class="toggle" aria-expanded={listed} onclick={() => (listed = !listed)}>
						{listed ? "Hide the list" : "Show it as a list"}
					</button>
				{/if}
			</DayCard>
		{/if}
		{#if route && mapped}
			<div class="map" role="group" aria-label="Where you were this day" class:hidden-names={veil.hiding} inert={veil.hiding} aria-hidden={veil.hiding ? "true" : undefined}>
				<DayRouteMaps {route} height={300} interactive={finePointer} />
			</div>
		{/if}
		<p class="records" bind:this={records}>
			<TextAction onclick={onrecords}
				>{total === 0 ? "See this day's records" : `See ${total === 1 ? "the 1 record" : `all ${total.toLocaleString("en-US")} records`} from this day`} →</TextAction
			>
		</p>
		{#if total}<p class="kinds">{counts}</p>{/if}
	</section>
{/if}

<style>
	.day-hours {
		margin-top: 3.5rem;
		padding-top: 1.75rem;
		border-top: 1px solid var(--color-border);
		font-family: var(--font-sans);
	}

	h2 {
		margin: 0 0 1rem;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 1.5rem;
		line-height: 1.3;
		color: var(--color-foreground);
	}

	.hidden-names {
		filter: blur(4px);
		user-select: none;
	}

	/* Under the day line; first under the heading on a day with no events. */
	.map:not(:first-of-type) {
		margin-top: 0.75rem;
	}

	.list {
		margin: 0.5rem 0 0;
		padding: 0;
		list-style: none;
		font-size: 0.9375rem;
		line-height: 1.35;
		color: var(--color-foreground);
	}

	.list li {
		display: grid;
		grid-template-columns: 5.25rem minmax(0, 1fr) auto;
		column-gap: 0.75rem;
		align-items: baseline;
		padding: 0.5rem 0;
		border-bottom: 1px solid var(--color-border-subtle);
	}

	.list li:last-child {
		border-bottom: none;
	}

	.at,
	.for {
		font-size: 0.8125rem;
		color: var(--color-foreground-subtle);
		font-variant-numeric: tabular-nums;
	}

	.quiet .what {
		color: var(--color-foreground-subtle);
	}

	.toggle {
		border: none;
		background: none;
		padding: 0;
		font: inherit;
		color: var(--color-primary);
		cursor: pointer;
	}

	.toggle {
		display: block;
		margin-top: 0.25rem;
		font-size: 0.8125rem;
	}

	.toggle:hover {
		color: var(--color-foreground);
	}

	.records {
		margin: 0.875rem 0 0;
		font-size: 0.875rem;
		line-height: 1.4;
	}

	/* Straight under the rule when the day has no line to draw. */
	.day-hours > .records:first-child {
		margin-top: 0;
	}

	.kinds {
		margin: 0.25rem 0 0;
		font-size: 0.8125rem;
		line-height: 1.45;
		color: var(--color-foreground-subtle);
		font-variant-numeric: tabular-nums;
	}
</style>
