<!--
	MentionMenu: the `@` menu in a page.

	The page keeps the focus: what is typed after the `@` is the query, read
	by the editor's trigger plugin and handed in here, and the arrows, Enter,
	Tab and Escape are caught before the editor sees them (as SlashMenu
	does). Rows come from the ref search, grouped and given one budget of
	rows between them (lib/mentions/menu.ts), with the days the query names
	at the end.

	The highlight is one shape that slides between rows. When it rests on a
	row, a card beside it shows what your server knows about the thing
	(lib/mentions/peek.ts). The rest of the highlighted name is drawn faintly
	after the caret (`onHint`), and Tab or Enter writes it. A pick goes into
	the page at once, and the row blinks once as the menu fades out, so a
	key typed right after Enter is never held back. The mouse moves the highlight only
	when it moves, so rows sliding under a still pointer while you type do
	not take it.

	Uses: GET /api/pages/search/refs (searchRefs), and for the card the
	person gloss, the page, the day and the sky day.
-->
<script lang="ts">
	import Icon from "$lib/components/Icon.svelte";
	import PersonPicture from "$lib/components/wiki/PersonPicture.svelte";
	import { onMount } from "svelte";
	import { FloatingContent, useClickOutside, type VirtualAnchor } from "$lib/floating";
	import { focusOwner, pointFocusAt } from "$lib/components/contextMenu/activeDescendant";
	import { menuKey } from "$lib/components/menuCommand";
	import { inComposition } from "$lib/utils/ime";
	import { searchRefs, type RefSearchResult } from "$lib/api/client";
	import { buildMenu, completionFor, matchName, type MentionRow } from "$lib/mentions/menu";
	import { loadPeek, type Peek } from "$lib/mentions/peek";

	interface Props {
		/** What is typed after the `@`. */
		query: string;
		/** Where the `@` is on screen: its left edge and the bottom of its line. */
		position: { x: number; y: number };
		/** Routes the page already mentions: they come first in their group. */
		inPage?: Set<string>;
		/** The page being written, left out of the menu. */
		self?: string;
		/** Whether the card beside the highlighted row may show: not with the veil on, or on a narrow screen. */
		peeks?: boolean;
		onSelect: (row: MentionRow) => void;
		onClose: () => void;
		/** The rest of the highlighted name, for the page to draw after the caret; empty for none. */
		onHint?: (text: string) => void;
	}

	let { query, position, inPage, self, peeks = true, onSelect, onClose, onHint }: Props = $props();

	/** The panel's padding plus a row's: the glyphs line up under the `@`. */
	const GLYPH_INSET = 12;
	/** How long the highlight rests on a row before its card shows. */
	const PEEK_DWELL_MS = 450;

	const uid = $props.id();
	const LIST_ID = `${uid}-mentions`;
	const optionId = (i: number) => `${uid}-option-${i}`;

	let results = $state<RefSearchResult[]>([]);
	let loading = $state(true);
	let failed = $state(false);
	let selected = $state(0);
	/** What moved the highlight last: the ↵ rides in it only after the keyboard did. */
	let via = $state<"key" | "mouse">("key");
	/** A row was picked: it blinks once, as a Mac menu blinks the item chosen, while the menu fades out. */
	let blinking = $state(false);
	/** True for the first moments after opening: the rows come in one after another. */
	let fresh = $state(true);

	let menuEl: HTMLDivElement | null = $state(null);
	let listEl: HTMLDivElement | null = $state(null);
	let listHeight = $state(0);
	/** The list's height is measured once before it animates, so it does not grow from nothing. */
	let measured = $state(false);
	let capsule = $state({ y: 0, h: 36 });

	const anchor = $derived<VirtualAnchor>({ x: position.x - GLYPH_INSET, y: position.y, width: 0, height: 0 });

	const groups = $derived(buildMenu(results, query, { inPage, self }));
	const rows = $derived(groups.flatMap((g) => g.rows));
	const current = $derived(rows[selected]);

	useClickOutside(
		() => [menuEl],
		() => onClose(),
		() => true,
	);

	// A short pause, so each keystroke does not send its own search, and an
	// abort, so a slow answer to an older query cannot replace a newer one.
	// The first search goes at once. The old rows stay while the next answer
	// is on its way, so the menu does not empty between keys.
	let first = true;
	$effect(() => {
		const q = query;
		const ctrl = new AbortController();
		loading = true;
		const timer = setTimeout(
			async () => {
				try {
					const data = await searchRefs(q, { limit: 30, signal: ctrl.signal });
					results = data.results;
					failed = false;
				} catch (e) {
					if (ctrl.signal.aborted) return;
					console.error("MentionMenu search failed:", e);
					results = [];
					failed = true;
				}
				loading = false;
			},
			first ? 0 : 120,
		);
		first = false;
		return () => {
			clearTimeout(timer);
			ctrl.abort();
		};
	});

	// New rows start at the top.
	$effect(() => {
		rows;
		selected = 0;
	});

	// The highlight sits under the selected row, wherever the layout put it.
	$effect(() => {
		rows;
		listHeight;
		const el = listEl?.querySelector<HTMLElement>(`#${CSS.escape(optionId(selected))}`);
		if (el) capsule = { y: el.offsetTop, h: el.offsetHeight };
	});

	$effect(() => {
		if (listHeight > 0 && !measured) requestAnimationFrame(() => (measured = true));
	});

	$effect(() => {
		onHint?.(blinking ? "" : completionFor(current, query));
	});

	// ── The card ─────────────────────────────────────────────────────────
	/** Whether a card has shown since the menu opened: after that it follows the highlight at once. */
	let warmed = false;
	let peek = $state<{ key: string; data: Peek } | null>(null);
	let peekHeight = $state(0);
	let peekLeft = $state(false);

	$effect(() => {
		const row = current;
		if (!peeks || !row) {
			peek = null;
			return;
		}
		let live = true;
		const timer = setTimeout(
			() => {
				loadPeek(row).then((data) => {
					if (!live) return;
					peek = data ? { key: row.key, data } : null;
					if (data) warmed = true;
				});
			},
			warmed ? 0 : PEEK_DWELL_MS,
		);
		return () => {
			live = false;
			clearTimeout(timer);
		};
	});

	// The card goes to the right of the menu, or to its left when the right has no room.
	$effect(() => {
		if (!peek || !menuEl) return;
		const r = menuEl.getBoundingClientRect();
		peekLeft = r.right + 8 + 280 > window.innerWidth - 8 && r.left - 8 - 280 > 8;
	});

	const peekShown = $derived(peek && current && peek.key === current.key ? { row: current, data: peek.data } : null);
	/** Beside the highlighted row, kept inside the list's height where it fits. */
	const peekY = $derived(Math.max(0, Math.min(capsule.y - 4, listHeight - peekHeight)));

	// ── Keys ─────────────────────────────────────────────────────────────
	function move(by: number) {
		if (!rows.length) return;
		via = "key";
		selected = (selected + by + rows.length) % rows.length;
	}

	/**
	 * The menu has handed back a pick or closed. It may still be on screen
	 * while it fades out, and from then on it leaves the keys to the page.
	 */
	let done = false;

	function pick(row: MentionRow | undefined) {
		if (!row || done) return;
		done = true;
		blinking = true;
		onSelect(row);
	}

	function hover(i: number) {
		if (done || (selected === i && via === "mouse")) return;
		via = "mouse";
		selected = i;
	}

	function onKeydown(e: KeyboardEvent) {
		if (done || inComposition(e)) return;
		const action = menuKey(e.key, rows.length);
		if (!action) return;
		e.preventDefault();
		e.stopPropagation();
		if (action === "close") {
			done = true;
			onClose();
		}
		else if (action === "next") move(1);
		else if (action === "previous") move(-1);
		else pick(current);
	}

	// The editor keeps the focus: it points at the list and at the row the
	// arrows reach, so a screen reader reads it.
	const owner = focusOwner();
	const pointed = owner ? pointFocusAt(owner, LIST_ID) : null;
	$effect(() => {
		pointed?.highlight(rows.length ? optionId(selected) : null);
	});

	onMount(() => {
		document.addEventListener("keydown", onKeydown, true);
		const settle = setTimeout(() => (fresh = false), 600);
		return () => {
			document.removeEventListener("keydown", onKeydown, true);
			clearTimeout(settle);
			pointed?.release();
		};
	});

	function partsOf(row: MentionRow) {
		return matchName(row.name, query)?.parts ?? [{ text: row.name, hit: false }];
	}
