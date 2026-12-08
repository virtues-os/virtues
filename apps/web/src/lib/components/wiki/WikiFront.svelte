<!--
	WikiFront.svelte
	The wiki's front page, at /wiki. It opens on the latest written day: its
	opening paragraph set large, a bar of where the day's hours went, and the
	same date in earlier years beside it. Under that are the rest of the
	week's written days, the chapters as one band with the recorded years
	under it, and the people, places, organizations and objects that come up
	most, each with when it last came up or what it is. The finder is in the
	header beside the way to your own page.

	A day with no article has no line, so the page never opens on an empty
	row. A lede is the article's own markdown and is drawn by DayLede, so
	its names are links. Nothing on the page says how many of anything the
	wiki has.

	With names hidden the bar and its key are blurred and taken out of
	reach, as the day page's are: a stretch's label can be a place's name.

	On the phone the finder is pinned to the bottom of the room, above the
	door bar.
-->
<script lang="ts">
	import { usePageWidth } from '$lib/stores/pageWidth.svelte';
	import { onMount } from 'svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { prefetchOnHover } from '$lib/tabs/prefetch';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import { veil } from '$lib/stores/veil.svelte';
	import AtlasIcon from '$lib/components/sidebar/AtlasIcon.svelte';
	import DayLede from './DayLede.svelte';
	import { thingsStore } from '$lib/stores/things.svelte';
	import {
		getChapters,
		getDayEvents,
		listOnThisDay,
		listYears,
		type ChapterApi,
		type OnThisDayApi,
		type ThingApi,
		type YearSummaryApi,
	} from '$lib/wiki/api';
	import { chapterRibbon } from '$lib/wiki/chapterRibbon';
	import { apiToDayEvent } from '$lib/wiki/converters';
	import { dayStartIn } from '$lib/wiki/dayArticle';
	import { dayStretches, lengthWords } from '$lib/wiki/dayHours';
	import { usableZone } from '$lib/wiki/dayLine';
	import { stepDay } from '$lib/timeline/day';
	import type { DayEvent } from '$lib/wiki/types/day';
	import { getLocalDateSlug } from '$lib/utils/dateUtils';
	import { dayBar, loadFront, whenLabel, type FrontData } from '$lib/wiki/front';

	interface Findable {
		name: string;
		route: string;
		kind: string;
		type: 'person' | 'place' | 'org';
		subtitle: string | null;
		isSelf: boolean;
	}

	let { entities, entitiesLoaded = false }: { entities: Findable[]; entitiesLoaded?: boolean } = $props();

	const width = usePageWidth(() => 'medium', { part: () => 'overview' });

	const today = getLocalDateSlug();

	/** The phone layout. Its markup and its styles (`.front.phone`) both follow this. */
	const phone = $derived(mobileLayout.isMobile);

	let front = $state<FrontData | null>(null);
	let chapters = $state<ChapterApi[]>([]);
	let years = $state<YearSummaryApi[]>([]);
	let onThisDay = $state<OnThisDayApi[]>([]);
	let latestEvents = $state<DayEvent[]>([]);

	onMount(async () => {
		void thingsStore.load();
		// absent-ok: each part of the page is left out when its request fails.
		void getChapters().then((c) => (chapters = c)).catch(() => {});
		void listYears().then((y) => (years = y)).catch(() => {});
		void listOnThisDay().then((d) => (onThisDay = d.filter((x) => x.lede).slice(0, 3))).catch(() => {});
		front = await loadFront(today).catch((e) => {
			console.error('[WikiFront] week failed:', e);
			return null;
		});
		const day = front?.week[0];
		if (day) {
			latestEvents = await getDayEvents(day.date)
				.then((evs) => evs.map(apiToDayEvent))
				.catch(() => []);
		}
	});

	// --- Finding ---

	let query = $state('');
	const matches = $derived.by(() => {
		const q = query.trim().toLowerCase();
		if (!q) return [];
		return entities.filter((e) => e.name.toLowerCase().includes(q)).slice(0, 8);
	});

	function onFindKey(e: KeyboardEvent) {
		if (e.key === 'Enter' && matches[0]) open(matches[0].route);
		if (e.key === 'Escape') query = '';
	}

	// --- Moving ---

	/** The wiki's own sections move this tab, so Back returns here. */
	function go(href: string, label: string) {
		windowShellStore.navigate(href, { label: `Wiki · ${label}` });
	}

	function open(route: string) {
		windowShellStore.openTabFromRoute(route);
	}

	function openDay(date: string) {
		open(`/day/day_${date}`);
	}

	// --- The latest written day ---

	const latest = $derived(front?.week[0] ?? null);
	const earlier = $derived(front?.week.slice(1) ?? []);

	const bar = $derived.by(() => {
		if (!latest || !latestEvents.length) return null;
		const zone = usableZone(latest.timezone) ?? Intl.DateTimeFormat().resolvedOptions().timeZone;
		const start = dayStartIn(latest.date, zone);
		const end = dayStartIn(stepDay(latest.date, 1), zone);
		const drawn = dayBar(dayStretches(latestEvents, start, end), start, end);
		return drawn.segments.length ? drawn : null;
	});

	// --- Chapters and years ---

	const ribbon = $derived(chapterRibbon(chapters, Date.now()));

	const YEARS_MAX = 11;
	/** The years with a recorded day, newest first. */
	const recordedYears = $derived(
		years
			.filter((y) => y.days_recorded > 0)
			.sort((a, b) => b.year - a.year)
			.slice(0, YEARS_MAX),
	);

	// --- Subjects ---

	const people = $derived(entities.filter((e) => e.type === 'person' && !e.isSelf));
	const places = $derived(entities.filter((e) => e.type === 'place'));
	const orgs = $derived(entities.filter((e) => e.type === 'org'));
	const things = $derived(thingsStore.things);

	const LIST_MAX = 5;

	interface ListRow {
		name: string;
		route: string;
		meta: string;
	}

	function capitalized(s: string | null | undefined): string {
		const t = (s ?? '').trim();
		return t ? t.charAt(0).toUpperCase() + t.slice(1) : '';
	}

	/** When it last came up, in the two weeks the page can see, else what it is. */
	function entityRows(list: Findable[]): ListRow[] {
		return list.slice(0, LIST_MAX).map((e) => {
			const last = front?.lastSeen.get(e.route);
			return { name: e.name, route: e.route, meta: last ? whenLabel(last, today) : capitalized(e.subtitle) };
		});
	}

	function shortDate(iso: string): string {
		const d = new Date(`${iso.slice(0, 10)}T12:00:00`);
		const sameYear = iso.slice(0, 4) === today.slice(0, 4);
		return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: sameYear ? undefined : 'numeric' });
	}

	function thingMeta(t: ThingApi): string {
		if (t.ended_at) return `Until ${shortDate(t.ended_at)}`;
		if (t.started_at) return `Since ${shortDate(t.started_at)}`;
		return '';
	}

	const lists = $derived([
		{ id: 'people', title: 'People', glyph: 'people', href: '/wiki/people', loaded: entitiesLoaded, rows: entityRows(people) },
		{ id: 'places', title: 'Places', glyph: 'places', href: '/wiki/places', loaded: entitiesLoaded, rows: entityRows(places) },
		{ id: 'orgs', title: 'Organizations', glyph: 'organizations', href: '/wiki/orgs', loaded: entitiesLoaded, rows: entityRows(orgs) },
		{
			id: 'things',
			title: 'Objects',
			glyph: 'things',
			href: '/wiki/things',
			loaded: thingsStore.loaded,
			rows: things.slice(0, LIST_MAX).map((t) => ({ name: t.title, route: `/object/${t.id}`, meta: thingMeta(t) })),
		},
	]);

	// --- Days ---

	function dayName(date: string): string {
		const when = whenLabel(date, today);
		return when === 'Today' || when === 'Yesterday'
			? when
			: new Date(`${date}T12:00:00`).toLocaleDateString('en-US', { weekday: 'long' });
	}

	/** The date beside `dayName`. The long form adds the weekday only when the
	 *  name is Today or Yesterday, so a weekday is never said twice. */
	function dayDate(date: string, long = false): string {
		const named = whenLabel(date, today);
		return new Date(`${date}T12:00:00`).toLocaleDateString('en-US', {
			weekday: long && (named === 'Today' || named === 'Yesterday') ? 'long' : undefined,
			month: long ? 'long' : 'short',
			day: 'numeric',
		});
	}
