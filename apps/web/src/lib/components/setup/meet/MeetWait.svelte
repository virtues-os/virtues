<!--
	Meet yourself's wait while the setup pass runs: Reading your last week.
	Each record of the pass's week is a dot in its day's column, as high as
	the time of day it happened (`wall.reading`: each day's true counts and
	a spread of its times). The dots come out of the ∴ when they first
	arrive. When a day is written, its dots slide down onto that day's
	timeline and its title appears under it. The counts under the week are
	the true totals.

	The dots draw on a canvas, since a busy week is a few thousand of them.
	The day names, titles, status line and counts are text, so a screen
	reader gets the week without the picture. A server older than the
	reading sends no times, and the week draws its days and titles with no
	dots.

	"Open Virtues now" leaves: the pass keeps going, and Meet yourself
	waits.
-->
<script lang="ts">
	import { onDestroy } from "svelte";
	import type { SetupMeet, SetupReadingDay, SetupReadingKind } from "$lib/api/client";
	import { parseDateSlug } from "$lib/utils/dateUtils";
	import { reducedMotion } from "$lib/stores/motion.svelte";
	import TextAction from "$lib/components/TextAction.svelte";

	let {
		meet,
		onleave,
		leaving = false,
	}: { meet: SetupMeet | null; onleave: () => void; leaving?: boolean } = $props();

	/** Oldest day first, as the week reads left to right. */
	const days = $derived([...(meet?.days ?? [])].reverse());
	const left = $derived(days.filter((d) => d.state === "waiting" || d.state === "writing"));
	const daysStarted = $derived(days.some((d) => d.state !== "waiting"));
	const daysDone = $derived(days.length > 0 && left.length === 0);
	const compose = $derived(meet?.compose);
	const reading = $derived(new Map((meet?.wall?.reading ?? []).map((d) => [d.date, d])));

	/** Roughly how long each part takes on the Standard model, measured on a
	 *  Mac server on 2026-11-30: a day page about 100 seconds, matching people
	 *  and asking for suggestions about two minutes, the compose call and the
	 *  skill about two minutes together. */
	const SECONDS_PER_DAY = 100;
	const SECONDS_BEFORE_DAYS = 120;
	const SECONDS_AFTER_DAYS = 120;
	/** "About 9 minutes left.", from what is still to do. Null once the
	 *  page is composing, when a minute or two is all that is left. */
	const estimate = $derived.by(() => {
		if (!meet || compose?.state === "done" || compose?.state === "skipped") return null;
		const seconds =
			(daysStarted ? 0 : SECONDS_BEFORE_DAYS) +
			(daysDone ? 0 : (left.length || days.length) * SECONDS_PER_DAY) +
			(compose?.state === "running" ? SECONDS_AFTER_DAYS / 2 : SECONDS_AFTER_DAYS);
		const minutes = Math.ceil(seconds / 60);
		return minutes <= 1 ? "About a minute left." : `About ${minutes} minutes left.`;
	});

	const weekday = (date: string) => parseDateSlug(date).toLocaleDateString("en-US", { weekday: "long" });
	const short = (date: string) => {
		const d = parseDateSlug(date);
		return `${d.toLocaleDateString("en-US", { weekday: "short" })} ${d.getDate()}`;
	};

	const status = $derived.by(() => {
		if (daysDone) return "Your week is written. Putting it together.";
		const writing = days.find((d) => d.state === "writing");
		const last = [...days].reverse().find((d) => d.state === "written");
		const time = estimate ? ` ${estimate}` : "";
		if (last && writing) return `${weekday(last.date)} is written. ${weekday(writing.date)} is next.${time}`;
		if (writing) return `Writing ${weekday(writing.date)}.${time}`;
		const dots = reading.size ? " Each dot is something from your week." : "";
		return `${estimate ?? ""}${dots}`.trim();
	});

	// ── The counts under the week ───────────────────────────────────────────

	type KindId = "messages" | "events" | "places" | "heart";
	/** Each kind's dot while its day is read (`r`, `a`), and its lane on the
	 *  day's timeline once the day is written: how far above the line, and
	 *  the dot there. */
	const KINDS: { id: KindId; one: string; many: string; r: number; a: number; lane: number; lr: number; la: number }[] = [
		{ id: "messages", one: "message", many: "messages", r: 2, a: 0.9, lane: 16, lr: 1.2, la: 0.55 },
		{ id: "events", one: "event", many: "events", r: 3.5, a: 1, lane: 11, lr: 1.8, la: 0.9 },
		{ id: "places", one: "place", many: "places", r: 2.5, a: 0.6, lane: 6.5, lr: 1.4, la: 0.6 },
		{ id: "heart", one: "heart reading", many: "heart readings", r: 1.5, a: 0.4, lane: 2.5, lr: 1, la: 0.4 },
	];
	const totals = $derived(
		KINDS.map((k) => ({ ...k, n: [...reading.values()].reduce((sum, d) => sum + d[k.id].count, 0) })).filter((k) => k.n > 0),
	);
	/** What the counts show while they count up to `totals`. */
	let shown = $state<Record<string, number>>({});

	// ── The dots ─────────────────────────────────────────────────────────────

	/** Where a dot is, or is going: centre, radius and opacity. */
	interface At {
		x: number;
		y: number;
		r: number;
		a: number;
	}
	interface Dot {
		now: At;
		from: At;
		to: At;
		/** When its move starts and how long it takes, in ms. */
		t0: number;
		dur: number;
		/** Where across its column it sits until its day is written, 0 to 1. */
		across: number;
	}
	const dots = new Map<string, Dot>();
	let field = $state<HTMLDivElement | null>(null);
	let canvas = $state<HTMLCanvasElement | null>(null);
	let width = $state(0);
	let height = $state(0);
	/** The gap between day columns, as the CSS grid draws it. */
	const gap = $derived(width < 640 ? 6 : 20);
	/** How far below the dots each day's timeline runs, and the room above
	 *  and below the dots so none is cut off. */
	const LINE_BELOW = 26;
	const PAD = 4;
	let frame = 0;
	/** The size the dots were last placed for. */
	let placedW = 0;
	let placedH = 0;

	/** A steady place across a column for one record, so a dot keeps its
	 *  spot from one read to the next. */
	function across(key: string): number {
		let h = 2166136261;
		for (let i = 0; i < key.length; i++) h = Math.imul(h ^ key.charCodeAt(i), 16777619);
		return 0.08 + ((h >>> 0) % 1000) / 1000 * 0.84;
	}

	function place(): void {
		if (!width || !days.length) return;
		const n = days.length;
		const colW = (width - gap * (n - 1)) / n;
		const fieldH = height - LINE_BELOW;
		const now = performance.now();
		// A new size puts every dot straight where it belongs.
		const resized = width !== placedW || height !== placedH;
		placedW = width;
		placedH = height;
		const still = reducedMotion();
		const seen = new Set<string>();
		days.forEach((day, i) => {
			const left = i * (colW + gap);
			const written = day.state === "written";
			const read: SetupReadingDay | undefined = reading.get(day.date);
			if (!read) return;
			for (const k of KINDS) {
				const kind: SetupReadingKind = read[k.id];
				kind.minutes.forEach((minute, j) => {
					const key = `${day.date}:${k.id}:${j}`;
					seen.add(key);
					let dot = dots.get(key);
					const a = across(key);
					const to: At = written
						? { x: left + (minute / 1440) * colW, y: height - 1.5 - k.lane, r: k.lr, a: k.la }
						: { x: left + a * colW, y: PAD + (minute / 1440) * (fieldH - PAD * 2), r: k.r, a: k.a };
					if (!dot) {
						// Out of the ∴ above the week, each at its own moment.
						const from: At = { x: width / 2, y: -48, r: 0.5, a: 0 };
						dot = { now: still ? to : from, from, to, t0: now + Math.random() * 2400, dur: 1000, across: a };
						dots.set(key, dot);
						return;
					}
					if (dot.to.x === to.x && dot.to.y === to.y && dot.to.r === to.r) return;
					if (resized && dot.now === dot.to) {
						dot.now = dot.to = dot.from = to;
						return;
					}
					dot.from = { ...dot.now };
					dot.to = to;
					// A day that was just written lines up from left to right.
					dot.t0 = now + (written ? (minute / 1440) * 500 : 0);
					dot.dur = written ? 1000 : 600;
					if (still) dot.now = to;
				});
			}
		});
		for (const key of dots.keys()) if (!seen.has(key)) dots.delete(key);
		run();
	}

	const ease = (t: number) => 1 - Math.pow(1 - t, 4);

	function draw(time: number): boolean {
		const ctx = canvas?.getContext("2d");
		if (!canvas || !ctx) return false;
		const dpr = window.devicePixelRatio || 1;
		ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
		ctx.clearRect(0, 0, width, height);
		ctx.fillStyle = getComputedStyle(canvas).color;
		let moving = false;
		for (const d of dots.values()) {
			if (d.now !== d.to) {
				const t = Math.min(1, Math.max(0, (time - d.t0) / d.dur));
				const e = ease(t);
				d.now = t >= 1 ? d.to : {
					x: d.from.x + (d.to.x - d.from.x) * e,
					y: d.from.y + (d.to.y - d.from.y) * e,
					r: d.from.r + (d.to.r - d.from.r) * e,
					a: d.from.a + (d.to.a - d.from.a) * e,
				};
				if (t < 1) moving = true;
			}
			if (d.now.a <= 0) continue;
			ctx.globalAlpha = d.now.a;
			ctx.beginPath();
			ctx.arc(d.now.x, d.now.y, d.now.r, 0, Math.PI * 2);
			ctx.fill();
		}
		ctx.globalAlpha = 1;
		return moving;
	}

	/** The counts move toward their totals over about a second. */
	function count(): boolean {
		let moving = false;
		const next: Record<string, number> = { ...shown };
		for (const k of totals) {
			const at = shown[k.id] ?? 0;
			if (at === k.n) continue;
			const step = reducedMotion() ? k.n - at : Math.sign(k.n - at) * Math.max(1, Math.ceil(Math.abs(k.n - at) / 12));
			next[k.id] = at + step;
			moving = true;
		}
		if (moving) shown = next;
		return moving;
	}

	function run(): void {
		if (frame) return;
		const tick = (time: number) => {
			frame = 0;
			const moving = width ? draw(time) : false;
			const counting = count();
			if (moving || counting) frame = requestAnimationFrame(tick);
		};
		// A first frame now, so the picture is there even where animation
		// frames are paused.
		if (width) draw(performance.now());
		frame = requestAnimationFrame(tick);
	}

	$effect(() => {
		if (!field || typeof ResizeObserver === "undefined") return;
		const ro = new ResizeObserver(([entry]) => {
			width = entry.contentRect.width;
			height = entry.contentRect.height;
		});
		ro.observe(field);
		return () => ro.disconnect();
	});

	$effect(() => {
		if (!canvas || !width) return;
		const dpr = window.devicePixelRatio || 1;
		canvas.width = Math.round(width * dpr);
		canvas.height = Math.round(height * dpr);
	});

	$effect(() => {
		// Read what placing depends on, then place.
		void [days, reading, width, height, gap];
		place();
	});

	$effect(() => {
		void totals;
		run();
	});

	onDestroy(() => {
		if (frame) cancelAnimationFrame(frame);
	});

	const HOURS = [
		[360, "6 am"],
		[720, "Noon"],
		[1080, "6 pm"],
	] as const;
