<!--
	MentionList: the list every `@` draws. The page's `@` menu (MentionMenu)
	floats it at the caret, the chat composer shows it in the tray above the
	field, and RefPicker puts it under its own search box.

	It searches for `query` itself (lib/mentions/search.ts) and sorts what it
	finds into groups that share one budget of rows (lib/mentions/menu.ts).
	Rows show on the same frame a key is typed, from an answer already kept
	for the query or for a shorter query it extends, and refine when your
	server answers. The rows never empty between keys.

	The highlight is one shape that slides between rows. When it rests on a
	row, a card beside the list shows what your server knows about the thing
	(lib/mentions/peek.ts), where the window has room for it. The mouse moves
	the highlight only when it moves, so rows sliding under a still pointer
	while you type do not take it.

	The host owns the keys and calls `move` and `pick`. The list holds no
	focus of its own, so a page or a composer keeps the caret.

	Uses: GET /api/pages/search/refs (searchRefs), and for the card the
	person gloss, the page, the day and the sky day.
-->
<script lang="ts">
	import Icon from "$lib/components/Icon.svelte";
	import PersonPicture from "$lib/components/wiki/PersonPicture.svelte";
	import { onMount, tick } from "svelte";
	import type { RefSearchResult } from "$lib/api/client";
	import { buildMenu, matchName, type MentionGroup, type MentionRow } from "$lib/mentions/menu";
	import { cachedPeek, loadPeek, type Peek } from "$lib/mentions/peek";
	import { instantRefs, searchRefsCached } from "$lib/mentions/search";

	interface Props {
		/** What was typed: after the `@`, or into the picker's box. */
		query: string;
		/** The listbox's id; each row's is `{id}-option-{index}`. */
		id: string;
		/** The listbox's name for a screen reader. */
		label: string;
		/** Only these entity types, asked of the server. */
		kinds?: string[];
		/** Keep only the results this returns true for. */
		keep?: (result: RefSearchResult) => boolean;
		/** Routes the page already mentions: they come first in their group. */
		inPage?: Set<string>;
		/** The page being written, left out of the list. */
		self?: string;
		/** Whether the days the query names are offered. */
		dates?: boolean;
		/** Whether a query that spells a web address is offered as a link. */
		link?: boolean;
		/** Every row of every group, for a list that scrolls, in place of the shared budget. */
		all?: boolean;
		/** A group that always comes first, such as the chat's moments from today. */
		lead?: MentionGroup | null;
		/** Whether the card beside the highlighted row may show. */
		peeks?: boolean;
		/** A list that picks several: whether a row is among those picked. */
		checked?: (row: MentionRow) => boolean;
		/** The tallest the list grows before it scrolls, as a CSS length. None: it grows with its rows. */
		maxHeight?: string;
		onPick: (row: MentionRow) => void;
		/** The highlighted row (none while a pick blinks) and its element's id, for the field that keeps the focus. */
		onHighlight?: (row: MentionRow | undefined, optionId: string | null) => void;
	}

	let {
		query,
		id,
		label,
		kinds,
		keep,
		inPage,
		self,
		dates = true,
		link = true,
		all = false,
		lead = null,
		peeks = true,
		checked,
		maxHeight,
		onPick,
		onHighlight,
	}: Props = $props();

	/** How long typing pauses before the server is asked, when rows are already showing. */
	const TYPING_PAUSE_MS = 120;
	/** How long the highlight rests on a row before the first card shows. */
	const PEEK_FIRST_MS = 450;
	/** After that, how long it rests before the next card loads: arrowing past rows fetches nothing. */
	const PEEK_DWELL_MS = 150;
	/** A card's width, and the room it needs beside the list. */
	const PEEK_WIDTH = 280;
	const PEEK_GAP = 12;

	const optionId = (i: number) => `${id}-option-${i}`;

	// Raw: the answers are shared with the search cache and never changed here.
	let results = $state.raw<RefSearchResult[]>([]);
	let loading = $state(true);
	let failed = $state(false);
	/** The highlighted row, by key and the query it was chosen under. A new query starts at the top. */
	let held = $state<{ key: string; query: string } | null>(null);
	/** What moved the highlight last: the ↵ rides in it only after the keyboard did. */
	let via = $state<"key" | "mouse">("key");
	/** A row was picked: it blinks once, as a Mac menu blinks the item chosen. */
	let blinking = $state(false);
	/** True for the first moments after opening: the rows come in, quickly. */
	let fresh = $state(true);

	let rootEl: HTMLDivElement | null = $state(null);
	let clipEl: HTMLDivElement | null = $state(null);
	let listEl: HTMLDivElement | null = $state(null);
	let listHeight = $state(0);
	let clipHeight = $state(0);
	let scrollTop = $state(0);
	/** The list's height is measured once before it animates, so it does not grow from nothing. */
	let measured = $state(false);
	let capsule = $state({ y: 0, h: 36 });

	const shown = $derived(keep ? results.filter(keep) : results);
	const groups = $derived(buildMenu(shown, query, { inPage, self, dates, link, all, lead }));
	const rows = $derived(groups.flatMap((g) => g.rows));
	const selected = $derived.by(() => {
		if (!held || held.query !== query) return 0;
		const key = held.key;
		const at = rows.findIndex((r) => r.key === key);
		return at >= 0 ? at : 0;
	});
	const current = $derived(rows[selected]);

	// What is kept shows at once. The server is asked after a short pause
	// while kept rows are showing, and at once when none are. An abort keeps
	// a slow answer to an older query from replacing a newer one.
	let first = true;
	$effect(() => {
		const q = query;
		const k = kinds;
		const instant = instantRefs(q, { kinds: k });
		// An empty narrowing keeps the old rows until the server answers, so the list does not flash empty.
		if (instant && (instant.fresh || instant.results.length)) {
			results = instant.results;
			failed = false;
		}
		const wait = first || !instant ? 0 : TYPING_PAUSE_MS;
		first = false;
		if (instant?.fresh) {
			loading = false;
			return;
		}
		loading = true;
		const ctrl = new AbortController();
		const timer = setTimeout(async () => {
			try {
				results = await searchRefsCached(q, { kinds: k, signal: ctrl.signal });
				failed = false;
			} catch (e) {
				if (ctrl.signal.aborted) return;
				console.error("MentionList search failed:", e);
				// Kept rows still help when the server does not answer.
				if (!instant?.results.length) {
					results = [];
					failed = true;
				}
			}
			loading = false;
		}, wait);
		return () => {
			clearTimeout(timer);
			ctrl.abort();
		};
	});

	// The highlight sits under the selected row, wherever the layout put it.
	$effect(() => {
		rows;
		listHeight;
		const el = listEl?.querySelector<HTMLElement>(`#${CSS.escape(optionId(selected))}`);
		if (el && listEl) capsule = { y: topIn(el, listEl), h: el.offsetHeight };
	});

	/** How far `el` sits below the top of `list`: a row's offset is from its group, the group's from the list. */
	function topIn(el: HTMLElement, list: HTMLElement): number {
		let y = 0;
		for (let at: HTMLElement | null = el; at && at !== list; at = at.offsetParent as HTMLElement | null) y += at.offsetTop;
		return y;
	}

	$effect(() => {
		if (listHeight > 0 && !measured) requestAnimationFrame(() => (measured = true));
	});

	$effect(() => {
		onHighlight?.(blinking ? undefined : current, rows.length ? optionId(selected) : null);
	});

	// ── The card ─────────────────────────────────────────────────────────
	/** Whether a card has shown since the list opened: after that it follows the highlight after a short rest. */
	let warmed = false;
	let peek = $state<{ key: string; data: Peek } | null>(null);
	let peekHeight = $state(0);
	/** Which side of the list the card goes, or none when neither has room. */
	let peekSide = $state<"right" | "left" | null>("right");

	$effect(() => {
		const row = current;
		if (!peeks || !row || blinking) {
			peek = null;
			return;
		}
		const known = cachedPeek(row);
		if (warmed && known !== undefined) {
			peek = known ? { key: row.key, data: known } : null;
			return;
		}
		// Each move cancels the last wait, so a row passed over is never fetched.
		let live = true;
		const timer = setTimeout(
			() => {
				loadPeek(row).then((data) => {
					if (!live) return;
					peek = data ? { key: row.key, data } : null;
					if (data) warmed = true;
				});
			},
			warmed ? PEEK_DWELL_MS : PEEK_FIRST_MS,
		);
		return () => {
			live = false;
			clearTimeout(timer);
		};
	});

	// The card goes to the right of the list, or to its left when the right has no room.
	$effect(() => {
		if (!peek || !rootEl) return;
		const r = rootEl.getBoundingClientRect();
		const room = PEEK_GAP + PEEK_WIDTH + 8;
		peekSide = r.right + room <= window.innerWidth ? "right" : r.left - room >= 0 ? "left" : null;
	});

	const peekShown = $derived(
		peek && peekSide && current && peek.key === current.key ? { row: current, data: peek.data } : null,
	);
	/** Beside the highlighted row, kept inside the list's visible height where it fits. */
	const peekY = $derived(Math.max(0, Math.min(capsule.y - scrollTop - 4, clipHeight - peekHeight)));

	// ── What the host calls ──────────────────────────────────────────────
	function select(i: number, how: "key" | "mouse") {
		const row = rows[i];
		if (!row) return;
		via = how;
		held = { key: row.key, query };
	}

	/** Move the highlight by `by` rows, wrapping at the ends. */
	export function move(by: number) {
		if (!rows.length || blinking) return;
		select((selected + by + rows.length) % rows.length, "key");
		// A list that scrolls keeps the highlighted row in view.
		if (maxHeight) {
			void tick().then(() =>
				listEl?.querySelector(`#${CSS.escape(optionId(selected))}`)?.scrollIntoView({ block: "nearest" }),
			);
		}
	}

	/** Pick the highlighted row; false when there is none. */
	export function pick(): boolean {
		if (!current) return false;
		choose(current);
		return true;
	}

	/** How many rows the list shows. */
	export function count(): number {
		return rows.length;
	}

	function choose(row: MentionRow) {
		if (blinking) return;
		if (!checked) {
			blinking = true;
			setTimeout(() => (blinking = false), 150);
		}
		onPick(row);
	}

	function hover(i: number) {
		if (blinking || (selected === i && via === "mouse")) return;
		select(i, "mouse");
	}

	onMount(() => {
		const settle = setTimeout(() => (fresh = false), 300);
		return () => clearTimeout(settle);
	});

	function partsOf(row: MentionRow) {
		return matchName(row.name, query)?.parts ?? [{ text: row.name, hit: false }];
	}
