<script lang="ts">
	/**
	 * The Inbox as a calendar, beside the List: a Day, a Week (the default,
	 * or Day when the calendar is narrow) or a Month. A task with a time is a
	 * block at its hours, a task with only a day sits in that day's all-day
	 * strip, and your calendar's events come from the sky week
	 * (`getSkyWeek`). A task opens beside the calendar; an event opens its
	 * record. What your server noticed and what it needs have no hour, so
	 * they stay in the List.
	 */
	import { untrack } from 'svelte';
	import { Button, IconButton, TextAction } from '$lib';
	import { getSkyWeek, type ProjectSummary } from '$lib/api/client';
	import Segmented from '$lib/components/Segmented.svelte';
	import { span } from '$lib/components/chat/sky';
	import {
		firstHour,
		hourLabel,
		layoutDay,
		placeTasks,
		RANGES,
		rangeDays,
		rangeLabel,
		shiftAnchor,
		wallClock,
		weekEvents,
		type Block,
		type CalendarRange,
	} from '$lib/inbox/calendar';
	import { calendarState as saved } from '$lib/inbox/calendar-state.svelte';
	import type { InboxItem } from '$lib/inbox/items';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { newTaskDialog } from '$lib/stores/newTask.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { fromIsoDay } from '$lib/tasks/due';

	let {
		items,
		picked = null,
		onPick,
		threadOf,
		threads,
		now,
		stateKey = 'default',
	}: {
		items: InboxItem[];
		picked?: string | null;
		onPick: (key: string) => void;
		threadOf: (it: InboxItem) => ProjectSummary | null;
		threads: ProjectSummary[];
		now: Date;
		/** Which Inbox tab this calendar belongs to, so two tabs keep their own range and day. */
		stateKey?: string;
	} = $props();

	// This tab's range and day, made the first time the tab shows a calendar.
	untrack(() => {
		if (!saved.views[stateKey]) saved.views[stateKey] = { range: null, anchor: null };
	});
	const view = $derived(saved.views[stateKey] ?? { range: null, anchor: null });

	/** One hour of the time grid, in px. */
	const HOUR = 48;
	/** The shortest a block is drawn, in px, so its title still fits. */
	const MIN_BLOCK = 20;
	/** A block shows its hours under its title once it is this tall. */
	const TIME_SHOWN = 36;
	/** An all-day cell shows this many tasks before "More". */
	const ALL_DAY_SHOWN = 3;
	/** A month cell shows this many things, or one fewer and "More". */
	const MONTH_SHOWN = 4;
	/** Below this width, in px, a week's columns are too narrow to read, so the calendar opens on a day. */
	const NARROW = 640;
	/** How often the weeks shown are read again, in ms. */
	const REFRESH_MS = 5 * 60_000;
	const WEEKDAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
	const HOURS = Array.from({ length: 24 }, (_, h) => h);

	let width = $state(0);
	let allDayOpen = $state(false);
	let scroller = $state<HTMLElement | null>(null);

	/** Your server's home zone, from the first sky day loaded. Events are in its hours. */
	const zone = $derived.by(() => {
		for (const w of Object.values(saved.weeks)) if (w !== 'error' && w.days[0]?.zone) return w.days[0].zone;
		return null;
	});
	const nowAt = $derived(wallClock(now, zone));
	const today = $derived(nowAt.day);
	const nowHour = $derived(nowAt.hour);

	const range = $derived<CalendarRange>(view.range ?? (width > 0 && width < NARROW ? 'day' : 'week'));
	const anchor = $derived(view.anchor ?? fromIsoDay(today));
	const days = $derived(rangeDays(range, anchor));
	const anchorDay = $derived(wallClock(anchor).day);
	const shown = $derived(range === 'day' ? [anchorDay] : days);
	const title = $derived(rangeLabel(range, anchor, now));
	const mondays = $derived(days.filter((_, i) => i % 7 === 0));

	const byId = $derived(new Map(threads.map((t) => [t.id, t])));
	const active = $derived(new Set(threads.map((t) => t.id)));
	const tasks = $derived(placeTasks(items, zone));
	const events = $derived.by(() => {
		const out = new Map<string, Block[]>();
		for (const m of mondays) {
			const w = saved.weeks[m];
			if (w && w !== 'error') for (const [day, list] of weekEvents(w, active)) out.set(day, list);
		}
		return out;
	});
	const loaded = $derived(mondays.every((m) => m in saved.weeks));
	const failed = $derived(mondays.some((m) => saved.weeks[m] === 'error'));
	/**
	 * Offer to connect a calendar only when no week read so far holds an
	 * event and none failed to load, since a failed week says nothing about
	 * whether a calendar is connected.
	 */
	const offerConnect = $derived.by(() => {
		const all = Object.values(saved.weeks);
		return !all.some((w) => w === 'error') && !all.some((w) => w !== 'error' && w.days.some((d) => d.moments.some((m) => m.kind === 'event')));
	});

	const timedOn = (day: string): Block[] => [...(events.get(day) ?? []), ...(tasks.timed.get(day) ?? [])];
	const columns = $derived(days.map((day) => ({ day, blocks: layoutDay(timedOn(day), MIN_BLOCK / HOUR) })));
	const hasAllDay = $derived(shown.some((d) => (tasks.allDay.get(d)?.length ?? 0) > 0));
	const empty = $derived(loaded && !failed && shown.every((d) => timedOn(d).length === 0 && !(tasks.allDay.get(d)?.length ?? 0)));

	// Fetch the sky week behind each week shown, once; a week already saved
	// from an earlier visit is not fetched again here.
	const asked = new Set<string>();
	function fetchWeek(m: string, keepOnError: boolean) {
		if (asked.has(m)) return;
		asked.add(m);
		getSkyWeek(m)
			.then(
				(w) => {
					saved.weeks[m] = w;
					saved.readAt[m] = Date.now();
				},
				(e) => {
					console.error('[InboxCalendar] week failed:', m, e);
					if (!keepOnError || !(m in saved.weeks)) saved.weeks[m] = 'error';
				},
			)
			.finally(() => asked.delete(m));
	}
	/** Bumped by "Try again", which asks for the weeks that failed again. */
	let retries = $state(0);
	$effect(() => {
		void retries;
		// On a return to the calendar, a week that failed or is older than a
		// refresh is read again, so an old error or old events do not linger.
		const stale = (m: string) => saved.weeks[m] === 'error' || Date.now() - (saved.readAt[m] ?? 0) > REFRESH_MS;
		for (const m of mondays) {
			const have = untrack(() => m in saved.weeks);
			if (!have) fetchWeek(m, false);
			else if (untrack(() => stale(m))) fetchWeek(m, true);
		}
	});
	// Read the weeks shown again every few minutes, so a new event or a moved
	// one shows up. A refresh that fails keeps what was there.
	$effect(() => {
		const shownWeeks = mondays;
		const timer = setInterval(() => {
			for (const m of shownWeeks) fetchWeek(m, true);
		}, REFRESH_MS);
		return () => clearInterval(timer);
	});

	// Open the time grid at the first hour worth seeing when the range or
	// its days change, and again as its events arrive, until you scroll it
	// yourself.
	let scrollKey = '';
	let scrollEl: HTMLElement | null = null;
	let userScrolled = false;
	let selfScroll = false;
	$effect(() => {
		if (!scroller || range === 'month') return;
		const key = `${range}|${shown[0]}`;
		const top = firstHour(shown.flatMap(timedOn)) * HOUR;
		if (key !== scrollKey || scroller !== scrollEl) {
			scrollKey = key;
			scrollEl = scroller;
			userScrolled = false;
		} else if (userScrolled) return;
		if (scroller.scrollTop !== top) {
			selfScroll = true;
			scroller.scrollTop = top;
		}
	});
	function onScroll() {
		if (selfScroll) selfScroll = false;
		else userScrolled = true;
	}

	function setRange(next: CalendarRange) {
		// Day view opens on today when today is in the week shown.
		if (next === 'day' && range !== 'day' && days.includes(today)) view.anchor = fromIsoDay(today);
		view.range = next;
	}
	function shift(by: number) {
		view.anchor = shiftAnchor(range, anchor, by, fromIsoDay(today));
	}
	function openDay(day: string) {
		view.anchor = fromIsoDay(day);
		view.range = 'day';
	}
	function retry() {
		for (const m of mondays) if (saved.weeks[m] === 'error') delete saved.weeks[m];
		retries += 1;
	}

	function colorOf(b: Block): string | null {
		const th = b.item ? threadOf(b.item) : b.threadId ? byId.get(b.threadId) : null;
		return th ? projectColor(th) : null;
	}
	function openBlock(b: Block) {
		if (b.item) onPick(b.item.key);
		else if (b.url) windowShellStore.openTabFromRoute(b.url, { label: b.title, focusExisting: true });
	}
	/** A day before today, or an hour already over. An all-day task (`end` -1) stays bright through its day. */
	const isPast = (b: Block) => b.day < today || (b.day === today && b.end >= 0 && b.end <= nowHour);
	const weekday = (day: string) => WEEKDAYS[(fromIsoDay(day).getDay() + 6) % 7];
	const dateNum = (day: string) => Number(day.slice(8));
	const spoken = (day: string) => fromIsoDay(day).toLocaleDateString('en-US', { weekday: 'long', month: 'long', day: 'numeric' });
	const inMonth = (day: string) => Number(day.slice(5, 7)) === anchor.getMonth() + 1;
	const hidden = (day: string) => range === 'day' && day !== anchorDay;
	/**
	 * Columns animate only once the calendar has its width. Before that it
	 * cannot tell Day from Week on a phone, and the first switch would play
	 * as a slide.
	 */
	let settled = $state(false);
	$effect(() => {
		if (width > 0 && !settled) requestAnimationFrame(() => (settled = true));
	});

	/** A month cell's things: its all-day tasks first, then by the hour. */
	function monthThings(day: string): Block[] {
		const allDay: Block[] = (tasks.allDay.get(day) ?? []).map((it) => ({ key: it.key, day, start: -1, end: -1, title: it.title, item: it, threadId: it.threadId }));
		return [...allDay, ...timedOn(day).sort((a, b) => a.start - b.start)];
	}
	const emptyWord = $derived(range === 'day' ? 'day' : range === 'week' ? 'week' : 'month');
