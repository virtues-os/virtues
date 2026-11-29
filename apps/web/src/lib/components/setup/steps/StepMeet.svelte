<!--
	Meet yourself, the close of Setup. It opens once Your AI is connected.
	Leaving Connections has usually started the server's one-time setup pass
	already; this page asks for it again (POST /api/setup/pass, which is
	idempotent), for a server whose Connections step was settled elsewhere,
	and reads what the pass has found (GET /api/setup/meet), every five
	seconds while it runs.

	Four parts, each under a serif heading with its glyph. The first three
	come in the order Welcome's answer sets (`partsFor`). A card marks only
	what can be acted on: a day to open, a thread to start. Findings are the
	server's words on the paper, unframed.
	  - Your last two weeks: each day the server has written, as a card that
	    opens its page, with its date, title and abstract, and a line under
	    the heading for the day it is writing. Days still waiting
	    are not listed, and the server leaves out days without enough to
	    write from. On a Virtues subscription the pass stops starting days
	    once its own AI spend reaches the server's setup limit
	    (`pass.stopped_at_limit`). The hourly day writer then writes the days
	    it can cut, one at a time, and one quiet line says so, with no amount.
	  - From your own record: findings the server computed in code against
	    the person's own history, two across, each with an ink bar chart and
	    the line that says how it was computed.
	  - What you're in the middle of: suggested threads, each a card with
	    what it rests on and a choice to start it or set it aside.
	  - Sensitive threads: suggestions touching health, intimacy, grief,
	    family conflict, money trouble or a habit the person may be trying to
	    change. They sit behind a closed disclosure, with their cards beside
	    it once opened, and nothing of them is on the page until then.

	The page shows no counts, percentages or tallies, because someone in
	recovery sees it too. A chart's values are measurements, written as text.
	While the pass looks for findings, the line under the heading names only
	what the server is receiving that the findings read (sleep, the
	calendar), and otherwise says it is looking without naming anything.

	Motion is one level deep: the cards, findings and lines that arrive
	rise in turn, and the parts around them do not fade.

	Going on into the app, by Open Virtues or by any link here, is the
	page's `onenter`: the Setup page releases the app's gate first, so a link
	into a day page does not bounce back here. "A note from us" goes the same
	way, to the founder's letter, which every server keeps as a default page
	(api/default_pages.rs). The button shows only while that page exists.
