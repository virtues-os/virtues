<!--
	DayHours: the day from midnight to midnight, under its story.

	The day line is the chart kit's `dayline` (chat/show/marks/dayline.js),
	drawn from the day's timeline events: a stretch for each event, a thin
	line for travel, bare track where nothing was recorded. "Show it as a
	list" opens the same stretches as rows, with the unrecorded hours named.
	Under it is the way on to every record of the day, with how many there
	are of each kind.

	With names hidden the chart and the list are blurred: an event's name can
	hold a person's or a place's, and the chart draws on a canvas the veil
	cannot reach.
-->
<script lang="ts">
	import ShowMark from "$lib/components/chat/show/ShowMark.svelte";
	import type { ShowOutput } from "$lib/components/chat/show/show";
	import { veil } from "$lib/stores/veil.svelte";
	import { stepDay } from "$lib/timeline/day";
	import { dayStartIn } from "$lib/wiki/dayArticle";
	import type { DayEvent } from "$lib/wiki/types";
	import DayCard from "./DayCard.svelte";

	interface Props {
		events: DayEvent[];
		/** The page's day, `YYYY-MM-DD`. */
		date: string;
		/** The zone the day was windowed in; null reads it in this device's zone. */
		timezone: string | null;
		/** How many records the day has of each kind, as the records table names them. */
		kinds: { name: string; count: number }[];
		/** Open every record of the day. */
		onrecords: () => void;
	}

	let { events, date, timezone, kinds, onrecords }: Props = $props();

	const zone = $derived(timezone ?? Intl.DateTimeFormat().resolvedOptions().timeZone);
	const dayStart = $derived(dayStartIn(date, zone));
	const dayEnd = $derived(dayStartIn(stepDay(date, 1), zone));

	type Stretch = { id: string; start: number; end: number; label: string; travel: boolean; unknown: boolean };

	/** The day's events, cut to the day, in order. A hidden event is left out. */
	const stretches = $derived<Stretch[]>(
		events
			.filter((e) => !e.userHidden)
			.map((e) => ({
				id: e.id,
				start: Math.max(e.startTime.getTime(), dayStart),
				end: Math.min(e.endTime.getTime(), dayEnd),
				label: e.userLabel ?? e.autoLabel,
				travel: !!e.isTransit,
				unknown: !!e.isUnknown,
			}))
			.filter((s) => s.end > s.start)
			.sort((a, b) => a.start - b.start),
	);

	/** An instant on the day's own clock, as the chart reads it: no offset, so
	 *  the day drawn is the day lived on a device in any zone. */
	function wall(t: number): string {
		const p = Object.fromEntries(
			new Intl.DateTimeFormat("en-CA", {
				timeZone: zone,
				hourCycle: "h23",
				year: "numeric",
				month: "2-digit",
				day: "2-digit",
				hour: "2-digit",
				minute: "2-digit",
				second: "2-digit",
			})
				.formatToParts(new Date(t))
				.map((x) => [x.type, x.value]),
		);
		return `${p.year}-${p.month}-${p.day}T${p.hour}:${p.minute}:${p.second}`;
	}

	const recorded = $derived(stretches.filter((s) => !s.unknown));

	const line = $derived<ShowOutput & { mark: "dayline" }>({
		kind: "timeline",
		mark: "dayline",
		columns: ["start", "end", "label", "mode"],
		// The last second of the day stays on the day, so the chart never
		// reads a stretch that ends at midnight as the next day's.
		rows: recorded.map((s) => ({
			start: wall(s.start),
			end: wall(Math.min(s.end, dayEnd - 1000)),
			label: s.label,
			mode: s.travel ? "Travel" : null,
		})),
	});

	const clock = (t: number) => new Date(t).toLocaleTimeString("en-US", { timeZone: zone, hour: "numeric", minute: "2-digit" });

	function length(ms: number): string {
		const total = Math.max(1, Math.round(ms / 60_000));
		const h = Math.floor(total / 60);
		const m = total % 60;
		if (!h) return `${m}m`;
		return m ? `${h}h ${m}m` : `${h}h`;
	}

	const total = $derived(kinds.reduce((n, k) => n + k.count, 0));
	const byCount = $derived([...kinds].sort((a, b) => b.count - a.count || a.name.localeCompare(b.name)));

	let listed = $state(false);
</script>

{#if recorded.length || total}
	<section class="day-hours" aria-label="The day, hour by hour">
		<h2>The day, hour by hour</h2>
		{#if recorded.length}
			<DayCard>
				<div class:hidden-names={veil.hiding}>
					<ShowMark out={line} />
					{#if listed}
						<ol class="list">
							{#each stretches as s (s.id)}
								<li class:quiet={s.unknown}>
									<span class="at">{clock(s.start)}</span>
									<span class="what">{s.unknown ? "Nothing recorded" : s.label}</span>
									<span class="for">{length(s.end - s.start)}</span>
								</li>
							{/each}
						</ol>
					{/if}
				</div>
				<button type="button" class="toggle" aria-expanded={listed} onclick={() => (listed = !listed)}>
					{listed ? "Hide the list" : "Show it as a list"}
				</button>
			</DayCard>
		{/if}
		{#if total}
			<p class="records">
				<button type="button" class="all" onclick={onrecords}>See {total === 1 ? "the 1 record" : `all ${total.toLocaleString("en-US")} records`} from this day →</button>
			</p>
			<p class="kinds">
				{#each byCount as k, i (k.name)}{#if i > 0}<span class="dot" aria-hidden="true">·</span>{/if}<span>{k.name} {k.count.toLocaleString("en-US")}</span>{/each}
			</p>
		{/if}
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

	.toggle,
	.all {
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

	.toggle:hover,
	.all:hover {
		color: var(--color-foreground);
	}

	.records {
		margin: 0.875rem 0 0;
		font-size: 0.875rem;
		line-height: 1.4;
	}

	.kinds {
		margin: 0.25rem 0 0;
		font-size: 0.8125rem;
		line-height: 1.45;
		color: var(--color-foreground-subtle);
		font-variant-numeric: tabular-nums;
	}

	.kinds span:not(.dot) {
		white-space: nowrap;
	}

	.kinds .dot {
		margin: 0 0.4em;
		color: var(--color-foreground-disabled);
	}
</style>