</script>

<div class="wait">
	<div class="wait-head">
		<svg class="wait-mark" class:dim={reading.size > 0} aria-hidden="true" width="28" height="25" viewBox="0 0 34 30">
			<circle cx="17" cy="6" r="4.5" />
			<circle cx="7" cy="23" r="4.5" />
			<circle cx="27" cy="23" r="4.5" />
		</svg>
		<h1>Reading your last week</h1>
		{#if status}<p class="wait-status" aria-live="polite">{status}</p>{/if}
	</div>

	{#if days.length}
		<section class="week" aria-label="Your last week" style:--n={days.length} style:--gap="{gap}px">
			<ol class="week-row week-names">
				{#each days as d (d.date)}
					<li class:on={d.state === "written"}>{short(d.date)}</li>
				{/each}
			</ol>
			<div class="week-field" class:done={daysDone} bind:this={field}>
				<div class="week-hours" aria-hidden="true">
					{#each HOURS as [minute, label] (minute)}
						<span style:top="calc({PAD}px + {minute / 1440} * (100% - {LINE_BELOW + PAD * 2}px))"><em>{label}</em></span>
					{/each}
				</div>
				<div class="week-row week-lines" aria-hidden="true">
					{#each days as d (d.date)}<span class:on={d.state === "written"}></span>{/each}
				</div>
				<canvas bind:this={canvas} aria-hidden="true"></canvas>
			</div>
			<ol class="week-row week-titles">
				{#each days as d (d.date)}
					<li class:on={d.state === "written" && !!d.title}>{d.state === "written" ? (d.title ?? "") : ""}</li>
				{/each}
			</ol>
		</section>
	{/if}

	{#if totals.length}
		<p class="counts">
			{#each totals as k (k.id)}
				<span class="count">
					<span class="count-dot" style:width="{k.r * 2}px" style:height="{k.r * 2}px" style:opacity={k.a} aria-hidden="true"></span>
					<strong>{(shown[k.id] ?? 0).toLocaleString("en-US")}</strong>
					{(shown[k.id] ?? 0) === 1 ? k.one : k.many}
				</span>
			{/each}
		</p>
	{/if}

	<p class="wait-leave">
		Your server keeps going if you leave.
		<TextAction inline onclick={onleave} disabled={leaving}>Open Virtues now</TextAction>
	</p>
</div>

<style>
	.wait {
		position: relative;
		box-sizing: border-box;
		min-height: 100vh;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 40px;
		padding: max(48px, calc(env(safe-area-inset-top) + 24px)) 24px 72px;
		color: var(--color-foreground);
	}
	.wait-head {
		display: flex;
		flex-direction: column;
		align-items: center;
		max-width: 620px;
		text-align: center;
	}
	.wait-mark {
		fill: var(--color-foreground);
		animation: wait-breathe 3s ease-in-out infinite;
		transition: opacity 400ms var(--ease-premium);
	}
	.wait-mark.dim {
		animation: none;
		opacity: 0.25;
	}
	@keyframes wait-breathe {
		0%,
		100% {
			opacity: 0.55;
		}
		50% {
			opacity: 1;
		}
	}
	.wait h1 {
		margin: 24px 0 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 48px;
		line-height: 56px;
	}
	.wait-status {
		margin: 8px 0 0;
		font-size: 16px;
		line-height: 24px;
		color: var(--color-foreground-subtle);
	}

	/* The week: seven columns, the dots over them on one canvas. */
	.week {
		width: min(848px, 100% - 112px);
		display: flex;
		flex-direction: column;
	}
	.week-row {
		margin: 0;
		padding: 0;
		list-style: none;
		display: grid;
		grid-template-columns: repeat(var(--n), minmax(0, 1fr));
		column-gap: var(--gap);
	}
	.week-names li {
		font-size: var(--text-small);
		color: var(--color-foreground-subtle);
		transition: color 300ms var(--ease-premium);
	}
	.week-names li.on {
		color: var(--color-foreground);
	}
	.week-field {
		position: relative;
		height: 250px;
		margin-top: 12px;
	}
	.week-field canvas {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		color: var(--color-foreground);
	}
	/* Each hour's line runs under the dots, its label out to the left. */
	.week-hours span {
		position: absolute;
		left: -64px;
		right: 0;
		height: 0;
		transition: opacity 600ms var(--ease-premium) 400ms;
	}
	.week-hours span::after {
		content: "";
		position: absolute;
		left: 64px;
		right: 0;
		top: 0;
		border-top: 1px solid color-mix(in srgb, var(--color-foreground) 6%, transparent);
	}
	.week-hours em {
		position: absolute;
		left: 0;
		top: -8px;
		width: 52px;
		font-style: normal;
		font-size: 11px;
		line-height: 16px;
		text-align: right;
		color: var(--color-foreground-subtle);
		opacity: 0.7;
	}
	.week-field.done .week-hours span {
		opacity: 0;
	}
	.week-lines {
		position: absolute;
		left: 0;
		right: 0;
		bottom: 0;
		height: 1px;
	}
	.week-lines span {
		height: 1px;
		background: color-mix(in srgb, var(--color-foreground) 30%, transparent);
		transform: scaleX(0);
		transform-origin: 0 50%;
		transition: transform 600ms var(--ease-premium) 200ms;
	}
	.week-lines span.on {
		transform: none;
	}
	.week-titles {
		min-height: 38px;
		margin-top: 16px;
	}
	.week-titles li {
		font-family: var(--font-serif);
		font-size: 15px;
		line-height: 19px;
		color: var(--color-foreground);
		opacity: 0;
		transform: translateY(4px);
		transition:
			opacity 420ms var(--ease-premium) 380ms,
			transform 420ms var(--ease-premium) 380ms;
	}
	.week-titles li.on {
		opacity: 1;
		transform: none;
	}

	.counts {
		margin: 0;
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: 8px 28px;
		font-size: var(--text-label);
		color: var(--color-foreground-muted);
	}
	.count {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		font-variant-numeric: tabular-nums;
	}
	.count strong {
		font-weight: 400;
		color: var(--color-foreground);
	}
	.count-dot {
		border-radius: 50%;
		background: var(--color-foreground);
	}
	.wait-leave {
		position: absolute;
		right: 24px;
		bottom: max(24px, env(safe-area-inset-bottom));
		margin: 0;
		display: flex;
		align-items: center;
		gap: 16px;
		font-size: var(--text-label);
		color: var(--color-foreground-subtle);
	}
	@media (prefers-reduced-motion: reduce) {
		.wait-mark {
			animation: none;
		}
	}
	@media (max-width: 720px) {
		.wait h1 {
			font-size: var(--text-title);
			line-height: 44px;
		}
		.week {
			width: 100%;
		}
		.week-field {
			height: 200px;
		}
		.week-hours,
		.week-titles {
			display: none;
		}
		.wait-leave {
			position: static;
			flex-direction: column;
			gap: 4px;
		}
	}
</style>