</script>

{#snippet chip(b: Block)}
	{@const color = colorOf(b)}
	{#if b.item || b.url}
		<button type="button" class="chip" class:event={!b.item} class:task={!!b.item} class:on={!!b.item && b.item.key === picked} class:past={isPast(b)} data-inbox-key={b.item?.key} onclick={() => openBlock(b)} data-tip={b.title}>
			{#if color}<span class="tile" style:background={color}></span>{/if}
			<span class="label">{b.title}</span>
		</button>
	{:else}
		<span class="chip event" class:past={isPast(b)} data-tip={b.title}><span class="label">{b.title}</span></span>
	{/if}
{/snippet}

{#snippet emptyCard(month: boolean)}
	<div class="empty" class:full={month}>
		<div class="card">
			<h2 class="headline">Your {emptyWord} is open.</h2>
			{#if offerConnect}
				<p class="say">Tasks with a time show up here. Connect a calendar and your events show up too.</p>
			{:else}
				<p class="say">Tasks with a time and your calendar's events show up here.</p>
			{/if}
			<div class="actions">
				{#if offerConnect}
					<Button onclick={() => windowShellStore.openTabFromRoute('/sources', { focusExisting: true })}>Connect a calendar</Button>
				{/if}
				<Button variant={offerConnect ? 'secondary' : 'primary'} onclick={() => newTaskDialog.open()}>New task</Button>
			</div>
		</div>
	</div>
{/snippet}

<section class="calendar" class:settled aria-label="Calendar" bind:clientWidth={width}>
	<div class="head" class:stacked={width > 0 && width < 420}>
		<h3 class="range">{title}</h3>
		{#if failed}
			<span class="failed">Your calendar's events did not load. <TextAction inline onclick={retry}>Try again</TextAction></span>
		{/if}
		<span class="nav">
			<TextAction quiet onclick={() => (view.anchor = null)}>Today</TextAction>
			<IconButton icon="mynaui:chevron-left" label="Earlier" size="nested" onclick={() => shift(-1)} />
			<IconButton icon="mynaui:chevron-right" label="Later" size="nested" onclick={() => shift(1)} />
		</span>
		<Segmented label="Range" value={range} options={RANGES} onchange={setRange} />
	</div>

	{#if range !== 'month'}
		<div class="days">
			<span class="gutter"></span>
			{#each days as day (day)}
				<div class="dhead" class:gone={hidden(day)} inert={hidden(day)} class:today={day === today}>
					<span class="dname">{weekday(day)}</span>
					<span class="dnum">{dateNum(day)}</span>
				</div>
			{/each}
		</div>

		{#if hasAllDay}
			<div class="allday">
				<span class="gutter caption">All day</span>
				{#each days as day (day)}
					{@const list = tasks.allDay.get(day) ?? []}
					<div class="acell" class:gone={hidden(day)} inert={hidden(day)}>
						{#each allDayOpen ? list : list.slice(0, ALL_DAY_SHOWN) as it (it.key)}
							{@render chip({ key: it.key, day, start: -1, end: -1, title: it.title, item: it, threadId: it.threadId })}
						{/each}
						{#if list.length > ALL_DAY_SHOWN}
							<span class="more"><TextAction quiet onclick={() => (allDayOpen = !allDayOpen)}>{allDayOpen ? 'Fewer' : 'More'}</TextAction></span>
						{/if}
					</div>
				{/each}
			</div>
		{/if}

		<div class="body">
			<div class="scroller" bind:this={scroller} onscroll={onScroll}>
				<div class="grid" style:height="{24 * HOUR}px">
					<div class="gutter hours">
						{#each HOURS as h (h)}
							{#if h > 0}<span class="hour" style:top="{h * HOUR - 8}px">{hourLabel(h)}</span>{/if}
						{/each}
					</div>
					<div class="cols">
						{#each HOURS as h (h)}
							{#if h > 0}<span class="line" style:top="{h * HOUR}px"></span>{/if}
						{/each}
						{#each columns as col (col.day)}
							<div class="col" class:gone={hidden(col.day)} inert={hidden(col.day)} role="group" aria-label={spoken(col.day)}>
								{#each col.blocks as b (b.key)}
									{@const color = colorOf(b)}
									{@const h = Math.max((b.end - b.start) * HOUR - 2, MIN_BLOCK)}
									{@const style = `top: ${b.start * HOUR + 1}px; height: ${h}px; left: calc(${(b.lane / b.lanes) * 100}% + 4px); width: calc(${100 / b.lanes}% - 6px)`}
									{#if b.item || b.url}
										<button type="button" class="blk" class:event={!b.item} class:task={!!b.item} class:on={!!b.item && b.item.key === picked} class:past={isPast(b)} data-inbox-key={b.item?.key} {style} onclick={() => openBlock(b)} data-tip={b.title}>
											<span class="bl">
												{#if color}<span class="tile" style:background={color}></span>{/if}
												<span class="label">{b.title}</span>
											</span>
											{#if h >= TIME_SHOWN}<span class="time">{span(b.start, b.end)}</span>{/if}
										</button>
									{:else}
										<div class="blk event" class:past={isPast(b)} {style} data-tip={b.title}>
											<span class="bl">
												{#if color}<span class="tile" style:background={color}></span>{/if}
												<span class="label">{b.title}</span>
											</span>
											{#if h >= TIME_SHOWN}<span class="time">{span(b.start, b.end)}</span>{/if}
										</div>
									{/if}
								{/each}
								{#if col.day === today}
									<span class="now" style:top="{nowHour * HOUR - 1}px"></span>
									<span class="now-dot" style:top="{nowHour * HOUR - 4}px"></span>
								{/if}
							</div>
						{/each}
					</div>
				</div>
			</div>
			{#if empty}{@render emptyCard(false)}{/if}
		</div>
	{:else}
		<div class="days">
			{#each WEEKDAYS as w (w)}
				<div class="dhead"><span class="dname">{w}</span></div>
			{/each}
		</div>
		<div class="body">
			<div class="month">
				{#each [0, 1, 2, 3, 4, 5] as row (row)}
					<div class="week">
						{#each days.slice(row * 7, row * 7 + 7) as day (day)}
							{@const things = monthThings(day)}
							{@const cut = things.length > MONTH_SHOWN}
							<div class="cell" role="group" aria-label={spoken(day)}>
								<span class="cnum" aria-hidden="true" class:other={!inMonth(day)} class:today={day === today}>{dateNum(day)}</span>
								{#each cut ? things.slice(0, MONTH_SHOWN - 1) : things as b (b.key)}
									{@render chip(b)}
								{/each}
								{#if cut}
									<span class="more"><TextAction quiet onclick={() => openDay(day)}>More</TextAction></span>
								{/if}
							</div>
						{/each}
					</div>
				{/each}
			</div>
			{#if empty}{@render emptyCard(true)}{/if}
		</div>
	{/if}

	<div class="legend">
		<span class="lg"><span class="sw event"></span>Calendar</span>
		<span class="lg"><span class="sw task"></span>Task</span>
	</div>
</section>

<style>
	.calendar {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
		min-width: 0;
	}
	/* The header keeps its own height: as a flex child of the calendar it
	   would otherwise shrink, and a wrapped second line would run into the
	   day names below. */
	.head {
		flex: none;
		display: flex;
		align-items: center;
		gap: 12px;
		min-height: 48px;
		padding: 4px 12px 4px 16px;
		box-sizing: border-box;
		border-bottom: 1px solid var(--color-border-subtle);
	}
	/* In a phone-wide pane the range takes its own line above the controls. */
	.head.stacked {
		flex-wrap: wrap;
		row-gap: 4px;
		padding-top: 8px;
		padding-bottom: 8px;
	}
	.head.stacked .range {
		flex-basis: 100%;
	}
	.range {
		flex: 1 1 auto;
		min-width: 0;
		margin: 0;
		overflow: hidden;
		font-family: var(--font-sans);
		font-size: var(--text-label);
		font-weight: 400;
		line-height: 20px;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--color-foreground);
	}
	.failed {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	.nav {
		display: inline-flex;
		align-items: center;
		gap: 4px;
	}
	.gutter {
		flex: none;
		width: 52px;
	}
	.caption {
		font-size: var(--text-caption);
		line-height: 20px;
		color: var(--color-foreground-subtle);
		text-align: right;
		padding-right: 8px;
		box-sizing: border-box;
	}

	/* Day names, and the all-day strip under them. */
	.days,
	.allday {
		display: flex;
		flex-shrink: 0;
		border-bottom: 1px solid var(--color-border-subtle);
	}
	.days {
		height: 40px;
	}
	.dhead,
	.acell,
	.col {
		flex: 1 1 0;
		min-width: 0;
	}
	.settled .dhead,
	.settled .acell,
	.settled .col {
		transition:
			flex-grow var(--motion-layout) var(--ease-premium),
			opacity var(--motion-state) var(--ease-premium);
	}
	/* Day view keeps the week's columns and narrows every day but one to nothing. */
	.gone {
		flex-grow: 0;
		opacity: 0;
		overflow: hidden;
		padding-left: 0 !important;
		padding-right: 0 !important;
		border-left-width: 0 !important;
	}
	.dhead {
		display: flex;
		align-items: center;
		gap: 6px;
		padding-left: 8px;
		overflow: hidden;
		white-space: nowrap;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.dnum {
		font-size: var(--text-label);
		color: var(--color-foreground);
		font-variant-numeric: tabular-nums;
	}
	/* Today is the one date in the accent. */
	.dhead.today,
	.dhead.today .dnum {
		color: var(--color-primary);
	}
	.allday {
		padding: 4px 0;
	}
	.acell {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 0 4px;
		border-left: 1px solid var(--color-border-subtle);
		box-sizing: border-box;
	}

	/* The time grid. */
	.body {
		position: relative;
		flex: 1 1 auto;
		min-height: 0;
		display: flex;
		flex-direction: column;
	}
	.scroller {
		flex: 1 1 auto;
		min-height: 0;
		overflow-y: auto;
	}
	.grid {
		position: relative;
		display: flex;
	}
	.hours {
		position: relative;
	}
	.hour {
		position: absolute;
		right: 8px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
		white-space: nowrap;
	}
	.cols {
		position: relative;
		flex: 1 1 auto;
		display: flex;
		min-width: 0;
	}
	.line {
		position: absolute;
		left: 0;
		right: 0;
		height: 1px;
		background: var(--color-border-subtle);
	}
	.col {
		position: relative;
		border-left: 1px solid var(--color-border-subtle);
	}
	.blk {
		position: absolute;
		display: flex;
		flex-direction: column;
		box-sizing: border-box;
		margin: 0;
		padding: 0 6px;
		overflow: hidden;
		border: 1px solid transparent;
		border-radius: var(--radius-sm);
		font: inherit;
		font-size: var(--text-caption);
		line-height: 18px;
		text-align: left;
		color: var(--color-foreground);
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			border-color var(--motion-hover-out) var(--ease-premium);
	}
	button.blk,
	button.chip {
		cursor: pointer;
	}
	.event {
		background: var(--fill-bg);
	}
	.task {
		background: var(--color-page);
		border-color: var(--color-border);
	}
	button.event:hover {
		background: var(--active-bg);
		transition-duration: var(--motion-hover-in);
	}
	button.task:hover {
		border-color: var(--color-border-strong);
		transition-duration: var(--motion-hover-in);
	}
	.task.on {
		border-color: var(--color-foreground);
		background: var(--active-bg);
	}
	.past {
		opacity: 0.5;
	}
	.bl {
		display: flex;
		align-items: center;
		gap: 4px;
		min-width: 0;
		white-space: nowrap;
	}
	.label {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.time {
		white-space: nowrap;
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
	}
	.tile {
		flex: none;
		width: 6px;
		height: 6px;
		border-radius: var(--radius-xs);
	}
	.now {
		position: absolute;
		left: -1px;
		right: 0;
		height: 2px;
		background: var(--color-primary);
		pointer-events: none;
	}
	.now-dot {
		position: absolute;
		left: -5px;
		width: 8px;
		height: 8px;
		border-radius: 50%;
		background: var(--color-primary);
		pointer-events: none;
	}

	/* Chips: the all-day strip and the month. */
	.chip {
		display: flex;
		align-items: center;
		gap: 4px;
		width: 100%;
		min-width: 0;
		height: 20px;
		box-sizing: border-box;
		margin: 0;
		padding: 0 6px;
		border: 1px solid transparent;
		border-radius: var(--radius-sm);
		font: inherit;
		font-size: var(--text-caption);
		text-align: left;
		color: var(--color-foreground);
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			border-color var(--motion-hover-out) var(--ease-premium);
	}
	.more {
		padding: 0 4px;
		font-size: var(--text-caption);
	}

	/* The month. */
	.month {
		flex: 1 1 auto;
		min-height: 0;
		display: flex;
		flex-direction: column;
	}
	.week {
		flex: 1 1 0;
		min-height: 0;
		display: flex;
		border-bottom: 1px solid var(--color-border-subtle);
	}
	.cell {
		flex: 1 1 0;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 6px 4px 4px;
		box-sizing: border-box;
		overflow: hidden;
		border-left: 1px solid var(--color-border-subtle);
	}
	.cnum {
		padding: 0 4px;
		font-size: var(--text-caption);
		color: var(--color-foreground);
		font-variant-numeric: tabular-nums;
	}
	.cnum.other {
		color: var(--color-foreground-subtle);
	}
	.cnum.today {
		color: var(--color-primary);
	}

	/* A range with nothing in it. */
	.empty {
		position: absolute;
		inset: 0 0 0 52px;
		display: grid;
		place-items: center;
		pointer-events: none;
	}
	.empty.full {
		inset: 0;
	}
	.card {
		width: min(420px, 100%);
		box-sizing: border-box;
		padding: 28px 32px;
		margin-top: -40px;
		background: var(--color-page);
		pointer-events: auto;
	}
	.headline {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-title);
		font-weight: 400;
		line-height: 1.15;
		color: var(--color-foreground);
	}
	.say {
		margin: 12px 0 0;
		font-size: var(--text-label);
		line-height: 1.55;
		color: var(--color-foreground-muted);
	}
	.actions {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-top: 24px;
	}

	.legend {
		display: flex;
		align-items: center;
		gap: 16px;
		height: 32px;
		flex-shrink: 0;
		padding-left: 52px;
		border-top: 1px solid var(--color-border-subtle);
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.lg {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.sw {
		width: 16px;
		height: 10px;
		box-sizing: border-box;
		border-radius: var(--radius-xs);
		border: 1px solid transparent;
	}

	@media (prefers-reduced-motion: reduce) {
		.settled .dhead,
		.settled .acell,
		.settled .col,
		.blk,
		.chip {
			transition: none;
		}
	}
</style>
