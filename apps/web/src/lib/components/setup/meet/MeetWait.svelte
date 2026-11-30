<!--
	Meet yourself's wait screen, while the setup pass runs. It says what your
	server is making and why, in the pass's own order: it matches people
	across contacts, calendar and mail, asks what you're in the middle of,
	writes each day of the last week, and then composes the wall. The
	findings are computed when the page asks, so their line is done once
	any arrive. Under the steps, the rings say how far each source has been
	read. "Open Virtues now" leaves: the pass keeps going, and Meet yourself
	waits.

	Each step reads only what GET /api/setup/meet already says, so a server
	without the compose step shows the first four.
-->
<script lang="ts">
	import type { SetupMeet } from "$lib/api/client";
	import { parseDateSlug } from "$lib/utils/dateUtils";
	import MeetRings from "./MeetRings.svelte";

	let { meet, onleave, leaving = false }: { meet: SetupMeet | null; onleave: () => void; leaving?: boolean } = $props();

	type State = "done" | "current" | "pending";
	interface Step {
		label: string;
		state: State;
		detail?: string;
	}

	const days = $derived(meet?.days ?? []);
	const left = $derived(days.filter((d) => d.state === "waiting" || d.state === "writing"));
	const writtenDays = $derived(days.filter((d) => d.state === "written"));
	const suggested = $derived(!!meet && meet.suggestions.ordinary.length > 0);
	/** The pass has moved past matching people and asking for suggestions
	 *  once a day leaves waiting. */
	const daysStarted = $derived(days.some((d) => d.state !== "waiting"));
	const daysDone = $derived(days.length > 0 && left.length === 0);
	const compose = $derived(meet?.compose);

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

	function longDate(date: string): string {
		return parseDateSlug(date).toLocaleDateString("en-US", { weekday: "long", month: "long", day: "numeric" });
	}
	function weekday(date: string): string {
		return parseDateSlug(date).toLocaleDateString("en-US", { weekday: "long" });
	}

	/** Under the days step: the newest written day, and the one being written. */
	const dayDetail = $derived.by(() => {
		const writing = days.find((d) => d.state === "writing");
		const last = writtenDays[0];
		if (last && writing) return `${longDate(last.date)} is written. ${weekday(writing.date)} is next.`;
		if (writing) return `Writing ${weekday(writing.date)}.`;
		if (last && !daysDone) return `${longDate(last.date)} is written.`;
		return undefined;
	});

	const steps = $derived.by((): Step[] => {
		const started = !!meet && meet.pass.state !== "not_started";
		const out: Step[] = [
			{
				label: "Matching the people across your contacts, calendar and mail",
				state: daysStarted || suggested ? "done" : started ? "current" : "pending",
			},
			{
				label: "Finding what you're in the middle of",
				state: daysStarted || suggested ? "done" : "pending",
			},
			{
				label: "Writing your last week, one day at a time",
				state: daysDone ? "done" : daysStarted ? "current" : "pending",
				detail: dayDetail,
			},
			{
				label: "Looking for patterns in your own history",
				state: (meet?.findings.length ?? 0) > 0 ? "done" : daysDone ? "current" : "pending",
			},
		];
		if (compose) {
			out.push({
				label: "Putting together Meet yourself",
				state: compose.state === "done" || compose.state === "skipped" ? "done" : compose.state === "running" ? "current" : "pending",
			});
		}
		return out;
	});
</script>

