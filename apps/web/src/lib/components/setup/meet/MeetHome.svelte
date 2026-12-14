<!--
	The page Setup opens the app on, for every answer to "What brings you
	here?" but days (answerPage.ts, at /welcome): what the setup pass made,
	from what your server sends (GET /api/setup/meet).

	  days       a day written in full, and the rest of the week beside it,
	             with the days still being written said as such. Setup opens
	             the day's own page instead, so this is the page only when
	             that day has no page yet.
	  numbers    each night's sleep beside your own usual range, with last
	             night's in large type, and the findings with their bars.
	  insights   the findings, each sentence over its bars and how it was
	             worked out, then what else your server noticed.
	  threads    the projects your server found, with where each came from
	             and its first task. Keep makes one a project, with its
	             first tasks, and it shows in the sidebar.
	  ownership  each source your server has read, read through or still
	             reading.
-->
<script lang="ts">
	import { SvelteMap } from "svelte/reactivity";
	import { ApiError, acceptProjectSuggestion, type SetupMeet, type SetupMeetDay, type SetupMeetWall } from "$lib/api/client";
	import { parseDateSlug } from "$lib/utils/dateUtils";
	import Button from "$lib/components/Button.svelte";
	import Icon from "$lib/components/Icon.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import { leadDay, weekday, type AnswerPage } from "./answerPage";

	interface Props {
		meet: SetupMeet;
		page: AnswerPage;
		/** The assistant's name. */
		name: string;
		/** Open a record's route. */
		onopen: (route: string) => void;
		/** A project was kept: the sidebar's list has a new one. */
		onkept?: () => void;
	}

	let { meet, page, name, onopen, onkept }: Props = $props();

	type Sleep = NonNullable<SetupMeetWall["sleep"]>;

	function shortDate(date: string): string {
		return parseDateSlug(date).toLocaleDateString("en-US", { month: "short", day: "numeric" });
	}

	const lead = $derived(leadDay(meet));
	/** The rest of the week, newest first, without the day above. */
	const rest = $derived(meet.days.filter((d) => d.date !== lead?.date).slice(0, 6));

	const sleep = $derived<Sleep | null>(meet.wall?.sleep && meet.wall.sleep.nights.length >= 3 ? meet.wall.sleep : null);
	const findings = $derived(meet.findings.slice(0, 3));
	const discoveries = $derived(meet.compose?.discoveries ?? []);
	const sources = $derived(meet.wall?.sources ?? []);

	const ordinary = $derived(meet.suggestions.ordinary);
	const tasks = $derived(meet.compose?.tasks ?? {});

	// ── keeping a project ─────────────────────────────────────────────────
	/** Kept projects, by suggestion id, with the project's route. */
	const kept = new SvelteMap<string, string>();
	const keeping = new SvelteMap<string, boolean>();
	const errors = new SvelteMap<string, string>();

	async function keep(id: string) {
		if (keeping.get(id) || kept.has(id)) return;
		keeping.set(id, true);
		errors.delete(id);
		try {
			const made = await acceptProjectSuggestion(
				id,
				(tasks[id] ?? []).map((t) => t.id),
			);
			kept.set(id, made.route);
			onkept?.();
		} catch (e) {
			errors.set(
				id,
				e instanceof ApiError && e.status === 400 && e.message ? e.message : "Your server couldn't start this project. Try again.",
			);
		} finally {
			keeping.delete(id);
		}
	}

	function dayLine(d: SetupMeetDay): string {
		if (d.state === "written") return d.title ?? "Written";
		return d.state === "writing" ? "Writing now" : "Still to write";
	}

	function hoursText(h: number): string {
		const whole = Math.floor(h);
		const min = Math.round((h - whole) * 60);
		return min === 60 ? `${whole + 1} h 00` : `${whole} h ${String(min).padStart(2, "0")}`;
	}
	/** Last night beside the usual range, said plainly. */
	const lastNight = $derived.by(() => {
		if (!sleep) return null;
		const h = sleep.nights[sleep.nights.length - 1].hours;
		const u = sleep.usual;
		const where = !u ? "" : h < u.low ? ", less than usual" : h > u.high ? ", more than usual" : ", within your usual range";
		return { value: hoursText(h), line: `Last night${where}` };
	});

	/** Each night as a bar, with the usual range as a band behind them. */
	const SLEEP_W = 640;
	const SLEEP_H = 120;
	const chart = $derived.by(() => {
		if (!sleep) return null;
		const values = sleep.nights.map((n) => n.hours);
		const lo = Math.min(4, Math.floor(Math.min(...values) - 0.5));
		const hi = Math.max(9, Math.ceil(Math.max(...values) + 0.5));
		const yOf = (v: number) => SLEEP_H - 2 - ((v - lo) / (hi - lo)) * (SLEEP_H - 12);
		const n = sleep.nights.length;
		// Narrow bars spread across the width, so a week does not read as
		// blocks.
		const w = Math.min(24, (SLEEP_W - (n - 1) * 6) / n);
		const step = n > 1 ? (SLEEP_W - w) / (n - 1) : 0;
		return {
			bars: sleep.nights.map((night, i) => ({
				key: night.date,
				x: i * step,
				y: yOf(night.hours),
				w,
				h: SLEEP_H - 2 - yOf(night.hours),
				last: i === n - 1,
			})),
			band: sleep.usual ? { y: yOf(sleep.usual.high), h: yOf(sleep.usual.low) - yOf(sleep.usual.high) } : null,
			first: shortDate(sleep.nights[0].date),
			last: shortDate(sleep.nights[n - 1].date),
			label: `Hours asleep each night: ${sleep.nights.map((x) => `${shortDate(x.date)} ${hoursText(x.hours)}`).join(", ")}${sleep.usual ? `. Your usual range is ${hoursText(sleep.usual.low)} to ${hoursText(sleep.usual.high)}` : ""}.`,
		};
	});

	function widths(series: { value: number }[]): number[] {
		const max = Math.max(0, ...series.map((s) => s.value));
		return series.map((s) => (max > 0 ? (Math.max(0, s.value) / max) * 100 : 0));
	}
	function measure(value: number, unit: string) {
		const n = value.toLocaleString("en-US", { maximumFractionDigits: 1 });
		return unit ? `${n} ${unit}` : n;
	}

	const SOURCE_ICON: Record<string, string> = {
		messages: "mynaui:message",
		calendar: "mynaui:calendar",
		health: "mynaui:heart",
		places: "mynaui:map-pin",
		browser: "mynaui:globe",
		mail: "mynaui:envelope",
		photos: "mynaui:image",
	};

	function open(e: MouseEvent, route: string | null | undefined) {
		e.preventDefault();
		if (route) onopen(route);
	}