</script>

<FloatingContent {anchor} options={{ placement: "bottom-start", offset: 8, flip: true, shift: true, padding: 8 }} class="mention-menu-container">
	<!-- A press inside the menu would otherwise take the focus from the page. -->
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div bind:this={menuEl} class="mention-menu" onmousedown={(e) => e.preventDefault()}>
		<div class="list-clip" class:measured style:height="{listHeight}px">
			<div bind:this={listEl} bind:offsetHeight={listHeight} class="list" id={LIST_ID} role="listbox" aria-label="Mention">
				{#if rows.length}
					<div class="capsule" class:blink={blinking} style:transform="translateY({capsule.y}px)" style:height="{capsule.h}px" aria-hidden="true">
						<span class="return" class:shown={via === "key"}><Icon icon="mynaui:corner-down-left" width="14" /></span>
					</div>
				{/if}
				{#each groups as group (group.id)}
					<div class="group" role="group" aria-labelledby="{uid}-{group.id}">
						<p class="group-name" id="{uid}-{group.id}">{group.label}</p>
						{#each group.rows as row (row.key)}
							{@const i = rows.indexOf(row)}
							<button
								type="button"
								class="row"
								class:fresh
								style:animation-delay="{Math.min(i * 16, 160)}ms"
								id={optionId(i)}
								role="option"
								aria-selected={i === selected}
								onmousemove={() => hover(i)}
								onclick={() => pick(row)}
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
				{:else}
					Nothing matches "{query}".
				{/if}
			</p>
		{/if}

		{#if peekShown}
			<div class="peek" class:left={peekLeft} style:translate="0 {peekY}px" bind:offsetHeight={peekHeight} aria-hidden="true">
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
</FloatingContent>

<style>
	:global(.mention-menu-container) {
		--z-floating: calc(var(--z-overlay) + 1);
		padding: 0;
		background: transparent;
		border: none;
		box-shadow: none;
	}

	.mention-menu {
		position: relative;
		width: 344px;
		max-width: calc(100vw - 16px);
		box-sizing: border-box;
		padding: 4px;
		background: var(--color-surface);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		box-shadow: var(--shadow-float);
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground);
	}

	.list-clip {
		overflow: hidden;
	}

	/* The list's height follows its rows as the query narrows them. */
	.list-clip.measured {
		transition: height 180ms var(--ease-premium, ease-out);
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

	/* A thumb's 44pt, inside the row (design.md, "Primitives"). */
	@media (pointer: coarse) {
		.row {
			min-height: 44px;
		}
	}

	.row.fresh {
		animation: row-in 220ms var(--ease-premium, ease-out) both;
	}

	@keyframes row-in {
		from {
			opacity: 0;
			transform: translateY(4px);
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

	/* The letters the query matched, drawn with the page's highlighter. */
	.hit {
		color: inherit;
		background-color: transparent;
		background-image: linear-gradient(var(--color-highlight), var(--color-highlight));
		background-repeat: no-repeat;
		background-size: 100% 100%;
		border-radius: var(--radius-xs);
		animation: sweep 220ms var(--ease-premium, ease-out) both;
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
		top: 4px;
		left: calc(100% + 8px);
		width: 280px;
		box-sizing: border-box;
		padding: 12px 16px 16px;
		background: var(--color-surface);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		box-shadow: var(--shadow-float);
		pointer-events: none;
		animation: peek-in 180ms var(--ease-premium, ease-out) both;
		transition: translate 160ms var(--ease-premium, ease-out);
	}

	.peek.left {
		left: auto;
		right: calc(100% + 8px);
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

	/* The record's own words read in the serif, as an article does. */
	.peek-text {
		margin: 12px 0 0;
		font-family: var(--font-serif);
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