<div class="wait">
	<div class="wait-head">
		<svg class="wait-mark" aria-hidden="true" width="34" height="30" viewBox="0 0 34 30">
			<circle cx="17" cy="6" r="4.5" />
			<circle cx="7" cy="23" r="4.5" />
			<circle cx="27" cy="23" r="4.5" />
		</svg>
		<h1>Reading your last week</h1>
		<p class="wait-lead">So the first thing you see is about your life. Your server keeps going if you leave.</p>
		{#if estimate}<p class="wait-estimate">{estimate}</p>{/if}
	</div>

	<ol class="lq wait-steps" aria-label="What your server is doing">
		{#each steps as s (s.label)}
			<li data-state={s.state} aria-current={s.state === "current" ? "step" : undefined}>
				<span class="wait-mark-step" aria-hidden="true">
					{#if s.state === "done"}
						<svg viewBox="0 0 20 20" width="20" height="20"><circle class="done" cx="10" cy="10" r="9" /><path class="tick" d="M6 10.4 L8.8 13 L14 7.6" /></svg>
					{:else if s.state === "current"}
						<svg class="spin" viewBox="0 0 20 20" width="20" height="20"><circle class="track" cx="10" cy="10" r="8" /><path class="arc" d="M10 2 A8 8 0 0 1 18 10" /></svg>
					{:else}
						<svg viewBox="0 0 20 20" width="20" height="20"><circle class="todo" cx="10" cy="10" r="8" /></svg>
					{/if}
				</span>
				<span class="wait-words">
					<span>{s.label}</span>
					{#if s.detail}<span class="wait-detail">{s.detail}</span>{/if}
				</span>
			</li>
		{/each}
	</ol>

	{#if meet?.wall?.sources.length}
		<div class="wait-rings"><MeetRings sources={meet.wall.sources} /></div>
	{/if}

	<p class="wait-leave">
		<button type="button" class="wait-link" onclick={onleave} disabled={leaving}>Open Virtues now</button>. Meet yourself waits for
		you.
	</p>
</div>

<style>
	.wait-estimate {
		margin: 4px 0 0;
		font-size: var(--text-small);
		color: var(--color-foreground);
	}
	.wait {
		box-sizing: border-box;
		min-height: 100vh;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 32px;
		padding: max(56px, calc(env(safe-area-inset-top) + 24px)) 24px 40px;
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
		margin: 28px 0 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 48px;
		line-height: 56px;
	}
	.wait-lead {
		margin: 8px 0 0;
		font-size: var(--text-label);
		line-height: 22px;
		color: var(--color-foreground-subtle);
	}
	.wait-steps {
		box-sizing: border-box;
		width: min(560px, 100%);
		margin: 0;
		padding: 8px 24px;
		list-style: none;
		border-radius: var(--radius-xl);
	}
	.wait-steps li {
		display: flex;
		gap: 12px;
		padding: 12px 0;
		border-bottom: 1px solid color-mix(in srgb, var(--color-foreground) 8%, transparent);
		font-size: var(--text-label);
		line-height: 22px;
	}
	.wait-steps li:last-child {
		border-bottom: 0;
	}
	.wait-steps li[data-state="pending"] {
		color: var(--color-foreground-subtle);
	}
	.wait-mark-step {
		flex: none;
		display: flex;
		translate: 0 1px; /* lines the mark up with the first line */
	}
	.wait-mark-step svg {
		fill: none;
	}
	.done {
		fill: var(--color-foreground);
	}
	.tick {
		stroke: var(--color-surface);
		stroke-width: 1.6;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.track {
		stroke: color-mix(in srgb, var(--color-foreground) 15%, transparent);
		stroke-width: 2;
	}
	.arc {
		stroke: var(--color-foreground);
		stroke-width: 2;
		stroke-linecap: round;
	}
	.todo {
		stroke: color-mix(in srgb, var(--color-foreground) 25%, transparent);
		stroke-width: 1.5;
	}
	.spin {
		animation: wait-turn 1s linear infinite;
	}
	@keyframes wait-turn {
		to {
			transform: rotate(360deg);
		}
	}
	.wait-words {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.wait-detail {
		font-family: var(--font-serif);
		font-size: 17px;
		line-height: 24px;
		color: var(--color-foreground-muted);
	}
	.wait-leave {
		margin: 0;
		font-size: var(--text-label);
		color: var(--color-foreground-subtle);
	}
	.wait-link {
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		color: var(--color-primary);
		text-decoration: underline;
		text-underline-offset: 3px;
		cursor: pointer;
	}
	.wait-link:disabled {
		opacity: 0.6;
		cursor: default;
	}
	@media (prefers-reduced-motion: reduce) {
		.wait-mark,
		.spin {
			animation: none;
		}
	}
	@media (max-width: 720px) {
		.wait h1 {
			font-size: var(--text-title);
			line-height: 44px;
		}
	}
</style>