</script>

{#snippet findingBlock(f: (typeof findings)[number], i: number)}
	<div class="home-finding" style="--d: {0.12 + i * 0.08}s">
		<p class="home-sentence">{f.sentence}</p>
		{#if f.chart?.series.length}
			{@const w = widths(f.chart.series)}
			<div class="home-bars" role="img" aria-label={f.chart.series.map((s) => `${s.label} ${measure(s.value, f.chart?.unit ?? "")}`).join(", ")}>
				{#each f.chart.series as bar, j (j)}
					<span class="home-bar-label" aria-hidden="true">{bar.label}</span>
					<span class="home-bar-track" aria-hidden="true"><span class="home-bar" style="--w: {w[j]}%; --j: {j}"></span></span>
					<span class="home-bar-value" aria-hidden="true">{measure(bar.value, f.chart.unit)}</span>
				{/each}
			</div>
		{/if}
		<span class="home-method">{f.method}</span>
	</div>
{/snippet}

{#snippet noticed(title: string)}
	{#if discoveries.length}
		<span class="home-label">{title}</span>
		<ul class="home-rows">
			{#each discoveries.slice(0, 4) as d, i (d.id)}
				<li style="--d: {0.3 + i * 0.05}s">
					<a class="home-row" href={d.routes[0] ?? "#"} onclick={(e) => open(e, d.routes[0])}>
						<span class="home-row-title">{d.title}</span>
						<span class="home-row-line">{d.line}</span>
					</a>
				</li>
			{/each}
		</ul>
	{/if}
{/snippet}

<div class="home">
		{#if page === "days" && lead}
			<div class="home-days">
				<article class="home-article">
					{#if lead.date}<span class="home-kicker">{weekday(lead.date)}</span>{/if}
					<h2>{lead.title}</h2>
					{#if lead.text}<p class="home-prose">{lead.text}</p>{/if}
					{#if lead.route}
						<p class="home-more"><TextAction quiet onclick={() => lead?.route && onopen(lead.route)}>Read the whole day</TextAction></p>
					{/if}
				</article>
				{#if rest.length}
					<aside class="home-aside" aria-label="The rest of your week">
						<span class="home-label">The rest of your week</span>
						<ul class="home-week">
							{#each rest as d, i (d.date)}
								<li style="--d: {0.2 + i * 0.05}s">
									{#if d.state === "written" && d.route}
										<a class="home-day" href={d.route} onclick={(e) => open(e, d.route)}>
											<span class="home-day-name">{weekday(d.date)}</span>
											<span class="home-day-title">{dayLine(d)}</span>
										</a>
									{:else}
										<span class="home-day is-later">
											<span class="home-day-name">{weekday(d.date)}</span>
											<span class="home-day-title">
												{#if d.state === "writing"}<Icon icon="mynaui:spinner" width="12" height="12" class="home-spin" />{/if}
												{dayLine(d)}
											</span>
										</span>
									{/if}
								</li>
							{/each}
						</ul>
					</aside>
				{/if}
			</div>
		{:else if page === "numbers"}
			{#if lastNight && chart}
				<section class="home-sleep" aria-label="Sleep each night">
					<div class="home-big"><span class="home-big-value">{lastNight.value}</span><span class="home-big-line">{lastNight.line}</span></div>
					<svg class="home-sleep-chart" viewBox="0 0 {SLEEP_W} {SLEEP_H}" role="img" aria-label={chart.label}>
						{#if chart.band}<rect class="band" x="0" y={chart.band.y} width={SLEEP_W} height={chart.band.h} />{/if}
						{#each chart.bars as b, i (b.key)}
							<rect class="night" class:last={b.last} style="--i: {i}" x={b.x} y={b.y} width={b.w} height={b.h} rx="2" />
						{/each}
						<line class="base" x1="0" x2={SLEEP_W} y1={SLEEP_H - 1.5} y2={SLEEP_H - 1.5} />
					</svg>
					<span class="home-ends">
						<span>{chart.first}</span>
						{#if chart.band}<span class="home-legend"><span class="home-swatch"></span>Your usual range</span>{/if}
						<span>{chart.last}</span>
					</span>
				</section>
			{/if}
			{#each findings.filter((f) => f.chart?.series.length).slice(0, 2) as f, i (f.id)}
				{@render findingBlock(f, i + 1)}
			{/each}
		{:else if page === "insights"}
			{#each findings as f, i (f.id)}
				{@render findingBlock(f, i)}
			{/each}
			{@render noticed(findings.length ? "Also noticed" : "What your server noticed")}
		{:else if page === "threads"}
			<ul class="home-projects" aria-label="Projects {name} found">
				{#each ordinary.slice(0, 5) as p, i (p.id)}
					{@const next = tasks[p.id]?.[0]}
					<li class="home-project" style="--d: {0.12 + i * 0.06}s">
						<div class="home-project-words">
							<span class="home-project-name">{p.name}</span>
							{#if next}<span class="home-project-brief">Next · {next.title}</span>
							{:else}<span class="home-project-brief">{p.brief}</span>{/if}
							{#if p.evidence.length}
								<span class="home-project-from">From {p.evidence.slice(0, 2).map((e) => e.text).join(" and ")}</span>
							{/if}
							{#if errors.has(p.id)}<span role="alert" class="home-project-error">{errors.get(p.id)}</span>{/if}
						</div>
						{#if kept.has(p.id)}
							<TextAction quiet onclick={() => onopen(kept.get(p.id) ?? "/projects")}>Kept</TextAction>
						{:else}
							<Button variant="secondary" onclick={() => keep(p.id)} loading={keeping.get(p.id) ?? false}>Keep</Button>
						{/if}
					</li>
				{/each}
			</ul>
			{@render noticed("Also noticed")}
		{:else if page === "ownership"}
			<ul class="home-sources" aria-label="What {name} has read">
				{#each sources as s, i (s.id)}
					<li class="home-source" style="--d: {0.12 + i * 0.05}s">
						<Icon icon={SOURCE_ICON[s.id] ?? "mynaui:folder"} width="16" height="16" class="home-source-icon" />
						<span class="home-source-name">{s.label}</span>
						{#if s.state === "read"}
							<span class="home-source-state"><Icon icon="mynaui:check" width="14" height="14" />Read through</span>
						{:else}
							<span class="home-source-state">
								{#if s.progress !== null}<span class="home-progress" aria-hidden="true"><span style="--p: {Math.max(0.04, s.progress)}"></span></span>{/if}
								Reading
							</span>
						{/if}
					</li>
				{/each}
			</ul>
		{/if}

</div>

<style>
	.home {
		container-type: inline-size;
		max-width: 760px;
	}
	/* Each piece rises in after the title, one after another. */
	.home-article,
	.home-aside,
	.home-sleep,
	.home-finding,
	.home-rows > li,
	.home-week > li,
	.home-project,
	.home-source {
		animation: home-rise 0.5s var(--ease-premium) var(--d, 0.08s) backwards;
	}
	.home-label {
		display: block;
		margin: 32px 0 4px;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}

	/* Days: the day in full, the rest of the week beside it. */
	.home-days {
		display: grid;
		grid-template-columns: minmax(0, 1fr) 240px;
		gap: 48px;
		align-items: start;
	}
	.home-kicker {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	.home-article h2 {
		margin: 4px 0 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 32px;
		line-height: 40px;
	}
	.home-prose {
		margin: 16px 0 0;
		font-family: var(--font-serif);
		font-size: 19px;
		line-height: 30px;
		color: var(--color-foreground);
	}
	.home-more {
		margin: 12px 0 0;
	}
	.home-aside .home-label {
		margin-top: 0;
	}
	.home-week,
	.home-rows,
	.home-projects,
	.home-sources {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.home-week {
		border-top: 1px solid var(--color-border-subtle);
	}
	.home-day {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 12px 0;
		border-bottom: 1px solid var(--color-border-subtle);
		color: inherit;
		text-decoration: none;
		font-size: var(--text-small);
		line-height: 20px;
	}
	a.home-day:hover .home-day-title {
		color: var(--color-foreground);
	}
	.home-day-name {
		color: var(--color-foreground-subtle);
	}
	.home-day-title {
		display: flex;
		align-items: center;
		gap: 6px;
		color: var(--color-foreground-muted);
		transition: color 150ms var(--ease-premium);
	}
	.home-day.is-later .home-day-title {
		color: var(--color-foreground-subtle);
	}

	/* Numbers: last night large, each night against the usual range. */
	.home-big {
		display: flex;
		align-items: baseline;
		gap: 16px;
		flex-wrap: wrap;
	}
	.home-big-value {
		font-family: var(--font-serif);
		font-size: 48px;
		line-height: 56px;
		font-variant-numeric: lining-nums tabular-nums;
	}
	.home-big-line {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	.home-sleep-chart {
		display: block;
		width: 100%;
		max-width: 640px;
		height: auto;
		margin-top: 12px;
	}
	.home-sleep-chart .band {
		fill: color-mix(in srgb, var(--color-primary) 12%, transparent);
	}
	.home-sleep-chart .night {
		fill: color-mix(in srgb, var(--color-foreground) 28%, transparent);
		transform-box: fill-box;
		transform-origin: bottom;
		animation: home-grow 0.5s var(--ease-premium) calc(0.2s + var(--i) * 0.04s) backwards;
	}
	.home-sleep-chart .night.last {
		fill: var(--color-primary);
	}
	.home-sleep-chart .base {
		stroke: var(--color-border);
		stroke-width: 1;
	}
	.home-ends {
		display: flex;
		justify-content: space-between;
		max-width: 640px;
		margin-top: 6px;
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
	}
	.home-legend {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.home-swatch {
		width: 10px;
		height: 10px;
		border-radius: var(--radius-xs);
		background: color-mix(in srgb, var(--color-primary) 24%, transparent);
	}

	/* A finding: the sentence, its bars, and how it was worked out. */
	.home-finding + .home-finding,
	.home-sleep + .home-finding {
		margin-top: 32px;
		padding-top: 24px;
		border-top: 1px solid var(--color-border-subtle);
	}
	.home-sentence {
		margin: 0;
		font-family: var(--font-serif);
		font-size: 24px;
		line-height: 32px;
		max-width: 680px;
	}
	.home-bars {
		display: grid;
		grid-template-columns: max-content minmax(0, 1fr) max-content;
		align-items: center;
		gap: 6px 12px;
		max-width: 640px;
		margin-top: 16px;
		font-size: var(--text-small);
	}
	.home-bar-label {
		color: var(--color-foreground-muted);
	}
	.home-bar-track {
		height: 8px;
	}
	.home-bar {
		display: block;
		width: var(--w);
		height: 100%;
		border-radius: var(--radius-xs);
		background: var(--color-foreground-subtle);
		transform-origin: left;
		animation: home-grow-x 0.5s var(--ease-premium) calc(0.3s + var(--j) * 0.05s) backwards;
	}
	.home-bar-value {
		color: var(--color-foreground);
		font-variant-numeric: tabular-nums;
	}
	.home-method {
		display: block;
		margin-top: 12px;
		font-size: var(--text-caption);
		line-height: 18px;
		color: var(--color-foreground-subtle);
	}

	/* What else your server noticed, and the projects: rows between rules. */
	.home-rows {
		border-top: 1px solid var(--color-border-subtle);
	}
	.home-row {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 12px 0;
		border-bottom: 1px solid var(--color-border-subtle);
		color: inherit;
		text-decoration: none;
	}
	.home-row-title,
	.home-project-name {
		font-family: var(--font-serif);
		font-size: 18px;
		line-height: 24px;
	}
	.home-row-line,
	.home-project-brief {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.home-projects {
		max-width: 640px;
		border-top: 1px solid var(--color-border-subtle);
	}
	.home-project {
		display: flex;
		align-items: center;
		gap: 16px;
		padding: 12px 0;
		border-bottom: 1px solid var(--color-border-subtle);
	}
	.home-project-words {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.home-project-error {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-error);
	}
	.home-project-from {
		font-size: var(--text-caption);
		line-height: 18px;
		color: var(--color-foreground-subtle);
	}

	/* Ownership: each source, read through or still reading. */
	.home-sources {
		max-width: 640px;
		border-top: 1px solid var(--color-border-subtle);
	}
	.home-source {
		display: flex;
		align-items: center;
		gap: 16px;
		height: 48px;
		padding: 0 4px;
		border-bottom: 1px solid var(--color-border-subtle);
	}
	.home-source :global(.home-source-icon) {
		color: var(--color-foreground-muted);
	}
	.home-source-name {
		flex: 1;
		font-size: var(--text-body);
	}
	.home-source-state {
		display: flex;
		align-items: center;
		gap: 8px;
		font-size: var(--text-small);
		color: var(--color-foreground-subtle);
	}
	.home-progress {
		width: 64px;
		height: 4px;
		border-radius: var(--radius-xs);
		background: var(--color-border-subtle);
		overflow: hidden;
	}
	.home-progress > span {
		display: block;
		width: calc(var(--p) * 100%);
		height: 100%;
		background: var(--color-foreground-muted);
		transition: width 600ms var(--ease-premium);
	}

	:global(.home-spin) {
		animation: home-turn 1s linear infinite;
	}

	@container (max-width: 640px) {
		.home-days {
			grid-template-columns: minmax(0, 1fr);
			gap: 32px;
		}
	}

	@keyframes home-rise {
		from {
			opacity: 0;
			transform: translateY(6px);
		}
		to {
			opacity: 1;
			transform: translateY(0);
		}
	}
	@keyframes home-grow {
		from {
			transform: scaleY(0);
		}
		to {
			transform: scaleY(1);
		}
	}
	@keyframes home-grow-x {
		from {
			transform: scaleX(0);
		}
		to {
			transform: scaleX(1);
		}
	}
	@keyframes home-turn {
		to {
			transform: rotate(360deg);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.home-article,
		.home-aside,
		.home-sleep,
		.home-finding,
		.home-rows > li,
		.home-week > li,
		.home-project,
		.home-source,
		.home-sleep-chart .night,
		.home-bar {
			animation: none;
		}
		:global(.home-spin) {
			animation-duration: 3s;
		}
	}
</style>
