<!--
	DaysChronicle.svelte

	The wiki's temporal spine: the recent record as a month-grouped
	chronicle. The Days section's Activity heatmap sits above it, so this
	draws no calendar of its own. Each day is one line — date,
	then the first sentence of the article's lede if the night's narration has
	run, an honest "unwritten" stub if it hasn't. Reads like an annal, not a
	feed. (The narrator no longer writes an epigraph — that line drifted into
	ungrounded poetry — so the lede, which traces to the events, is the caption.)
-->

<script lang="ts">
	import { onMount } from 'svelte';
	import TextAction from '$lib/components/TextAction.svelte';
	import { getLocalDateSlug } from '$lib/utils/dateUtils';
	import { listDayActivity, listDays, type DayActivityApi } from '$lib/wiki/api';
	import { ledeSentence } from '$lib/wiki/lede';
	import { veilMarks } from '$lib/wiki/dayArticle';
	import { veiled } from '$lib/actions/veil';
	import { veil } from '$lib/stores/veil.svelte';
	import { prefetchOnHover } from '$lib/tabs/prefetch';

	interface Props {
		onOpenDay: (slug: string) => void;
	}

	let { onOpenDay }: Props = $props();

	interface DayRow {
		slug: string;
		dayLabel: string; // "Mon 28"
		lede: string | null;
		/** The lede's ⟦ ⟧-marked phrases, hidden while the veil is on. */
		phrases: string[];
		narrated: boolean;
		eventCount: number;
	}

	interface MonthGroup {
		key: string;
		label: string; // "July 2026"
		days: DayRow[];
		narratedCount: number;
	}

	const CHRONICLE_DAYS = 180;

	let loading = $state(true);
	let months = $state<MonthGroup[]>([]);

	let failed = $state(false);

	onMount(load);

	async function load() {
		loading = true;
		failed = false;
		try {
			const end = new Date();
			const listStart = new Date();
			listStart.setDate(listStart.getDate() - CHRONICLE_DAYS);

			const [activity, days] = await Promise.all([
				// The counts only decorate the list: without them the days still show.
				listDayActivity(getLocalDateSlug(listStart), getLocalDateSlug(end)).catch(
					() => [] as DayActivityApi[]
				),
				listDays(getLocalDateSlug(listStart), getLocalDateSlug(end)),
			]);

			const countByDate = new Map<string, DayActivityApi>(
				activity.map((a) => [a.date, a])
			);

			// listDays comes back date DESC — group in place.
			const grouped = new Map<string, MonthGroup>();
			for (const day of days) {
				const date = new Date(day.date + 'T12:00:00');
				const key = day.date.slice(0, 7);
				let group = grouped.get(key);
				if (!group) {
					group = {
						key,
						label: date.toLocaleDateString('en-US', {
							month: 'long',
							year: 'numeric',
						}),
						days: [],
						narratedCount: 0,
					};
					grouped.set(key, group);
				}
				const narrated = day.article != null && day.article !== '';
				if (narrated) group.narratedCount += 1;
				const marked = veilMarks(ledeSentence(day.article) ?? '');
				group.days.push({
					slug: day.date,
					dayLabel: date.toLocaleDateString('en-US', {
						weekday: 'short',
						day: 'numeric',
					}),
					lede: marked.markdown || null,
					phrases: marked.phrases,
					narrated,
					eventCount: countByDate.get(day.date)?.event_count ?? 0,
				});
			}
			months = [...grouped.values()];
		} catch (e) {
			console.error('Failed to load chronicle:', e);
			failed = true;
		} finally {
			loading = false;
		}
	}
</script>

<div class="chronicle">
	{#if loading}
		<p class="quiet">Loading the record…</p>
	{:else if failed}
		<p class="quiet">Your server couldn't load your days. <TextAction inline onclick={load}>Try again</TextAction></p>
	{:else if months.length === 0}
		<p class="quiet">
			No days on record yet. Entries appear here as your sources come in.
		</p>
	{:else}
		{#each months as month (month.key)}
			<section class="month">
				<header class="month-head">
					<h2>{month.label}</h2>
					<span class="month-note">
						{month.days.length}
						{month.days.length === 1 ? 'day' : 'days'} · {month.narratedCount} narrated
					</span>
				</header>
				<ol class="days">
					{#each month.days as day (day.slug)}
						<li>
							<button class="day" onclick={() => onOpenDay(day.slug)} {@attach prefetchOnHover(`/day/day_${day.slug}`)}>
								<span class="day-date">{day.dayLabel}</span>
								{#if day.lede}
									<span
										class="day-lede"
										use:veiled={{ hiding: veil.hiding, phrases: day.phrases }}>{day.lede}</span
									>
								{:else}
									<span class="day-stub">Unwritten</span>
								{/if}
								{#if day.eventCount > 0}
									<span class="day-count"
										>{day.eventCount}
										{day.eventCount === 1 ? 'event' : 'events'}</span
									>
								{/if}
							</button>
						</li>
					{/each}
				</ol>
			</section>
		{/each}
	{/if}
</div>

<style>
	.chronicle {
		display: flex;
		flex-direction: column;
		gap: 2.5rem;
	}

	.quiet {
		font-size: 0.875rem;
		color: var(--color-foreground-subtle);
		margin: 0;
	}

	.month-head {
		display: flex;
		align-items: baseline;
		gap: 0.75rem;
		border-bottom: 1px solid var(--color-border);
		padding-bottom: 0.5rem;
		margin-bottom: 0.25rem;
	}

	/* The 500 here was the only thing separating a month from the days under it,
	   and it never rendered: the serif ships one cut, so the request resolved back
	   to the regular silently (agents/build/design.md, "Type"). At 18px the heading
	   sat 3px above a 15px serif lede — barely a rank at all. Taken up to the
	   scale's section-title size instead, which is where the markdown tokens
	   already put an h2 (and --md-h2-weight is 400 for this same reason). */
	.month-head h2 {
		font-family: var(--font-serif, Georgia, serif);
		font-size: var(--md-h2-size);
		font-weight: 400;
		color: var(--color-foreground);
		margin: 0;
	}

	.month-note {
		margin-left: auto;
		font-size: 0.6875rem;
		letter-spacing: 0.04em;
		color: var(--color-foreground-subtle);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}

	.days {
		list-style: none;
		margin: 0;
		padding: 0;
	}

	.day {
		display: flex;
		align-items: baseline;
		gap: 1rem;
		width: 100%;
		padding: 0.4375rem 0;
		background: none;
		border: none;
		border-bottom: 1px solid color-mix(in srgb, var(--color-border) 45%, transparent);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}

	.day:hover .day-date {
		color: var(--color-primary);
	}

	.day-date {
		flex: none;
		width: 4.25rem;
		font-size: 0.75rem;
		letter-spacing: 0.02em;
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
		transition: color var(--motion-exit) ease;
	}

	.day-lede {
		flex: 1;
		min-width: 0;
		font-family: var(--font-serif, Georgia, serif);
		font-size: 0.9375rem;
		line-height: 1.4;
		color: var(--color-foreground);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	/* A day the pipeline has seen but nobody has written — the wiki's
	   red link. Muted, not alarming: an invitation, not an error. */
	.day-stub {
		flex: 1;
		font-size: 0.8125rem;
		color: var(--color-foreground-subtle);
	}

	.day-count {
		flex: none;
		font-size: 0.6875rem;
		color: var(--color-foreground-subtle);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}

	@media (max-width: 640px) {
		.day-count {
			display: none;
		}
	}
</style>
