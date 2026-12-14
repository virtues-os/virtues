<!--
	DaysList: your days beside the day page, newest first, each one only its
	date ("13 December 2026"), in the Inbox list's rows. The rows themselves
	are in lib/wiki/daysList.ts: a day with a page in full ink, a day with
	records and no page quieter, a run of days with nothing recorded folded
	into one small row, and a little air between the weeks. Today is in the
	accent.

	With `query` set the list is a search instead: a date you type ("last
	friday", "oct 5") is offered as a day to go to, and the days whose page
	mentions the words are listed with the line they are in.

	↑ and ↓ move to the day above or below and open it.
-->
<script lang="ts">
	import { onMount, tick, untrack } from "svelte";
	import Icon from "$lib/components/Icon.svelte";
	import { veiled } from "$lib/actions/veil";
	import { glide } from "$lib/actions/glide";
	import { veil } from "$lib/stores/veil.svelte";
	import { getLocalDateSlug, parseDateSlug } from "$lib/utils/dateUtils";
	import { namedDays } from "$lib/search/dates";
	import { listDays, listYears, searchDays, type WikiDayApi } from "$lib/wiki/api";
	import { dayRows, dayTitle, matchLine, type DayTitle, type ListedDay, type MatchLine } from "$lib/wiki/daysList";

	interface Props {
		/** The open day, `YYYY-MM-DD`, when a day page is open beside the list. */
		current: string | null;
		/** What you are searching for; empty while you are not. */
		query?: string;
		onOpen: (date: string) => void;
	}

	let { current, query = "", onOpen }: Props = $props();

	/** Days are fetched a season at a time, as you scroll toward the end. */
	const CHUNK_DAYS = 92;
	/** How near the end the next season starts loading. */
	const LOAD_AHEAD_PX = 800;

	const today = getLocalDateSlug();
	let days = $state<WikiDayApi[]>([]);
	/** The oldest day the list reaches so far. */
	let until = $state(today);
	/** The first day of the earliest year your server has, once known. */
	let earliest: string | null = null;
	let done = $state(false);
	let loading = $state(false);
	let failed = $state(false);
	let body = $state<HTMLElement | null>(null);

	const rows = $derived(dayRows(days, today, until));

	function addDays(slug: string, n: number): string {
		const d = parseDateSlug(slug);
		return getLocalDateSlug(new Date(d.getFullYear(), d.getMonth(), d.getDate() + n));
	}

	/** Load from the day before `until` back to `from`, or a season when `from` is not given. */
	async function loadMore(from?: string) {
		if (loading || done) return;
		loading = true;
		failed = false;
		try {
			const end = until === today && days.length === 0 ? today : addDays(until, -1);
			let start = from && from < end ? addDays(from, -14) : addDays(end, -(CHUNK_DAYS - 1));
			const last = earliest !== null && start <= earliest;
			if (last) start = earliest!;
			const more = await listDays(start, end);
			const seen = new Set(days.map((d) => d.date));
			days = [...days, ...more.filter((d) => !seen.has(d.date))];
			if (last || (earliest === null && more.length === 0)) {
				done = true;
				// Nothing older: the list ends on the first day your server has, not on a run of empty ones.
				const oldest = days.reduce((m, d) => (d.date < m ? d.date : m), today);
				until = oldest;
			} else {
				until = start;
			}
		} catch (e) {
			console.error("Failed to load your days:", e);
			failed = true;
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		void (async () => {
			try {
				const years = await listYears();
				const first = years.filter((y) => y.days_recorded > 0).reduce<number | null>((m, y) => (m === null || y.year < m ? y.year : m), null);
				if (first !== null) earliest = `${first}-01-01`;
			} catch {
				// Without the years the list loads until a season comes back empty.
			}
			await loadMore(current ?? undefined);
			await tick();
			reveal("center");
			fill();
		})();
	});

	/** Keep loading while the list is shorter than its pane. */
	function fill() {
		if (!body || done || failed || query) return;
		if (body.scrollHeight - body.scrollTop - body.clientHeight < LOAD_AHEAD_PX) void loadMore().then(() => tick().then(fill));
	}

	// A day opened from elsewhere (the page's own arrows, a link) that is older
	// than the list reaches: load down to it.
	$effect(() => {
		const c = current;
		if (!c || c >= untrack(() => until) || untrack(() => done)) return;
		void untrack(() => loadMore(c)).then(() => tick().then(() => reveal("center")));
	});

	// The open day stays in view.
	$effect(() => {
		current;
		void tick().then(() => reveal("nearest"));
	});

	/** Scroll the open day into the list's view. Only the list scrolls: `scrollIntoView` would move the panes around it too. */
	function reveal(how: "center" | "nearest") {
		if (!body || !current || query) return;
		const row = body.querySelector<HTMLElement>(`[data-date="${current}"]`);
		if (!row) return;
		const top = row.offsetTop;
		const h = row.offsetHeight;
		if (how === "center") body.scrollTop = top - (body.clientHeight - h) / 2;
		else if (top < body.scrollTop) body.scrollTop = top - 8;
		else if (top + h > body.scrollTop + body.clientHeight) body.scrollTop = top + h - body.clientHeight + 8;
	}

	// ── Search ─────────────────────────────────────────────────────────────

	interface Hit {
		date: string;
		title: DayTitle;
		line: MatchLine | null;
	}

	const q = $derived(query.trim());
	/** A date the words name, offered as a day to go to. */
	const named = $derived(q ? (namedDays(q)[0] ?? null) : null);
	let hits = $state<Hit[]>([]);
	let searched = $state("");
	let searchFailed = $state(false);

	$effect(() => {
		const words = q;
		if (!words) {
			hits = [];
			searched = "";
			return;
		}
		const timer = setTimeout(() => void runSearch(words), 180);
		return () => clearTimeout(timer);
	});

	async function runSearch(words: string) {
		searchFailed = false;
		let found: ListedDay[];
		try {
			// An older server has no search: look through the days the list has loaded.
			found = (await searchDays(words)) ?? days.filter((d) => d.article && matchLine(d.article, words));
		} catch (e) {
			console.error("Failed to search your days:", e);
			if (q === words) searchFailed = true;
			return;
		}
		if (q !== words) return;
		hits = found.map((d) => ({
			date: d.date,
			title: dayTitle(d.date),
			line: d.article ? matchLine(d.article, words) : null,
		}));
		searched = words;
	}

	/** Return in the search field: the day the words name, or else the first day found. */
	export function submit() {
		if (named) onOpen(named.date);
		else if (hits[0]) onOpen(hits[0].date);
	}

	// ── Keys ───────────────────────────────────────────────────────────────

	function keydown(e: KeyboardEvent) {
		if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
		if (e.metaKey || e.ctrlKey || e.altKey) return;
		const list = query ? hits.map((h) => h.date) : rows.flatMap((r) => (r.kind === "day" ? [r.date] : []));
		if (list.length === 0) return;
		e.preventDefault();
		const at = current ? list.indexOf(current) : -1;
		const next = list[Math.max(0, Math.min(list.length - 1, at < 0 ? 0 : at + (e.key === "ArrowDown" ? 1 : -1)))];
		if (next && next !== current) {
			onOpen(next);
			void tick().then(() => body?.querySelector<HTMLElement>(`[data-date="${next}"]`)?.focus({ preventScroll: true }));
		}
	}
</script>

{#snippet title(t: DayTitle)}
	<span class="tt">{t.n} {t.month} {t.year}</span>
{/snippet}

{#if query}
	{#if named}
		<div class="goto-wrap">
			<button type="button" class="goto" onclick={() => onOpen(named.date)}>
				<Icon icon="mynaui:corner-down-left" width="14" />
				<span>Go to <span class="gd">{named.title}</span></span>
				<kbd>Return</kbd>
			</button>
		</div>
	{/if}
	{#if searchFailed}
		<p class="hits">Your server couldn't search your days. Try again.</p>
	{:else if searched && searched === q}
		<p class="hits" role="status">
			{#if hits.length === 0}No page mentions “{q}”
			{:else if hits.length === 1}1 day mentions “{q}”
			{:else}{hits.length >= 50 ? "50 most recent days that mention" : `${hits.length} days mention`} “{q}”{/if}
		</p>
	{/if}
{/if}

<!-- The rows are buttons; the arrow keys reach this from whichever one has focus. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
	class="body"
	bind:this={body}
	onscroll={fill}
	onkeydown={keydown}
	use:glide={{ rows: ".trow:not(.gap)", skip: (row) => row.classList.contains("on") }}
>
	{#if query}
		{#each hits as hit (hit.date)}
			<button
				type="button"
				class="trow hit"
				class:on={hit.date === current}
				data-date={hit.date}
				onclick={() => onOpen(hit.date)}
			>
				{@render title(hit.title)}
				{#if hit.line}
					<span class="hs" use:veiled={{ hiding: veil.hiding, phrases: hit.line.phrases }}
						>{hit.line.before}<mark>{hit.line.match}</mark>{hit.line.after}</span
					>
				{/if}
			</button>
		{/each}
	{:else}
		{#each rows as row, i (row.kind === "day" ? row.date : row.kind === "gap" ? `gap:${row.to}` : `week:${i}`)}
			{#if row.kind === "week"}
				<div class="twk" aria-hidden="true"></div>
			{:else if row.kind === "gap"}
				<div class="trow gap" title="Nothing recorded">{@render title(row.title)}</div>
			{:else}
				<button
					type="button"
					class="trow"
					class:on={row.date === current}
					class:today={row.today}
					class:quiet={!row.page}
					data-date={row.date}
					aria-current={row.date === current ? "page" : undefined}
					onclick={() => onOpen(row.date)}
				>
					{@render title(row.title)}
				</button>
			{/if}
		{/each}
		{#if failed}
			<p class="hits">Your server couldn't load more of your days. <button type="button" class="retry" onclick={() => void loadMore()}>Try again</button></p>
		{/if}
	{/if}
</div>

<style>
	.body {
		position: relative;
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		scrollbar-width: none;
		padding: 4px 8px 24px;
		/* The last rows fade under the pane's foot. */
		-webkit-mask-image: linear-gradient(black calc(100% - 24px), transparent);
		mask-image: linear-gradient(black calc(100% - 24px), transparent);
	}

	/* The Inbox list's row: the date at label size, one fill that glides to
	   the row you point at, and a little give under the press. */
	.trow {
		display: flex;
		align-items: center;
		width: 100%;
		min-height: 36px;
		padding: 8px 12px;
		box-sizing: border-box;
		border: 0;
		border-radius: var(--radius-lg);
		background: none;
		font: inherit;
		font-size: var(--text-label);
		line-height: 20px;
		text-align: left;
		color: var(--color-foreground);
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			scale var(--motion-release) var(--ease-premium);
	}
	.trow:active:not(.gap) {
		scale: 0.99;
		transition-duration: var(--motion-press);
	}
	.trow.on {
		background: var(--active-bg);
	}
	.tt {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-variant-numeric: tabular-nums;
	}
	/* A day with records and no page yet. */
	.trow.quiet {
		color: var(--color-foreground-muted);
	}
	/* Today keeps the accent whether or not it has a page yet. */
	.trow.today {
		color: var(--color-primary);
	}

	/* Days with nothing recorded: one small line for the run. */
	.trow.gap {
		min-height: 28px;
		padding: 4px 12px;
		font-size: var(--text-caption);
		line-height: 18px;
		color: var(--color-foreground-subtle);
		cursor: default;
	}
	.twk {
		height: 8px;
	}

	/* A search hit: the date, and under it the line the words are in. */
	.trow.hit {
		flex-direction: column;
		align-items: stretch;
	}
	.hs {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-caption);
		line-height: 18px;
		color: var(--color-foreground-muted);
	}
	.hs mark {
		background: var(--color-highlight);
		color: inherit;
		border-radius: var(--radius-xs);
	}

	.hits {
		margin: 0;
		padding: 4px 20px 8px;
		font-size: var(--text-caption);
		line-height: 18px;
		color: var(--color-foreground-muted);
	}
	.retry {
		border: 0;
		padding: 0;
		background: none;
		font: inherit;
		color: var(--color-foreground);
		text-decoration: underline;
		cursor: pointer;
	}

	.goto-wrap {
		padding: 0 8px 4px;
	}
	.goto {
		display: flex;
		align-items: center;
		gap: 12px;
		width: 100%;
		min-height: 36px;
		padding: 8px 12px;
		border: 0;
		border-radius: var(--radius-lg);
		background: var(--active-bg);
		font: inherit;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground-muted);
		text-align: left;
		cursor: pointer;
		transition: scale var(--motion-release) var(--ease-premium);
	}
	.goto:active {
		scale: 0.99;
		transition-duration: var(--motion-press);
	}
	.goto .gd {
		color: var(--color-foreground);
	}
	.goto kbd {
		margin-left: auto;
		display: inline-flex;
		align-items: center;
		height: 20px;
		padding: 0 6px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-sm);
		font-family: inherit;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}

	@media (prefers-reduced-motion: reduce) {
		.trow,
		.goto {
			transition: none;
		}
		.trow:active:not(.gap),
		.goto:active {
			scale: none;
		}
	}
</style>
