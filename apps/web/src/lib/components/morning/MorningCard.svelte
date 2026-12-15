<!--
	MorningCard: yesterday's day page and today's calendar, in the corner of
	the Mac's screen once a morning (lib/morning/morning.ts says where it
	comes from).

	At rest the card is yesterday's cover, with what is next today under it.
	A click opens it in place: the cover widens into a band, yesterday's
	Abstract sits under it on the left, and today's entries on the right.
	Open takes you to the day page. The close button puts it away until
	tomorrow.

	The window is the card's size. `onresize` tells the page each size the
	card takes, so the window can follow it, and the first call is when the
	window shows: once the cover has loaded, so the painting develops on
	screen and not behind a blank card.
-->
<script lang="ts">
	import { onMount } from "svelte";
	import CoverImage from "$lib/components/CoverImage.svelte";
	import { backendUrl } from "$lib/config/backend";
	import { veiled } from "$lib/actions/veil";
	import { veil } from "$lib/stores/veil.svelte";
	import { reducedMotion } from "$lib/stores/motion.svelte";
	import { entryLines, firstsOf, hoursIn, nextLine, weekdayOf, type Morning, type MorningYesterday } from "$lib/morning/morning";

	interface Props {
		day: MorningYesterday;
		today: Morning["today"];
		/** The card's size changed, or is about to: the window follows it. */
		onresize: (width: number, height: number) => void;
		/** Put the card away until tomorrow. */
		onclose: () => void;
		onopenday: () => void;
	}

	let { day, today, onresize, onclose, onopenday }: Props = $props();

	/** The open card's width: the band the cover widens into. */
	const OPEN_WIDTH = 592;
	/** The window's height while the card opens, before the card's own is known. */
	const OPENING_HEIGHT = 720;
	/** How long the card takes to open (`--open` below). */
	const OPEN_MS = 440;
	const MAX_ENTRIES = 5;
	/** How long to wait for the cover before showing the card without it. */
	const COVER_WAIT_MS = 4000;

	let card = $state<HTMLElement>();
	let mode = $state<"rest" | "open">("rest");
	let hover = $state(false);
	let pressed = $state(false);
	/** The window is up: the cover has loaded, failed, or taken too long. */
	let shown = $state(false);
	let develop = $state(false);
	let now = $state(0);
	/** While the card opens, the window stays at its opening size. */
	let opening = false;

	const weekday = $derived(weekdayOf(day.date));
	const subject = $derived(day.subject ? day.subject.charAt(0).toUpperCase() + day.subject.slice(1) : null);
	const lines = $derived(entryLines(today.events, now));
	const listed = $derived(lines.slice(0, MAX_ENTRIES));
	const more = $derived(lines.length - listed.length);
	const firsts = $derived(firstsOf(day));
	const next = $derived(nextLine(today.events, now));
	const hiding = $derived(veil.hiding);

	function report() {
		if (card && shown && !opening) onresize(card.offsetWidth, card.offsetHeight);
	}

	function show() {
		if (shown) return;
		shown = true;
		develop = !!day.cover && !reducedMotion();
		report();
	}

	onMount(() => {
		now = hoursIn(today.zone);
		if (!day.cover) show();
		const waiting = setTimeout(show, COVER_WAIT_MS);
		const observer = new ResizeObserver(report);
		if (card) observer.observe(card);
		const clock = setInterval(() => (now = hoursIn(today.zone)), 20_000);
		return () => {
			clearTimeout(waiting);
			observer.disconnect();
			clearInterval(clock);
		};
	});

	function open() {
		if (mode !== "rest") return;
		now = hoursIn(today.zone);
		// The window takes the open size first, so the card grows inside it
		// instead of being cut off at the window's edge while it grows.
		opening = true;
		onresize(OPEN_WIDTH, OPENING_HEIGHT);
		mode = "open";
		setTimeout(() => {
			opening = false;
			report();
		}, reducedMotion() ? 0 : OPEN_MS + 40);
	}

	function stop(fn: () => void) {
		return (event: Event) => {
			event.stopPropagation();
			fn();
		};
	}
</script>

<svelte:window
	onkeydown={(e) => {
		if (e.key === "Escape") onclose();
	}}