</script>

{#snippet find()}
	<div class="find">
		<label class="find-box">
			<AtlasIcon name="search" size={18} bare />
			<span class="sr-only">Find in your wiki</span>
			<input
				type="text"
				placeholder="Find a person, place, or day"
				bind:value={query}
				onkeydown={onFindKey}
				autocomplete="off"
			/>
		</label>
		{#if matches.length}
			<ul class="find-results">
				{#each matches as m (m.route)}
					<li>
						<button type="button" onclick={() => open(m.route)} {@attach prefetchOnHover(m.route)}>
							<span>{m.name}</span>
							<span class="find-kind">{m.kind}</span>
						</button>
					</li>
				{/each}
			</ul>
		{:else if query.trim()}
			<p class="find-none">Nothing in your wiki matches “{query.trim()}”.</p>
		{/if}
	</div>
{/snippet}

<div style:max-width={width.css} class="front" class:phone>
	<header class="mast">
		<h1 data-page-heading>Wiki</h1>
		{#if !phone}{@render find()}{/if}
		<button type="button" class="you" onclick={() => go('/wiki/identity', 'You')}>
			<AtlasIcon name="identity" size={16} bare />You
		</button>
	</header>

	{#if latest || onThisDay.length}
		<div class="lead">
			{#if latest}
				<article class="latest">
					<button type="button" class="when" onclick={() => openDay(latest.date)} {@attach prefetchOnHover(`/day/day_${latest.date}`)}>
						<span class="when-name">{dayName(latest.date)}</span>
						<span class="when-date">{dayDate(latest.date, true)}</span>
					</button>
					<p class="latest-lede"><DayLede markdown={latest.lede} /></p>
					{#if bar}
						<div class="hours" class:hidden-names={veil.hiding} inert={veil.hiding} aria-hidden={veil.hiding ? 'true' : undefined}>
							<div class="bar" role="img" aria-label="Where the day's hours went">
								{#each bar.segments as seg (seg.id)}
									<span
										class="seg"
										class:travel={seg.travel}
										data-rank={seg.rank}
										title={seg.label}
										style:left="{seg.at * 100}%"
										style:width="{seg.width * 100}%"
									></span>
								{/each}
							</div>
							<div class="bar-ticks" aria-hidden="true">
								<span>12 AM</span><span>6 AM</span><span>Noon</span><span>6 PM</span><span>12 AM</span>
							</div>
							<ul class="bar-key">
								{#each bar.key as k (k.label)}
									<li>
										<span class="swatch" class:travel={k.travel} data-rank={k.rank} aria-hidden="true"></span>
										<span class="key-label">{k.label}</span>
										<span class="key-time">{lengthWords(k.ms)}</span>
									</li>
								{/each}
							</ul>
						</div>
					{/if}
					<button type="button" class="read" onclick={() => openDay(latest.date)}>Read the day →</button>
				</article>
			{/if}

			{#if onThisDay.length}
				<aside class="past" aria-labelledby="front-past">
					<h2 id="front-past" class="quiet-head">On this day</h2>
					{#each onThisDay as d (d.date)}
						<div class="past-day">
							<button type="button" class="when" onclick={() => openDay(d.date)} {@attach prefetchOnHover(`/day/day_${d.date}`)}>
								<span class="past-year">{d.date.slice(0, 4)}</span>
								<span class="when-date">{dayDate(d.date.slice(0, 10))}</span>
							</button>
							<p class="past-lede"><DayLede markdown={d.lede ?? ''} /></p>
						</div>
					{/each}
				</aside>
			{/if}
		</div>
	{/if}

	{#if earlier.length}
		<section class="block">
			<header class="block-head">
				<h2>This week</h2>
				<button type="button" class="more" onclick={() => go('/wiki/days', 'Days')}>All days</button>
			</header>
			<div class="week">
				{#each earlier as d (d.date)}
					<div class="week-day">
						<button type="button" class="when" onclick={() => openDay(d.date)} {@attach prefetchOnHover(`/day/day_${d.date}`)}>
							<span class="when-name">{dayName(d.date)}</span>
							<span class="when-date">{dayDate(d.date)}</span>
						</button>
						<p class="lede"><DayLede markdown={d.lede} /></p>
					</div>
				{/each}
			</div>
		</section>
	{:else if front}
		<p class="alone"><button type="button" class="more" onclick={() => go('/wiki/days', 'Days')}>All days</button></p>
	{/if}

	{#if ribbon.length || recordedYears.length}
		<section class="block">
			{#if ribbon.length}
				<header class="block-head">
					<h2>Chapters</h2>
					<button type="button" class="more" onclick={() => go('/wiki/chapters', 'Chapters')}>All chapters</button>
				</header>
				<div class="ribbon-scroll">
					<div class="ribbon">
						{#each ribbon as seg (seg.id)}
							<button
								type="button"
								class="chapter"
								tabindex="-1"
								class:unnamed={!seg.named}
								style:flex-grow={seg.share}
								style:--hue="var(--cat-{seg.hue})"
								title="{seg.label || 'An unnamed stretch'}, {seg.span}"
								onclick={() => go('/wiki/chapters', 'Chapters')}
							>
								<span class="chapter-band" aria-hidden="true"></span>
								<span class="chapter-name">{seg.label || 'Unnamed'}</span>
								<span class="chapter-span">{seg.span}</span>
							</button>
						{/each}
					</div>
				</div>
			{/if}
			{#if recordedYears.length}
				<nav class="years" class:ruled={ribbon.length > 0} aria-label="Years">
					<span class="years-word">Years</span>
					{#each recordedYears as y (y.id)}
						<button type="button" class="year" onclick={() => open(`/year/${y.id}`)}>{y.year}</button>
					{/each}
					<button type="button" class="more years-all" onclick={() => go('/wiki/years', 'Years')}>All years</button>
				</nav>
			{/if}
		</section>
	{/if}

	<div class="lists">
		{#each lists as list (list.id)}
			<section class="list">
				<h2 class="list-title">
					<button type="button" class="list-head" onclick={() => go(list.href, list.title)}>
						<AtlasIcon name={list.glyph} size={16} bare />{list.title}
					</button>
				</h2>
				{#if list.rows.length}
					<ul>
						{#each list.rows as row (row.route)}
							<li>
								<button type="button" class="ent" onclick={() => open(row.route)} {@attach prefetchOnHover(row.route)}>
									<span class="ent-name">{row.name}</span>
									{#if row.meta}<span class="ent-meta">{row.meta}</span>{/if}
								</button>
							</li>
						{/each}
					</ul>
				{:else if list.loaded}
					<p class="list-empty">None yet.</p>
				{/if}
			</section>
		{/each}
	</div>

	{#if phone}{@render find()}{/if}
</div>

<style>
	.front {
		margin: 0 auto;
		padding-bottom: 2rem;
		font-family: var(--font-sans);
	}

	h1 {
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-title);
		line-height: 1.1;
		margin: 0;
		color: var(--color-foreground);
	}

	h2 {
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 1.5625rem;
		line-height: 1.3;
		margin: 0;
		color: var(--color-foreground);
	}

	button {
		font: inherit;
		color: inherit;
		background: none;
		border: none;
		padding: 0;
		text-align: left;
		cursor: pointer;
	}

	ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}

	/* The header: the title, the finder and the way to your own page. */
	.mast {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 1rem 2rem;
	}

	.you {
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
		min-height: var(--control-h);
		font-size: 0.875rem;
		color: var(--color-foreground-muted);
	}

	.you:hover {
		color: var(--color-foreground);
	}

	/* Finding */
	.find {
		position: relative;
		flex: 1 1 20rem;
	}

	.find-box {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		height: 2.75rem;
		padding: 0 1rem;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		color: var(--color-foreground-subtle);
		background: var(--color-surface);
	}

	.find-box:focus-within {
		border-color: var(--color-border-strong);
	}

	.find-box input {
		flex: 1;
		min-width: 0;
		border: none;
		outline: none;
		background: transparent;
		font: inherit;
		font-size: 1rem;
		color: var(--color-foreground);
	}

	/* Matches open over the page, so the header does not grow under a query. */
	.find-results,
	.find-none {
		position: absolute;
		top: calc(100% + 0.375rem);
		left: 0;
		right: 0;
		z-index: 2;
		margin: 0;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-surface);
	}

	.find-results {
		padding: 0.25rem;
	}

	.find-results button {
		display: flex;
		width: 100%;
		justify-content: space-between;
		gap: 1rem;
		padding: 0.5rem 0.75rem;
		border-radius: var(--radius-md);
		font-size: 0.9375rem;
	}

	.find-results button:hover,
	.find-results button:focus-visible {
		background: var(--color-background-hover);
	}

	.find-kind,
	.find-none {
		font-size: 0.8125rem;
		color: var(--color-foreground-subtle);
	}

	.find-none {
		padding: 0.625rem 1rem;
	}

	/* The latest written day, with the same date in earlier years beside it.
	   The page can sit in a narrow pane of a wide window, so the pair stacks
	   by this box's own width (the container query below). */
	.lead {
		container-type: inline-size;
		display: flex;
		flex-wrap: wrap;
		align-items: flex-start;
		gap: 2.5rem 3rem;
		margin-top: 3.5rem;
	}

	.latest {
		flex: 1 1 30rem;
		min-width: 0;
	}

	.when {
		display: inline-flex;
		align-items: baseline;
		gap: 0.5rem;
		font-size: 0.8125rem;
		line-height: 1.5;
	}

	.when-name {
		color: var(--color-foreground);
	}

	.when:hover .when-name,
	.when:hover .past-year {
		color: var(--color-primary);
	}

	.when-date {
		color: var(--color-foreground-subtle);
	}

	.latest-lede {
		margin: 0.75rem 0 0;
		font-family: var(--font-serif);
		font-size: 1.6875rem;
		line-height: 1.4;
		color: var(--color-foreground);
		text-wrap: pretty;
	}

	.hours {
		margin-top: 1.75rem;
	}

	.hidden-names {
		filter: blur(4px);
		user-select: none;
	}

	/* The day from midnight to midnight. Hours with nothing recorded show
	   the bare track. */
	.bar {
		position: relative;
		height: 0.625rem;
		border-radius: var(--radius-xs);
		overflow: hidden;
		background: var(--color-border-subtle);
	}

	.seg {
		position: absolute;
		top: 0;
		bottom: 0;
		min-width: 1px;
		box-shadow: 1px 0 0 var(--color-background);
	}

	/* The key's four labels. The one that took the most time is the lightest,
	   so the shorter stretches away from it stand out; anything outside the
	   key takes the quietest tint. The steps differ in lightness, so they
	   read without hue. */
	.seg,
	.swatch {
		background: color-mix(in oklab, var(--color-primary) 14%, var(--color-background));
	}

	[data-rank='0'] {
		background: color-mix(in oklab, var(--color-primary) 30%, var(--color-background));
	}

	[data-rank='1'] {
		background: color-mix(in oklab, var(--color-primary) 50%, var(--color-background));
	}

	[data-rank='2'] {
		background: color-mix(in oklab, var(--color-primary) 72%, var(--color-background));
	}

	[data-rank='3'] {
		background: var(--color-primary);
	}

	/* Travel is a thin line through the middle of the track. */
	.seg.travel {
		top: 40%;
		bottom: 40%;
		background: var(--color-foreground-muted);
	}

	.bar-ticks {
		display: flex;
		justify-content: space-between;
		margin-top: 0.375rem;
		/* design-ok: the hour labels of the bar's axis, a chart's own labels. */
		font-family: var(--font-mono);
		font-size: var(--text-caption);
		line-height: 1.4;
		color: var(--color-foreground-subtle);
	}

	.bar-key {
		display: flex;
		flex-wrap: wrap;
		gap: 0.375rem 1.125rem;
		margin-top: 0.75rem;
		font-size: 0.8125rem;
		line-height: 1.5;
	}

	.bar-key li {
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
		min-width: 0;
	}

	.swatch {
		flex: none;
		width: 0.5rem;
		height: 0.5rem;
		border-radius: var(--radius-xs);
	}

	.swatch.travel {
		height: 2px;
		border-radius: 0;
		background: var(--color-foreground-muted);
	}

	.key-label {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--color-foreground);
	}

	.key-time {
		font-size: var(--text-caption);
		font-variant-numeric: tabular-nums;
		color: var(--color-foreground-subtle);
	}

	.read {
		display: inline-flex;
		align-items: center;
		min-height: var(--control-h);
		margin-top: 1.125rem;
		font-size: 0.875rem;
		color: var(--color-primary);
	}

	.read:hover {
		text-decoration: underline;
	}

	.past {
		flex: 1 1 16rem;
		max-width: 20rem;
		display: flex;
		flex-direction: column;
		gap: 1.25rem;
		padding-left: 2rem;
		border-left: 1px solid var(--color-border-subtle);
	}

	.quiet-head {
		font-family: var(--font-sans);
		font-size: 0.8125rem;
		line-height: 1.5;
		color: var(--color-foreground-subtle);
	}

	.past-year {
		font-family: var(--font-serif);
		font-size: 1.375rem;
		line-height: 1.25;
		color: var(--color-foreground);
	}

	.past-lede {
		margin: 0.25rem 0 0;
		font-family: var(--font-serif);
		font-size: 1.0625rem;
		line-height: 1.47;
		color: var(--color-foreground);
	}

	/* A titled part of the page: its heading, and the way to all of it. */
	.block {
		margin-top: 3.5rem;
	}

	.block-head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: 1rem;
		margin-bottom: 1.25rem;
	}

	.more {
		font-size: 0.875rem;
		color: var(--color-foreground-muted);
	}

	.more:hover {
		color: var(--color-foreground);
	}

	.alone {
		margin: 2.5rem 0 0;
	}

	/* The rest of the week's written days. */
	.week {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(16rem, 1fr));
		gap: 1.75rem 2.5rem;
	}

	.lede {
		margin: 0.375rem 0 0;
		font-family: var(--font-serif);
		font-size: 1.125rem;
		line-height: 1.45;
		color: var(--color-foreground);
	}

	/* The chapters as one band, each as wide as its years, with its name
	   and years under it. On a narrow page the band scrolls sideways. Every
	   chapter opens the Chapters page, as "All chapters" does, so the keyboard
	   stops at that link once and not at each chapter. */
	.ribbon-scroll {
		overflow-x: auto;
	}

	.ribbon {
		display: flex;
		gap: 3px;
		min-width: 40rem;
	}

	.chapter {
		flex-basis: 0;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
	}

	.chapter-band {
		height: 1.75rem;
		margin-bottom: 0.375rem;
		border-radius: var(--radius-sm);
		background: color-mix(in srgb, var(--hue) 28%, var(--color-background));
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}

	.chapter:hover .chapter-band {
		background: color-mix(in srgb, var(--hue) 42%, var(--color-background));
	}

	.chapter.unnamed .chapter-band {
		background: var(--color-border-subtle);
	}

	.chapter-name {
		font-family: var(--font-serif);
		font-size: 1.125rem;
		line-height: 1.25;
		color: var(--color-foreground);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.chapter.unnamed .chapter-name {
		color: var(--color-foreground-subtle);
	}

	.chapter-span {
		font-size: 0.75rem;
		line-height: 1.35;
		color: var(--color-foreground-subtle);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.years {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0 1.375rem;
	}

	.years.ruled {
		margin-top: 1.25rem;
		padding-top: 0.5rem;
		border-top: 1px solid var(--color-border-subtle);
	}

	.years-word {
		font-size: 0.8125rem;
		color: var(--color-foreground-subtle);
	}

	.year {
		display: inline-flex;
		align-items: center;
		min-height: var(--control-h);
		font-size: 0.8125rem;
		font-variant-numeric: tabular-nums;
		color: var(--color-foreground-muted);
	}

	.year:hover {
		color: var(--color-primary);
	}

	.years-all {
		margin-left: auto;
	}

	/* People, places, organizations and objects. */
	.lists {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(12.5rem, 1fr));
		gap: 2rem 2.5rem;
		margin-top: 3.5rem;
	}

	.list {
		min-width: 0;
	}

	.list-title {
		font-size: 1.25rem;
		padding-bottom: 0.5rem;
		margin-bottom: 0.25rem;
		border-bottom: 1px solid var(--color-border);
	}

	.list-head {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		width: 100%;
	}

	.list-head :global(svg) {
		flex: none;
		color: var(--color-foreground-muted);
	}

	.list-head:hover {
		color: var(--color-primary);
	}

	.ent {
		display: flex;
		align-items: baseline;
		gap: 0.75rem;
		width: 100%;
		padding: 0.4375rem 0;
	}

	.ent-name {
		flex: 1;
		min-width: 0;
		font-size: 0.9375rem;
		color: var(--color-primary);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.ent:hover .ent-name {
		text-decoration: underline;
	}

	.ent-meta {
		font-size: 0.75rem;
		color: var(--color-foreground-subtle);
		white-space: nowrap;
	}

	.list-empty {
		margin: 0.5rem 0 0;
		font-size: 0.875rem;
		color: var(--color-foreground-subtle);
	}

	.sr-only {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip: rect(0 0 0 0);
		white-space: nowrap;
	}

	/* Under 49rem the two no longer fit side by side (30rem + 16rem + the gap). */
	@container (max-width: 49rem) {
		.past {
			max-width: none;
			padding-left: 0;
			border-left: none;
		}
	}

	@container (max-width: 30rem) {
		.latest-lede {
			font-size: 1.375rem;
		}
	}

	/* The phone layout. */
	.front.phone {
		/* With the room's own bottom padding, the last row scrolls clear of
		   the finder pinned below. */
		padding-bottom: 4rem;
	}

	.front.phone h1 {
		font-size: 1.875rem;
		line-height: 2.25rem;
	}

	.front.phone .mast {
		justify-content: space-between;
	}

	.front.phone .you,
	.front.phone .ent,
	.front.phone .list-head {
		min-height: 44px;
	}

	.front.phone .lead {
		margin-top: 1.5rem;
	}

	/* The finder is pinned to the bottom of the room (WikiView's
	   `.wiki-view`), 16px from the screen's edges. The room ends 8px above
	   the door bar; with the keyboard up the bar is gone, the room ends at
	   the keys (--shell-dock-inset is 0), and the padding keeps the 8px.
	   Matches open upward, the first one on top. */
	.front.phone .find {
		position: absolute;
		left: 16px;
		right: 16px;
		bottom: 0;
		z-index: 1;
		display: flex;
		flex-direction: column-reverse;
		gap: 8px;
		padding-bottom: max(0px, calc(8px - var(--shell-dock-inset, 0px)));
	}

	/* The page fades out behind the finder, so the rows passing under it
	   do not show around the field. */
	.front.phone .find::before {
		content: '';
		position: absolute;
		inset: -24px -16px 0;
		z-index: -1;
		background: linear-gradient(to top, var(--color-page) calc(100% - 24px), transparent);
		pointer-events: none;
	}

	.front.phone .find-results,
	.front.phone .find-none {
		position: static;
	}

	.front.phone .find-results {
		max-height: 15rem;
		overflow-y: auto;
	}

	.front.phone .find-results button {
		align-items: center;
		min-height: 44px;
	}
</style>