-->
<script lang="ts">
	import { onDestroy, onMount } from "svelte";
	import { findDefaultPage } from "$lib/api/defaultPages";
	import {
		ApiError,
		acceptThreadSuggestion,
		dismissThreadSuggestion,
		getSetupMeet,
		startSetupPass,
		type SetupFindingChart,
		type SetupMeet,
		type SetupMeetDay,
		type ThreadSuggestion,
	} from "$lib/api/client";
	import { parseDateSlug } from "$lib/utils/dateUtils";
	import Button from "$lib/components/Button.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import Card from "$lib/components/Card.svelte";
	import StepFrame from "../StepFrame.svelte";
	import { setup } from "../setup.svelte";
	import type { StartWith } from "$lib/settings/startWith";

	interface Props {
		/** Go on into the app, at `to`. */
		onenter: (to: string) => void;
		/** Going on is under way. */
		entering?: boolean;
	}

	let { onenter, entering = false }: Props = $props();

	type Part = "days" | "findings" | "threads";
	/** The part Welcome's answer names comes first. Insights and numbers
	 *  both open on the findings, the server's patterns with their charts.
	 *  Taking my life back has no part of its own, so it keeps the usual
	 *  order. */
	function partsFor(answer: StartWith | null): Part[] {
		if (answer === "insights" || answer === "numbers") return ["findings", "days", "threads"];
		if (answer === "threads") return ["threads", "days", "findings"];
		return ["days", "findings", "threads"];
	}
	const order = $derived(partsFor(setup.startWith));

	/** The founder's letter, a default page. Null when it was deleted, on a
	 *  server older than default pages, or while it can't be read. */
	let letterId = $state<string | null>(null);
	onMount(() => {
		findDefaultPage("founders_letter")
			.then((p) => (letterId = p?.page_id ?? null))
			.catch((e) => console.info("[setup] the letter page could not be read", e));
	});

	const POLL_MS = 5000;
	/** Reads that fail in a row, with nothing read yet, before the page stops
	 *  waiting and shows what it can say without the pass. */
	const GIVE_UP_AFTER = 3;

	let meet = $state<SetupMeet | null>(null);
	/** The server took the start. A pass it took can still read as not
	 *  started for a moment, so that reads as running. */
	let started = $state(false);
	/** Nothing could be read: a server older than the setup pass, or one
	 *  that stopped answering. */
	let unavailable = $state(false);
	let failures = 0;
	let live = true;
	let timer: ReturnType<typeof setTimeout> | null = null;

	const ownerName = $derived(setup.profile?.preferred_name?.trim() || "");
	const title = $derived(`Welcome home${ownerName ? `, ${ownerName}` : ""}.`);

	const running = $derived(
		meet ? meet.pass.state === "running" || (meet.pass.state === "not_started" && started) : !unavailable,
	);

	const days = $derived((meet?.days ?? []).filter((d) => d.state !== "waiting"));
	/** The day being written is a line under the heading; written days are cards. */
	const writing = $derived(days.filter((d) => d.state === "writing"));
	const written = $derived(days.filter((d) => d.state === "written"));
	/** The setup limit stopped the pass before some days. A server older than
	 *  the limit sends no field, which reads as false. */
	const stoppedAtLimit = $derived(meet?.pass.stopped_at_limit === true);
	/** The wallet was empty, so the pass stopped before some days. */
	const stoppedForWallet = $derived(meet?.pass.stopped_for_wallet === true);
	const findings = $derived(meet?.findings ?? []);

	// ── suggestions ───────────────────────────────────────────────────────
	type Choice = "starting" | "setting-aside" | "started" | "set-aside";
	let choices = $state<Record<string, Choice>>({});
	let choiceErrors = $state<Record<string, string>>({});
	/** Each group as shown: a suggestion the person chose stays in its place
	 *  with its answer, after the server stops listing it as open. */
	let ordinary = $state<ThreadSuggestion[]>([]);
	let sensitive = $state<ThreadSuggestion[]>([]);
	let sensitiveOpen = $state(false);

	function merge(shown: ThreadSuggestion[], open: ThreadSuggestion[]): ThreadSuggestion[] {
		const byId = new Map(open.map((s) => [s.id, s]));
		const kept = shown.filter((s) => byId.has(s.id) || choices[s.id]).map((s) => byId.get(s.id) ?? s);
		const ids = new Set(kept.map((s) => s.id));
		return [...kept, ...open.filter((s) => !ids.has(s.id))];
	}

	async function choose(s: ThreadSuggestion, accept: boolean) {
		if (choices[s.id]) return;
		choices[s.id] = accept ? "starting" : "setting-aside";
		delete choiceErrors[s.id];
		try {
			if (accept) await acceptThreadSuggestion(s.id);
			else await dismissThreadSuggestion(s.id);
			choices[s.id] = accept ? "started" : "set-aside";
		} catch (e) {
			delete choices[s.id];
			// A 400 carries the server's own sentence for why, written for the
			// person ("This suggestion is already a thread..."), and trying
			// again would not change it.
			choiceErrors[s.id] =
				e instanceof ApiError && e.status === 400 && e.message
					? e.message
					: accept
						? "Your server couldn't start this thread. Try again."
						: "Your server couldn't set this aside. Try again.";
		}
	}

	// ── the pass ──────────────────────────────────────────────────────────
	async function read() {
		timer = null;
		try {
			const next = await getSetupMeet();
			if (!live) return;
			failures = 0;
			meet = next;
			ordinary = merge(ordinary, next.suggestions.ordinary);
			sensitive = merge(sensitive, next.suggestions.sensitive);
		} catch (e) {
			if (!live) return;
			failures += 1;
			// A 404 is a server older than the setup pass. It will never have
			// one to show, so the page says so at once instead of reading as
			// working through three more polls.
			if (!meet && (isMissing(e) || failures >= GIVE_UP_AFTER)) unavailable = true;
		}
		if (live && running) timer = setTimeout(read, POLL_MS);
	}

	function isMissing(e: unknown): boolean {
		return e instanceof ApiError && e.status === 404;
	}

	onMount(() => {
		void (async () => {
			try {
				await startSetupPass();
				started = true;
			} catch (e) {
				// A server older than the pass has nothing to read either.
				if (isMissing(e)) {
					unavailable = true;
					return;
				}
				// A pass that could not start reads as not started: the read
				// below shows it.
			}
			if (live) await read();
		})();
	});

	onDestroy(() => {
		live = false;
		if (timer) clearTimeout(timer);
		timer = null;
	});

	// ── words ─────────────────────────────────────────────────────────────
	function weekday(date: string): string {
		return parseDateSlug(date).toLocaleDateString("en-US", { weekday: "long" });
	}

	/** A day card's date: "Friday, October 30". The last two weeks need no year. */
	function dayDate(date: string): string {
		return parseDateSlug(date).toLocaleDateString("en-US", { weekday: "long", month: "long", day: "numeric" });
	}

	/** A finding's chart: each bar's share of the longest one, as a width. */
	function widths(chart: SetupFindingChart): number[] {
		const max = Math.max(0, ...chart.series.map((s) => s.value));
		return chart.series.map((s) => (max > 0 ? (Math.max(0, s.value) / max) * 100 : 0));
	}

	function measure(value: number, unit: string): string {
		const n = value.toLocaleString("en-US", { maximumFractionDigits: 1 });
		return unit ? `${n} ${unit}` : n;
	}

	/** The chat importer's provider ids (applets/chat_import), in words. */
	const CHAT_SITES: Record<string, string> = {
		chatgpt: "ChatGPT",
		claude: "Claude",
		gemini: "Gemini",
		grok: "Grok",
		hermes: "Hermes Agent",
		openclaw: "OpenClaw",
	};

	function andList(items: string[]): string {
		return items.length <= 1 ? (items[0] ?? "") : `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
	}

	/** What is connected, in words, for the page that has nothing else yet. */
	const connected = $derived.by(() => {
		const lines = [setup.arrived("mac"), setup.arrived("phone")].filter((l): l is string => !!l);
		const sites = setup.chats.map((h) => CHAT_SITES[h.provider] ?? h.provider);
		if (sites.length) lines.push(`Your server has your chats from ${andList(sites)}.`);
		return lines;
	});

	/** What the findings read that is arriving, for the line shown while
	 *  they are looked for. The findings compare nights of sleep, against
	 *  the calendar among other things. */
	const lookingIn = $derived.by(() => {
		const parts: string[] = [];
		if (setup.receiving("health_sleep")) parts.push("sleep");
		if (setup.receiving("calendar_event")) parts.push("calendar");
		return parts.length ? `Looking for patterns in your ${andList(parts)}.` : "Looking for patterns in your own record.";
	});

	const empty = $derived(
		!running && !days.length && !findings.length && !ordinary.length && !sensitive.length,
	);

	/** A link into the app goes through the gate's release first. */
	function follow(e: MouseEvent, route: string) {
		if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
		e.preventDefault();
		onenter(route);
	}
</script>


{#snippet choice(s: ThreadSuggestion)}
	<div class="meet-foot">
		{#if choices[s.id] === "started"}
			<p role="status" class="meet-said">Started. It's in Threads.</p>
		{:else if choices[s.id] === "set-aside"}
			<p role="status" class="meet-said meet-said-aside">You set this aside.</p>
		{:else}
			<Button
				variant="secondary"
				disabled={!!choices[s.id]}
				loading={choices[s.id] === "starting"}
				onclick={() => choose(s, true)}
			>
				Start this thread
			</Button>
			<TextAction quiet disabled={!!choices[s.id]} onclick={() => choose(s, false)}>Not now</TextAction>
		{/if}
	</div>
	{#if choiceErrors[s.id]}
		<p role="alert" class="meet-error">{choiceErrors[s.id]}</p>
	{/if}
{/snippet}

{#snippet evidence(s: ThreadSuggestion)}
	<ul class="meet-evidence">
		{#each s.evidence as e, i (i)}
			<li>
				{#if e.route}
					{@const route = e.route}
					<a class="meet-ev" href={route} onclick={(ev) => follow(ev, route)}>{e.text}</a>
				{:else}
					{e.text}
				{/if}
			</li>
		{/each}
	</ul>
{/snippet}

{#snippet suggestion(s: ThreadSuggestion, i: number)}
	<article class="meet-item meet-thread" style:--i={i} aria-labelledby="meet-s-{s.id}">
		<Card class="meet-card">
			<h3 id="meet-s-{s.id}" class="meet-card-title">{s.name}</h3>
			<p class="meet-card-line">{s.brief}</p>
			{#if s.evidence.length}{@render evidence(s)}{/if}
			{@render choice(s)}
		</Card>
	</article>
{/snippet}

{#snippet sensitiveSuggestion(s: ThreadSuggestion, i: number)}
	<article class="meet-item meet-opened" style:--i={i} aria-labelledby="meet-s-{s.id}">
		<Card padding="none" class="meet-card meet-wide{s.evidence.length ? ' has-evidence' : ''}">
			<div class="meet-wide-main">
				<h3 id="meet-s-{s.id}" class="meet-card-title">{s.name}</h3>
				<p class="meet-card-line">{s.brief}</p>
				{@render choice(s)}
			</div>
			{#if s.evidence.length}{@render evidence(s)}{/if}
		</Card>
	</article>
{/snippet}

{#snippet glyph(part: Part)}
	<svg class="meet-glyph" aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
		{#if part === "days"}
			<path d="M6 3.5h8l4 4v13H6z M14 3.5v4h4 M9 12h6 M9 16h6"></path>
		{:else if part === "findings"}
			<path d="M4 20h16 M7 17v-5 M12 17V7 M17 17v-8"></path>
		{:else}
			<path d="M12 4l8 4-8 4-8-4z M4 12l8 4 8-4 M4 16l8 4 8-4"></path>
		{/if}
	</svg>
{/snippet}

{#snippet daysPart(at: number)}
	<section class="meet-part" style:--part={at} aria-labelledby="meet-days">
		<h2 id="meet-days" class="meet-head">{@render glyph("days")}Your last two weeks</h2>
		{#each writing as day (day.date)}
			<p class="meet-sub">Writing {weekday(day.date)}.</p>
		{/each}
		{#if written.length}
			<div class="meet-grid">
				{#each written as day, i (day.date)}
					{#if day.route}
						{@const route = day.route}
						<!-- Card draws a div, so the link wraps it: the whole card opens the day. -->
						<a class="meet-item meet-day" style:--i={i} href={route} onclick={(ev) => follow(ev, route)}>
							<Card class="meet-card">{@render dayWords(day)}</Card>
						</a>
					{:else}
						<div class="meet-day meet-day-plain" style:--i={i}>
							{@render dayWords(day)}
						</div>
					{/if}
				{/each}
			</div>
		{:else if !writing.length}
			{#if running}
				<p class="meet-sub">Reading your last two weeks.</p>
			{:else if !stoppedAtLimit && !stoppedForWallet}
				<p class="meet-sub">Your server writes a page for each day after it ends.</p>
			{/if}
		{/if}
		{#if stoppedForWallet}
			<p class="setup-quiet meet-later">
				Your wallet ran out, so your server stopped writing your days here. It writes the rest once you top up in Settings
				› Billing.
			</p>
		{:else if stoppedAtLimit}
			<p class="setup-quiet meet-later">Your server writes more of your last two weeks later, one day at a time.</p>
		{/if}
	</section>
{/snippet}

{#snippet dayWords(day: SetupMeetDay)}
	<span class="meet-day-date">{dayDate(day.date)}</span>
	{#if day.title}<span class="meet-card-title meet-day-title">{day.title}</span>{/if}
	{#if day.abstract}<span class="meet-card-line">{day.abstract}</span>{/if}
{/snippet}

{#snippet findingsPart(at: number)}
	{#if findings.length || running}
		<section class="meet-part" style:--part={at} aria-labelledby="meet-findings">
			<h2 id="meet-findings" class="meet-head">{@render glyph("findings")}From your own record</h2>
			{#if findings.length}
				<div class="meet-findings">
					{#each findings as f, k (f.id)}
						<article class="meet-finding" style:--i={k}>
							<p class="meet-finding-sentence">{f.sentence}</p>
							{#if f.chart && f.chart.series.length}
								{@const chart = f.chart}
								{@const w = widths(chart)}
								<div class="meet-bars">
									{#each chart.series as bar, i (i)}
										<div class="meet-bar-item" style:--b={i}>
											<div class="meet-bar-row">
												<span class="meet-bar-label">{bar.label}</span>
												<span class="meet-bar-value">{measure(bar.value, chart.unit)}</span>
											</div>
											<div class="meet-bar" style:width="{w[i]}%" aria-hidden="true"></div>
										</div>
									{/each}
								</div>
							{/if}
							<p class="setup-quiet meet-method">{f.method}</p>
						</article>
					{/each}
				</div>
			{:else}
				<p class="meet-sub">{lookingIn}</p>
			{/if}
		</section>
	{/if}
{/snippet}

{#snippet threadsPart(at: number)}
	{#if ordinary.length || running}
		<section class="meet-part" style:--part={at} aria-labelledby="meet-threads">
			<h2 id="meet-threads" class="meet-head">{@render glyph("threads")}What you're in the middle of</h2>
			{#if ordinary.length}
				<div class="meet-grid">
					{#each ordinary as s, i (s.id)}
						{@render suggestion(s, i)}
					{/each}
				</div>
			{:else}
				<p class="meet-sub">Looking for what you're in the middle of.</p>
			{/if}
		</section>
	{/if}
{/snippet}

{#snippet ways()}
	{#if letterId}
		<TextAction quiet onclick={() => onenter(`/page/${letterId}`)} disabled={entering}>A note from us</TextAction>
	{/if}
	<Button onclick={() => onenter("/chat")} disabled={entering}>Open Virtues</Button>
{/snippet}

{#if empty}
	<StepFrame {title} actions={ways}>
		{#each connected as line (line)}
			<p>{line}</p>
		{/each}
		{#if stoppedForWallet}
			<p>Your wallet ran out, so your server stopped writing your days. It writes them once you top up in Settings › Billing.</p>
		{:else}
			<p>Your server writes a page for each day after it ends.</p>
		{/if}
	</StepFrame>
{:else}
	<StepFrame {title} subtitle="Here is what your server has found so far, and it keeps working after you go on." actions={ways}>
		<div class="meet">
			{#each order as part, at (part)}
				{#if part === "days"}
					{@render daysPart(at)}
				{:else if part === "findings"}
					{@render findingsPart(at)}
				{:else}
					{@render threadsPart(at)}
				{/if}
			{/each}

			{#if sensitive.length}
				<section class="meet-part meet-sensitive" style:--part={order.length} aria-label="Sensitive threads">
					<div class="meet-sensitive-side">
						<button
							type="button"
							class="meet-disc"
							aria-expanded={sensitiveOpen}
							aria-controls="meet-sensitive"
							onclick={() => (sensitiveOpen = !sensitiveOpen)}
						>
							<svg class="meet-chev" aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M9 6l6 6-6 6"></path></svg>
							<span>Sensitive threads</span>
						</button>
						{#if sensitiveOpen}
							<p class="meet-sub meet-sensitive-note">These touch on things that can be hard to see written down. They stay here until you choose.</p>
						{/if}
					</div>
					<div id="meet-sensitive" class="meet-sensitive-list">
						{#if sensitiveOpen}
							{#each sensitive as s, i (s.id)}
								{@render sensitiveSuggestion(s, i)}
							{/each}
						{/if}
					</div>
				</section>
			{/if}
		</div>
	</StepFrame>
{/if}

<style>
	/* The parts, each under a serif heading with its glyph, in the order
	   Welcome's answer sets. The parts stand still; what arrives in them
	   rises, part by part. */
	.meet {
		display: flex;
		flex-direction: column;
		gap: 40px;
		container-type: inline-size;
	}
	.meet-head {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		font-weight: 400;
		line-height: 28px;
	}
	.meet-glyph {
		flex: none;
		color: var(--color-foreground-subtle);
	}
	/* A line under a heading: what is being written or looked for. */
	.meet-sub {
		margin: 4px 0 0 28px;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground-subtle);
	}
	.meet-later {
		margin: 16px 0 0;
		font-size: var(--text-small);
	}

	/* Days and threads: four across at full width, fewer as the column narrows. */
	.meet-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
		gap: 24px;
		margin-top: 16px;
	}

	/* A card is something you can act on: a day you can open, a thread you can
	   start. It is the app's Card, inside the link or the article that names
	   it, and it fills that wrapper's height so a row of cards lines up. */
	.meet-item {
		display: flex;
		flex-direction: column;
		animation: meet-rise 0.5s var(--ease-premium) backwards;
		animation-delay: calc(0.3s + var(--part, 0) * 0.15s + var(--i) * 0.05s);
	}
	.meet-item > :global(.meet-card) {
		display: flex;
		flex-direction: column;
		flex: 1 0 auto;
		box-sizing: border-box;
		color: var(--color-foreground);
	}
	.meet-card-title {
		display: block;
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		font-weight: 400;
		line-height: 24px;
		text-wrap: pretty;
	}
	.meet-card-line {
		display: block;
		margin: 4px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
		text-wrap: pretty;
	}

	/* A day is one link, so the whole card is pressable. */
	a.meet-day {
		color: inherit;
		text-decoration: none;
		cursor: pointer;
		transition: transform 0.18s var(--ease-premium);
	}
	a.meet-day > :global(.meet-card) {
		transition: border-color 0.2s var(--ease-premium);
	}
	a.meet-day:hover > :global(.meet-card) {
		border-color: var(--color-border-strong);
		transition-duration: 0.08s;
	}
	a.meet-day:active {
		transform: scale(0.992);
		transition-duration: 0.06s;
	}
	/* A day with no page to open is the server's words, unframed. */
	.meet-day-plain {
		padding: 16px 0;
		animation: meet-rise 0.5s var(--ease-premium) backwards;
		animation-delay: calc(0.3s + var(--part, 0) * 0.15s + var(--i) * 0.05s);
	}
	.meet-day-date {
		display: block;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}
	.meet-day-title {
		margin-top: 4px;
	}

	/* Findings: the server's words on the paper, unframed, two across. */
	.meet-findings {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(320px, 1fr));
		gap: 32px 48px;
		margin-top: 16px;
	}
	.meet-finding {
		display: flex;
		flex-direction: column;
		animation: meet-rise 0.5s var(--ease-premium) backwards;
		animation-delay: calc(0.3s + var(--part, 0) * 0.15s + var(--i) * 0.06s);
	}
	.meet-finding-sentence {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		line-height: 28px;
		text-wrap: balance;
	}
	.meet-bars {
		display: flex;
		flex-direction: column;
		gap: 8px;
		margin-top: 16px;
	}
	.meet-bar-row {
		display: flex;
		justify-content: space-between;
		align-items: baseline;
		gap: 16px;
	}
	.meet-bar-label {
		font-size: var(--text-small);
		line-height: 24px;
		color: var(--color-foreground-muted);
	}
	.meet-bar-value {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
		font-variant-numeric: lining-nums tabular-nums;
	}
	/* A bar is its share of the longest one, drawn in ink. It grows from the
	   left once the finding is in. */
	.meet-bar {
		height: 12px;
		margin-top: 4px;
		border-radius: var(--radius-xs);
		background: var(--color-foreground);
		transform-origin: left;
		animation: meet-band 0.6s var(--ease-premium) backwards;
		animation-delay: calc(0.6s + var(--part, 0) * 0.15s + var(--i) * 0.06s + var(--b) * 0.08s);
	}
	.meet-method {
		margin: 12px 0 0;
		font-size: var(--text-caption);
		line-height: 16px;
	}

	/* A suggested thread: what it rests on under a hairline, then the choice. */
	.meet-evidence {
		display: flex;
		flex-direction: column;
		gap: 8px;
		margin: 12px 0 0;
		padding: 12px 0 0;
		border-top: 1px solid var(--color-border-subtle);
		list-style: none;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.meet-ev {
		color: var(--color-foreground-muted);
		text-decoration: underline;
		text-decoration-color: var(--color-border);
		text-decoration-thickness: 1px;
		text-underline-offset: 3px;
		transition:
			color 0.18s var(--ease-premium),
			text-decoration-color 0.18s var(--ease-premium);
	}
	.meet-ev:hover {
		color: var(--color-primary);
		text-decoration-color: currentColor;
	}
	.meet-foot {
		display: flex;
		align-items: center;
		gap: 8px;
		min-height: var(--control-h);
		margin-top: auto;
		padding-top: 16px;
	}
	.meet-said {
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		animation: meet-rise 0.4s var(--ease-premium) backwards;
	}
	.meet-said-aside {
		color: var(--color-foreground-subtle);
	}
	.meet-error {
		margin: 8px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-error);
	}

	/* Sensitive threads: a closed disclosure beside the column of cards it
	   opens, so nothing of them is on the page until it is opened. */
	/* Four columns, as the cards above: the disclosure stands over the first
	   one, the cards it opens take the other three. */
	.meet-sensitive {
		display: grid;
		grid-template-columns: repeat(4, minmax(0, 1fr));
		gap: 16px 24px;
		align-items: start;
	}
	.meet-sensitive-list {
		grid-column: span 3;
	}
	.meet-disc {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0;
		padding: 0;
		border: 0;
		background: none;
		color: var(--color-foreground);
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		line-height: 28px;
		text-align: left;
		cursor: pointer;
	}
	.meet-chev {
		flex: none;
		color: var(--color-foreground-subtle);
		transition:
			transform 0.2s var(--ease-premium),
			color 0.18s var(--ease-premium);
	}
	.meet-disc:hover .meet-chev {
		color: var(--color-foreground);
	}
	.meet-disc[aria-expanded="true"] .meet-chev {
		transform: rotate(90deg);
	}
	.meet-sensitive-note {
		margin-top: 8px;
		font-size: var(--text-small);
		animation: meet-rise 0.4s var(--ease-premium) 0.05s backwards;
	}
	.meet-sensitive-list {
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.meet-sensitive-list:empty {
		display: none;
	}
	/* Opened by the person, so they rise at once. */
	.meet-opened {
		animation-delay: calc(var(--i) * 0.05s);
	}
	.meet-item > :global(.meet-wide) {
		padding: 16px 20px;
	}
	.meet-item > :global(.meet-wide.has-evidence) {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 16px 24px;
	}
	.meet-wide-main {
		display: flex;
		flex-direction: column;
	}
	:global(.meet-wide) .meet-evidence {
		margin: 0;
		padding: 0 0 0 20px;
		border-top: 0;
		border-left: 1px solid var(--color-border-subtle);
	}

	/* A phone, or a narrow column: one card or finding under another, and
	   the sensitive threads' cards under their disclosure. */
	@container (max-width: 640px) {
		.meet-findings {
			grid-template-columns: 1fr;
		}
		.meet-sensitive,
		.meet-item > :global(.meet-wide.has-evidence) {
			grid-template-columns: 1fr;
		}
		.meet-sensitive-list {
			grid-column: auto;
		}
		:global(.meet-wide) .meet-evidence {
			padding: 12px 0 0;
			border-left: 0;
			border-top: 1px solid var(--color-border-subtle);
		}
	}

	/* Touch: the disclosure and the evidence links reach 44px. */
	@media (pointer: coarse) {
		.meet-disc,
		.meet-ev {
			display: inline-flex;
			align-items: center;
			min-height: 44px;
		}
	}

	@keyframes meet-rise {
		from {
			opacity: 0;
			transform: translateY(8px);
		}
		to {
			opacity: 1;
			transform: translateY(0);
		}
	}
	@keyframes meet-band {
		from {
			transform: scaleX(0);
		}
		to {
			transform: scaleX(1);
		}
	}
	/* Everything arrives in place, and the bars stand at their full width. */
	@media (prefers-reduced-motion: reduce) {
		.meet-item,
		.meet-day-plain,
		.meet-finding,
		.meet-bar,
		.meet-said,
		.meet-sensitive-note {
			animation: none;
		}
		a.meet-day,
		a.meet-day > :global(.meet-card),
		.meet-ev,
		.meet-chev {
			transition: none;
		}
	}
</style>