</script>

<div bind:this={rootEl} class="mention-list" style:--list-max={maxHeight}>
	<div
		bind:this={clipEl}
		class="list-clip"
		class:measured
		class:scrolls={!!maxHeight}
		style:height="{listHeight}px"
		bind:clientHeight={clipHeight}
		onscroll={() => (scrollTop = clipEl?.scrollTop ?? 0)}
	>
		<div
			bind:this={listEl}
			bind:offsetHeight={listHeight}
			class="list"
			{id}
			role="listbox"
			aria-label={label}
			aria-multiselectable={checked ? true : undefined}
		>
			{#if rows.length}
				<div class="capsule" class:blink={blinking} style:transform="translateY({capsule.y}px)" style:height="{capsule.h}px" aria-hidden="true">
					<span class="return" class:shown={via === "key" && !checked}><Icon icon="mynaui:corner-down-left" width="14" /></span>
				</div>
			{/if}
			{#each groups as group (group.id)}
				<div class="group" role="group" aria-labelledby="{id}-{group.id}">
					<p class="group-name" id="{id}-{group.id}">{group.label}</p>
					{#each group.rows as row (row.key)}
						{@const i = rows.indexOf(row)}
						{@const ticked = checked?.(row) ?? false}
						<button
							type="button"
							class="row"
							class:fresh
							style:animation-delay="{Math.min(i * 12, 48)}ms"
							id={optionId(i)}
							role="option"
							aria-selected={checked ? ticked : i === selected}
							onmousemove={() => hover(i)}
							onfocus={() => select(i, "key")}
							onclick={() => choose(row)}
						>
							{#if row.kind === "person"}
								<PersonPicture name={row.name} picture={row.picture} size={24} />
							{:else if row.kind === "date"}
								<span class="day-tile" class:today={row.isToday} aria-hidden="true"><span class="day-strip"></span><span class="day-number">{row.day}</span></span>
							{:else}
								<span class="tile" aria-hidden="true"><Icon icon={row.icon} width="14" /></span>
							{/if}
							<span class="row-text">
								<span class="row-name"
									>{#each partsOf(row) as part, p (p)}{#if part.hit}<mark class="hit">{part.text}</mark>{:else}{part.text}{/if}{/each}</span
								>
								{#if row.detail}<span class="row-detail">{row.detail}</span>{/if}
							</span>
							{#if ticked}
								<span class="tick" aria-hidden="true"><Icon icon="mynaui:check" width="14" /></span>
							{/if}
						</button>
					{/each}
				</div>
			{/each}
		</div>
	</div>

	{#if !rows.length && !loading}
		<p class="empty" role="status">
			{#if failed}
				Search didn't respond. Check that your server is reachable, then type again.
			{:else if query.trim()}
				Nothing matches "{query.trim()}".
			{:else}
				Nothing here yet.
			{/if}
		</p>
	{/if}

	{#if peekShown}
		<div class="peek" class:left={peekSide === "left"} style:translate="0 {peekY}px" bind:offsetHeight={peekHeight} aria-hidden="true">
			<div class="peek-head">
				{#if peekShown.row.kind === "person"}
					<PersonPicture name={peekShown.row.name} picture={peekShown.row.picture} size={32} />
				{:else if peekShown.row.kind === "date"}
					<span class="day-tile large" class:today={peekShown.row.isToday}><span class="day-strip"></span><span class="day-number">{peekShown.row.day}</span></span>
				{:else}
					<span class="tile large"><Icon icon={peekShown.row.icon} width="16" /></span>
				{/if}
				<span class="peek-titles">
					<span class="peek-name">{peekShown.row.label}</span>
					{#if peekShown.row.detail && peekShown.row.kind !== "date"}<span class="peek-detail">{peekShown.row.detail}</span>{/if}
				</span>
			</div>
			{#if peekShown.data.text}
				<p class="peek-text">{peekShown.data.text}</p>
			{/if}
			{#if peekShown.data.spans?.length}
				<div class="hours">
					<div class="hours-track">
						{#each peekShown.data.spans as span, s (s)}
							<span
								class="hours-span {span.tone}"
								class:planned={span.planned}
								style:left="{(span.from / 24) * 100}%"
								style:width="{(Math.max(span.to - span.from, 0.15) / 24) * 100}%"
							></span>
						{/each}
						{#if peekShown.data.nowHour != null}
							<span class="hours-now" style:left="{(peekShown.data.nowHour / 24) * 100}%"></span>
						{/if}
					</div>
					<div class="hours-labels"><span>12 am</span><span>6 am</span><span>Noon</span><span>6 pm</span></div>
				</div>
			{/if}
			{#each peekShown.data.facts as fact (fact)}
				<p class="peek-fact">{fact}</p>
			{/each}
		</div>
	{/if}
</div>

<style>
	.mention-list {
		position: relative;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground);
	}

	.list-clip {
		overflow: hidden;
	}

	/* A list with a ceiling scrolls inside it. */
	.list-clip.scrolls {
		max-height: var(--list-max);
		overflow-y: auto;
		overscroll-behavior: contain;
	}

	/* The list's height follows its rows as the query narrows them. */
	.list-clip.measured {
		transition: height 160ms var(--ease-premium, ease-out);
	}

	.list {
		position: relative;
	}

	/* The highlight: one shape that slides to the row it is on. */
	.capsule {
		position: absolute;
		left: 0;
		right: 0;
		top: 0;
		border-radius: var(--radius-md);
		background: var(--active-bg);
		transition:
			transform 140ms var(--ease-premium, ease-out),
			height 140ms var(--ease-premium, ease-out);
	}

	/* Off, on: once, quickly. */
	.capsule.blink {
		animation: blink 150ms linear both;
	}

	@keyframes blink {
		0%,
		32% {
			opacity: 1;
		}
		33%,
		65% {
			opacity: 0;
		}
		66%,
		100% {
			opacity: 1;
		}
	}

	.return {
		position: absolute;
		top: 50%;
		right: 12px;
		display: flex;
		color: var(--color-foreground-subtle);
		opacity: 0;
		transform: translateY(-50%);
		transition: opacity 120ms ease;
	}

	.return.shown {
		opacity: 1;
	}

	.group {
		position: relative;
		padding-bottom: 4px;
	}

	.group-name {
		margin: 0;
		padding: 8px 8px 4px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}

	.row {
		position: relative;
		display: flex;
		align-items: center;
		gap: 12px;
		width: 100%;
		min-height: 36px;
		box-sizing: border-box;
		padding: 0 32px 0 8px;
		border: none;
		border-radius: var(--radius-md);
		background: transparent;
		font: inherit;
		color: inherit;
		text-align: left;
		cursor: pointer;
	}

	.row:focus-visible {
		outline: none;
	}

	/* A thumb's 44pt, inside the row (design.md, "Primitives"). */
	@media (pointer: coarse) {
		.row {
			min-height: 44px;
		}
	}

	/* The rows settle in as the list opens: short enough to read at once. */
	.row.fresh {
		animation: row-in 140ms var(--ease-premium, ease-out) both;
	}

	@keyframes row-in {
		from {
			opacity: 0;
			transform: translateY(2px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}

	.tile,
	.day-tile {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex-shrink: 0;
		width: 24px;
		height: 24px;
		box-sizing: border-box;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-sm);
		background: var(--color-surface);
		color: var(--color-foreground-muted);
	}

	.tile.large,
	.day-tile.large {
		width: 32px;
		height: 32px;
		border-radius: var(--radius-md);
	}

	/* A day is a calendar leaf: its day of the month under a strip, today's in the accent. */
	.day-tile {
		flex-direction: column;
		justify-content: flex-start;
		overflow: hidden;
	}

	.day-strip {
		flex-shrink: 0;
		align-self: stretch;
		height: 5px;
		background: var(--color-border-strong, var(--color-border));
	}

	.day-tile.today .day-strip {
		background: var(--color-primary);
	}

	.day-tile.large .day-strip {
		height: 7px;
	}

	.day-number {
		flex: 1;
		display: flex;
		align-items: center;
		font-size: 11px;
		line-height: 1;
		color: var(--color-foreground);
		font-variant-numeric: tabular-nums;
	}

	.day-tile.large .day-number {
		font-size: var(--text-small);
	}

	.row-text {
		display: flex;
		align-items: baseline;
		gap: 8px;
		flex: 1;
		min-width: 0;
	}

	.row-name {
		flex-shrink: 0;
		max-width: 64%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.row-detail {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-small);
		color: var(--color-foreground-subtle);
	}

	/* A row among those picked, in a list that picks several. */
	.tick {
		position: absolute;
		top: 50%;
		right: 12px;
		display: flex;
		color: var(--color-primary);
		transform: translateY(-50%);
	}

	/* The letters the query matched, drawn with the page's highlighter. */
	.hit {
		color: inherit;
		background-color: transparent;
		background-image: linear-gradient(var(--color-highlight), var(--color-highlight));
		background-repeat: no-repeat;
		background-size: 100% 100%;
		border-radius: var(--radius-xs);
		animation: sweep 160ms var(--ease-premium, ease-out) both;
	}

	@keyframes sweep {
		from {
			background-size: 0% 100%;
		}
		to {
			background-size: 100% 100%;
		}
	}

	.empty {
		margin: 0;
		padding: 12px 8px;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}

	/* ── The card ──────────────────────────────────────────────────────── */
	.peek {
		position: absolute;
		top: 0;
		left: calc(100% + 12px);
		width: 280px;
		box-sizing: border-box;
		padding: 12px 16px 16px;
		background: var(--color-surface);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		box-shadow: var(--shadow-float);
		pointer-events: none;
		animation: peek-in 160ms var(--ease-premium, ease-out) both;
		transition: translate 140ms var(--ease-premium, ease-out);
	}

	.peek.left {
		left: auto;
		right: calc(100% + 12px);
		animation-name: peek-in-left;
	}

	@keyframes peek-in {
		from {
			opacity: 0;
			transform: translateX(-6px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}

	@keyframes peek-in-left {
		from {
			opacity: 0;
			transform: translateX(6px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}

	.peek-head {
		display: flex;
		align-items: center;
		gap: 12px;
	}

	.peek-titles {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}

	.peek-name,
	.peek-detail {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.peek-detail {
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}

	/* The record's own words read in the article's face. */
	.peek-text {
		margin: 12px 0 0;
		font-family: var(--md-article-family);
		font-size: var(--md-article-size);
		line-height: 1.45;
		color: var(--color-foreground);
	}

	.peek-fact {
		margin: 8px 0 0;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}

	.peek-fact + .peek-fact {
		margin-top: 0;
	}

	.hours {
		margin-top: 16px;
	}

	.hours-track {
		position: relative;
		height: 6px;
		border-radius: var(--radius-full);
		background: var(--fill-bg);
	}

	.hours-span {
		position: absolute;
		top: 0;
		bottom: 0;
		border-radius: var(--radius-full);
	}

	.hours-span.sleep {
		background: color-mix(in srgb, var(--color-foreground) 16%, transparent);
	}

	.hours-span.stay {
		background: color-mix(in srgb, var(--color-foreground) 32%, transparent);
	}

	.hours-span.move {
		background: color-mix(in srgb, var(--color-foreground) 56%, transparent);
	}

	.hours-span.plan {
		background: var(--color-primary);
	}

	.hours-span.planned {
		opacity: 0.45;
	}

	.hours-now {
		position: absolute;
		top: -3px;
		bottom: -3px;
		width: 2px;
		margin-left: -1px;
		border-radius: var(--radius-full);
		background: var(--color-foreground);
	}

	.hours-labels {
		position: relative;
		height: 16px;
		margin-top: 4px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}

	.hours-labels span {
		position: absolute;
	}

	.hours-labels span:nth-child(2) {
		left: 25%;
		transform: translateX(-50%);
	}

	.hours-labels span:nth-child(3) {
		left: 50%;
		transform: translateX(-50%);
	}

	.hours-labels span:nth-child(4) {
		left: 75%;
		transform: translateX(-50%);
	}

	@media (prefers-reduced-motion: reduce) {
		.list-clip.measured,
		.capsule,
		.return,
		.peek {
			transition: none;
		}

		.capsule.blink,
		.row.fresh,
		.hit,
		.peek {
			animation: none;
		}
	}
</style>