/>

<div class="stage">
	<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
	<div
		bind:this={card}
		class="card {mode}"
		class:hover
		class:pressed
		class:arrived={shown}
		role={mode === "rest" ? "button" : "group"}
		tabindex={mode === "rest" ? 0 : -1}
		aria-label={mode === "rest" ? `Yesterday, ${weekday}. Open the card.` : `Yesterday, ${weekday}, and today`}
		onmouseenter={() => (hover = true)}
		onmouseleave={() => {
			hover = false;
			pressed = false;
		}}
		onmousedown={() => {
			if (mode === "rest") pressed = true;
		}}
		onmouseup={() => (pressed = false)}
		onclick={open}
		onkeydown={(e) => {
			if (mode === "rest" && (e.key === "Enter" || e.key === " ")) {
				e.preventDefault();
				open();
			}
		}}
	>
		<div class="paint">
			{#if day.cover}
				<div class="canvas" class:develop>
					<CoverImage src={backendUrl(day.cover)} blurred={hiding} onload={show} onerror={show} />
				</div>
			{/if}
			<div class="shade" aria-hidden="true"></div>
			{#if mode === "open" && subject}
				<span class="chip" use:veiled={{ hiding, whole: true }}>{subject}</span>
			{:else}
				<span class="chip">{weekday}</span>
			{/if}
			<div class="caption">
				<span class="title" use:veiled={{ hiding, whole: !!subject }}>{subject ?? "Yesterday"}</span>
				<span class="sub" use:veiled={{ hiding, whole: true }}>{next}</span>
			</div>
			<button type="button" class="close" aria-label="Close until tomorrow" title="Close until tomorrow" onclick={stop(onclose)}>
				<svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18" /></svg>
			</button>
		</div>

		<div class="reveal" aria-hidden={mode === "rest"}>
			<div>
				<div class="cols">
					<div class="yday stagger">
						<span class="label" style="--i: 0">{weekday}</span>
						<p class="lede" style="--i: 1" use:veiled={{ hiding, whole: true }}>{day.summary}</p>
						{#if firsts.length}
							<div class="new" style="--i: 2" use:veiled={{ hiding, whole: true }}>
								{#each firsts as line}<span>{line}</span>{/each}
							</div>
						{/if}
					</div>
					<div class="today stagger">
						<span class="label" style="--i: 0">Today</span>
						<div class="evs" use:veiled={{ hiding, whole: true }}>
							{#each listed as line, i}
								<div class="ev" class:past={line.past} style="--i: {i + 1}">
									<span class="t">{line.at}{#if line.status}<span class="status"> · {line.status}</span>{/if}</span>
									<span class="l">{line.entry.title}</span>
									{#if line.entry.location_name}<span class="x">{line.entry.location_name}</span>{/if}
								</div>
							{:else}
								<div class="ev quiet" style="--i: 1"><span class="l">Nothing on your calendar today</span></div>
							{/each}
							{#if more > 0}
								<div class="ev quiet" style="--i: {listed.length + 1}"><span class="l">{more} more on your calendar</span></div>
							{/if}
							{#if today.tasks > 0}
								<div class="ev quiet" style="--i: {listed.length + 2}">
									<span class="l">{today.tasks} {today.tasks === 1 ? "task" : "tasks"} for today</span>
								</div>
							{/if}
						</div>
					</div>
				</div>
				<div class="foot">
					<button type="button" class="primary" tabindex={mode === "open" ? 0 : -1} onclick={stop(onopenday)}>Open {weekday}</button>
				</div>
			</div>
		</div>
	</div>
</div>

<style>
	@property --dot {
		syntax: "<length>";
		inherits: false;
		initial-value: 0px;
	}

	/* The window is the card's size; the card sits in its lower right corner,
	   so while the window is larger (the card opening) it grows up and left. */
	.stage {
		position: fixed;
		inset: 0;
		display: flex;
		flex-direction: column;
		justify-content: flex-end;
		align-items: flex-end;
		font-family: var(--font-sans);
		color: var(--foreground);
		-webkit-font-smoothing: antialiased;
		user-select: none;
		cursor: default;
		--open: 440ms;
		--ease: cubic-bezier(0.2, 0.8, 0.2, 1);
	}

	.card {
		position: relative;
		flex-shrink: 0;
		display: flex;
		flex-direction: column;
		background: var(--page);
		border-radius: var(--radius-xl);
		overflow: hidden;
		transform-origin: 50% 60%;
		transition: transform 220ms cubic-bezier(0.3, 1.4, 0.5, 1);
		outline: none;
	}
	.card.rest {
		cursor: pointer;
	}
	.card.pressed {
		transform: scale(0.97);
		transition-duration: 90ms;
		transition-timing-function: ease-out;
	}

	/* ── The cover ─────────────────────────────────────────────────────── */
	.paint {
		position: relative;
		width: 360px;
		height: 200px;
		flex-shrink: 0;
		overflow: hidden;
		/* design-ok: the ground under a painting, the same in both themes */
		background: #231c16;
		transition: width var(--open) var(--ease);
	}
	.card.open .paint {
		width: 592px;
	}
	.canvas {
		position: absolute;
		inset: 0;
		transform-origin: 50% 60%;
		transition: transform 6s cubic-bezier(0.2, 0.6, 0.2, 1);
	}
	.card.rest.hover .canvas {
		transform: scale(1.04);
	}
	/* Arriving, the painting comes in as dots of paint that grow until they meet. */
	.canvas.develop {
		-webkit-mask-image: radial-gradient(circle, #000 var(--dot), transparent calc(var(--dot) + 0.8px)); /* design-ok: a mask, not a color */
		-webkit-mask-size: 7px 7px;
		mask-image: radial-gradient(circle, #000 var(--dot), transparent calc(var(--dot) + 0.8px)); /* design-ok: a mask, not a color */
		mask-size: 7px 7px;
		animation: develop 1500ms cubic-bezier(0.5, 0, 0.2, 1) 180ms both;
	}
	.canvas.develop :global(img) {
		animation: settle 2200ms cubic-bezier(0.2, 0.7, 0.2, 1) both;
	}
	@keyframes develop {
		from {
			--dot: 0px;
		}
		to {
			--dot: 5.4px;
		}
	}
	@keyframes settle {
		from {
			transform: scale(1.08);
		}
		to {
			transform: scale(1);
		}
	}

	.shade {
		position: absolute;
		inset: 0;
		pointer-events: none;
		/* design-ok: shade over a painting so white words read on it, in both themes */
		background: linear-gradient(to top, rgba(14, 10, 7, 0.74) 0%, rgba(14, 10, 7, 0.3) 45%, rgba(14, 10, 7, 0) 70%);
		transition: opacity 300ms ease;
	}
	.card.open .shade {
		opacity: 0;
	}

	.caption {
		position: absolute;
		left: 20px;
		right: 20px;
		bottom: 16px;
		display: flex;
		flex-direction: column;
		gap: 4px;
		color: white;
		transition:
			opacity 200ms ease,
			transform 320ms var(--ease);
	}
	.caption .title {
		font-family: var(--font-serif);
		font-size: 24px;
		line-height: 28px;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		/* design-ok: lifts the words off the painting */
		text-shadow: 0 1px 12px rgba(0, 0, 0, 0.3);
	}
	.caption .sub {
		font-size: var(--text-small);
		line-height: 18px;
		/* design-ok: white words on the painting */
		color: rgba(255, 255, 255, 0.86);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	/* backwards, not both: a held end state would beat the open state's opacity. */
	.card.arrived .caption {
		animation: rise 600ms var(--ease) 1100ms backwards;
	}
	.card.open .caption {
		opacity: 0;
		transform: translateY(6px);
		pointer-events: none;
	}
	@keyframes rise {
		from {
			opacity: 0;
			transform: translateY(6px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}

	.chip {
		position: absolute;
		left: 12px;
		top: 12px;
		max-width: calc(100% - 56px);
		height: 24px;
		padding: 0 12px;
		border-radius: var(--radius-full);
		font-size: var(--text-caption);
		line-height: 24px;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		color: white;
		/* design-ok: glass on a painting, the same in both themes */
		background: rgba(24, 18, 12, 0.34);
		/* design-ok: glass on a painting */
		border: 1px solid rgba(255, 255, 255, 0.24);
		-webkit-backdrop-filter: blur(14px) saturate(1.5);
		backdrop-filter: blur(14px) saturate(1.5);
	}
	.card.arrived .chip {
		animation: fade 500ms ease 900ms backwards;
	}
	@keyframes fade {
		from {
			opacity: 0;
		}
		to {
			opacity: 1;
		}
	}

	.close {
		position: absolute;
		top: 10px;
		right: 10px;
		width: 28px;
		height: 28px;
		padding: 0;
		border-radius: var(--radius-full);
		display: flex;
		align-items: center;
		justify-content: center;
		cursor: pointer;
		color: white;
		/* design-ok: glass on a painting */
		background: rgba(255, 255, 255, 0.2);
		/* design-ok: glass on a painting */
		border: 1px solid rgba(255, 255, 255, 0.36);
		-webkit-backdrop-filter: blur(14px) saturate(1.5);
		backdrop-filter: blur(14px) saturate(1.5);
		opacity: 0;
		transform: scale(0.8);
		pointer-events: none;
		transition:
			opacity 160ms ease,
			transform 200ms cubic-bezier(0.3, 1.4, 0.5, 1);
	}
	.card.rest.hover .close,
	.card.rest:focus-visible .close,
	.card.open .close {
		opacity: 1;
		transform: none;
		pointer-events: auto;
	}

	/* ── Opened ────────────────────────────────────────────────────────── */
	/* Width 0 with min-width 100%: the columns never widen the card; the cover sets its width. */
	.reveal {
		width: 0;
		min-width: 100%;
		display: grid;
		grid-template-rows: 0fr;
		transition: grid-template-rows var(--open) var(--ease);
	}
	.reveal > div {
		overflow: hidden;
		min-height: 0;
	}
	.card.open .reveal {
		grid-template-rows: 1fr;
	}
	.cols {
		display: flex;
		width: 592px;
	}
	.label {
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--foreground-subtle);
	}
	.yday {
		width: 312px;
		flex-shrink: 0;
		padding: 20px 20px 8px 20px;
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.lede {
		margin: 0;
		font-family: var(--font-serif);
		font-size: 17px;
		line-height: 24px;
	}
	.new {
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.new span {
		position: relative;
		padding-left: 16px;
		font-size: var(--text-label);
		line-height: 20px;
	}
	.new span::before {
		content: "";
		position: absolute;
		left: 0;
		top: 8px;
		width: 5px;
		height: 5px;
		border-radius: 50%;
		background: var(--primary);
	}
	.today {
		width: 280px;
		flex-shrink: 0;
		padding: 20px 20px 8px 16px;
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.evs {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.ev {
		display: flex;
		flex-direction: column;
	}
	.ev .t {
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--foreground-subtle);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	.ev .status {
		color: var(--primary);
	}
	.ev .l {
		font-size: 15px;
		line-height: 22px;
	}
	.ev .x {
		font-size: var(--text-small);
		line-height: 18px;
		color: var(--foreground-subtle);
	}
	.ev.past {
		opacity: 0.5;
	}
	.ev.quiet .l {
		font-size: var(--text-small);
		line-height: 18px;
		color: var(--foreground-subtle);
	}
	.card.open .stagger > :not(.evs),
	.card.open .evs > * {
		animation: rise var(--open) var(--ease) both;
		animation-delay: calc(160ms + var(--i, 0) * 50ms);
	}
	.foot {
		padding: 12px 20px 20px;
		display: flex;
		justify-content: flex-end;
	}
	.primary {
		height: 34px;
		padding: 0 16px;
		border: none;
		border-radius: var(--radius-full);
		background: var(--foreground);
		color: var(--page);
		font-family: inherit;
		font-size: var(--text-label);
		cursor: pointer;
		transition: transform 120ms ease;
	}
	.primary:active,
	.close:active {
		transform: scale(0.94);
	}

	@media (prefers-reduced-motion: reduce) {
		.canvas,
		.card,
		.paint,
		.reveal {
			transition: none;
		}
		.card.arrived .caption,
		.card.arrived .chip,
		.card.open .stagger > :not(.evs),
		.card.open .evs > * {
			animation: none;
		}
	}
</style>
