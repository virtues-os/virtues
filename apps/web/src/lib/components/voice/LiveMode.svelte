<script lang="ts">
	/**
	 * Live mode: talking to your assistant out loud takes over the chat. The
	 * voice button opens it, and it is the only place a voice session shows:
	 * the dot cloud in the middle, captions under it, and Mute, Captions and
	 * End at the bottom. Ending lets the dots fall into one row, then the
	 * chat is back with the turns the session added.
	 *
	 * It covers the chat it was opened from, at any width, while that chat is
	 * the tab on screen (`shown`). On any other tab or page the small view
	 * (`MiniLive.svelte`) carries the session.
	 */
	import { onDestroy, untrack } from "svelte";
	import { fade } from "$lib/utils/transitions";
	import Icon from "$lib/components/Icon.svelte";
	import DotCloud from "./DotCloud.svelte";
	import { describeTool } from "$lib/components/chat/state/toolPresentation";
	import { cloudPhase, stepPositions, type CloudPhase } from "$lib/voice/cloud";
	import { PHASE_WORDS, voice } from "$lib/voice/voice.svelte";

	let { chatId, title = "", shown = true }: { chatId: string; title?: string; shown?: boolean } = $props();

	/** The fall into the row (700 ms) and the row settling (200 ms). */
	const ENDING_MS = 900;
	/** The newest line at full strength; earlier ones fade to 40%, then 20%. */
	const AGE_OPACITY = [1, 0.4, 0.2];

	const reducedQuery = typeof window !== "undefined" ? window.matchMedia("(prefers-reduced-motion: reduce)") : null;
	let reduced = $state(reducedQuery?.matches ?? false);
	const onReduced = (e: MediaQueryListEvent) => (reduced = e.matches);
	reducedQuery?.addEventListener("change", onReduced);
	onDestroy(() => reducedQuery?.removeEventListener("change", onReduced));

	const captions = $derived(voice.captions);
	const toggleCaptions = () => voice.setCaptions(!captions);

	const active = $derived(voice.activeIn(chatId));

	// While this view is on screen, the small one stays away.
	$effect(() => {
		if (shown && active) return voice.show();
	});

	// After the session ends, live mode stays while the dots fall into the row.
	let closing = $state(false);
	let wasActive = false;
	$effect(() => {
		if (active) {
			wasActive = true;
			closing = false;
			return;
		}
		if (!wasActive) return;
		wasActive = false;
		closing = true;
		// Untracked: a change of the motion setting mid-close must not restart
		// this effect, whose early return would leave `closing` set.
		const timer = setTimeout(() => (closing = false), untrack(() => reduced) ? 0 : ENDING_MS);
		return () => clearTimeout(timer);
	});

	const open = $derived(shown && (active || closing));
	const vs = $derived(voice.state);

	const phase: CloudPhase = $derived(active ? cloudPhase(vs.phase) : "ending");

	// The words of the line you are saying now, for the dots under the field.
	const words = $derived.by(() => {
		const last = vs.lines[vs.lines.length - 1];
		if (!last || last.who !== "you" || last.final) return 0;
		return last.text.split(/\s+/).filter(Boolean).length;
	});

	const lines = $derived(captions ? vs.lines.slice(-3) : []);

	// Each step in the chat's own words, beside its ring on the line.
	const steps = $derived(
		vs.steps.map((step, i) => ({
			...step,
			label: describeTool(
				{ type: `tool-${step.tool}`, toolName: step.tool, input: step.input ?? {} },
				step.state === "running",
				true,
			),
			y: stepPositions(vs.steps.length)[i],
		})),
	);

	let endButton = $state<HTMLButtonElement | null>(null);
	$effect(() => {
		if (shown && active && endButton) endButton.focus({ preventScroll: true });
	});

	let liveEl = $state<HTMLDivElement | null>(null);

	// Escape ends the session only when nothing else took it: a menu, a
	// palette or text being composed in another pane keeps it.
	function onKey(e: KeyboardEvent) {
		if (e.key !== "Escape" || e.defaultPrevented || e.isComposing) return;
		const focused = document.activeElement;
		if (focused && focused !== document.body && liveEl && !liveEl.contains(focused)) return;
		if (shown && active) {
			e.preventDefault();
			voice.end();
		}
	}
</script>

<svelte:window onkeydown={onKey} />

{#if open}
	<div
		bind:this={liveEl}
		class="live-mode"
		role="dialog"
		aria-label="Talking live"
		transition:fade={{ duration: reduced ? 0 : 360 }}
	>
		<header class="live-title">{title}</header>

		<div class="stage">
			<div class="cloud">
				<DotCloud {phase} steps={vs.steps} spoken={vs.spoken} {words} {reduced} />
				{#if phase === "working"}
					{#each steps as step (step.id)}
						<span class="step" class:running={step.state === "running"} style:--y="{step.y}px">
							{step.label}
						</span>
					{/each}
				{/if}
			</div>

			<p class="status" role="status" aria-live="polite">{active ? PHASE_WORDS[vs.phase] : ""}</p>

			<div class="captions" aria-hidden={!captions}>
				{#if phase === "working" && vs.heard}
					<p class="line you current">{vs.heard}</p>
				{:else}
					{#each lines as line, i (i + line.who + line.text.slice(0, 12))}
						<p class="line {line.who}" style:opacity={AGE_OPACITY[Math.min(lines.length - 1 - i, 2)]}>{line.text}</p>
					{/each}
				{/if}
			</div>
		</div>

		<div class="controls">
			{#if vs.canMute}
				<button
					type="button"
					class="control"
					class:on={vs.muted}
					aria-label={vs.muted ? "Unmute" : "Mute"}
					aria-pressed={vs.muted}
					title={vs.muted ? "Unmute" : "Mute"}
					disabled={!active}
					onclick={() => voice.setMuted(!vs.muted)}
				>
					<Icon icon="mynaui:microphone-off" width={17} style="color: inherit" />
				</button>
			{/if}
			<button
				type="button"
				class="control"
				class:on={captions}
				aria-label="Captions"
				aria-pressed={captions}
				title="Captions"
				onclick={toggleCaptions}
			>
				<Icon icon="mynaui:text-align-left" width={17} style="color: inherit" />
			</button>
			<button
				type="button"
				class="control end"
				bind:this={endButton}
				aria-label="End"
				title="End"
				disabled={!active}
				onclick={() => voice.end()}
			>
				<Icon icon="mynaui:stop-solid" width={17} style="color: inherit" />
			</button>
		</div>
	</div>
{/if}

<style>
	/* Over the whole chat. The thread stays faintly behind, at about 7%. */
	.live-mode {
		position: absolute;
		inset: 0;
		z-index: 40;
		display: flex;
		flex-direction: column;
		align-items: center;
		background: color-mix(in srgb, var(--color-background) 93%, transparent);
		backdrop-filter: blur(18px);
		color: var(--color-foreground);
	}

	.live-title {
		padding: 1.25rem 1.5rem 0;
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: 13px;
		color: var(--color-foreground-muted);
	}

	.stage {
		flex: 1;
		min-height: 0;
		width: 100%;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 1rem;
		padding: 0 1.5rem;
	}

	.cloud {
		position: relative;
		width: min(320px, 70vw, 42vh);
		aspect-ratio: 1;
	}

	/* Beside its ring: the ring sits on the cloud's center line. */
	.step {
		position: absolute;
		left: calc(50% + 16px);
		top: calc(50% + var(--y));
		transform: translateY(-50%);
		white-space: nowrap;
		font-size: 13px;
		color: var(--color-foreground-muted);
	}
	.step.running {
		color: var(--color-foreground);
	}

	.status {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
	}

	/* The newest words stay at the bottom; a long reply's start is cut off
	   at the top and fades, so the cloud above stays in view. */
	.captions {
		width: min(520px, 100%);
		min-height: 7.5rem;
		max-height: 11rem;
		overflow: hidden;
		display: flex;
		flex-direction: column;
		justify-content: flex-end;
		gap: 0.75rem;
		text-align: center;
		mask-image: linear-gradient(to bottom, transparent, black 2.5rem);
	}
	.captions > .line {
		flex: none;
	}
	.line {
		margin: 0;
		font-family: var(--font-serif);
		font-weight: 400;
		line-height: 1.28;
		transition: opacity var(--motion-state) var(--ease-premium);
	}
	.line.you {
		font-size: 23px;
		color: color-mix(in srgb, var(--color-foreground) 60%, transparent);
	}
	.line.assistant {
		font-size: 30px;
	}

	.controls {
		display: flex;
		gap: 1rem;
		padding: 0.75rem 0 1.5rem;
	}
	.control {
		width: 48px;
		height: 48px;
		display: flex;
		align-items: center;
		justify-content: center;
		border-radius: var(--radius-full);
		border: 1px solid color-mix(in srgb, var(--color-foreground) 12%, transparent);
		background: color-mix(in srgb, var(--color-foreground) 7%, transparent);
		color: var(--color-foreground);
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}
	.control:hover:not(:disabled) {
		background: color-mix(in srgb, var(--color-foreground) 12%, transparent);
		transition-duration: var(--motion-hover-in), var(--motion-release);
	}
	.control:active:not(:disabled) {
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press);
	}
	.control.on {
		background: color-mix(in srgb, var(--color-foreground) 16%, transparent);
	}
	.control.end {
		border-color: transparent;
		background: var(--color-foreground);
		color: var(--color-background);
	}
	.control:disabled {
		cursor: default;
		opacity: 0.5;
	}

	@media (max-width: 560px) {
		.line.you {
			font-size: 19px;
		}
		.line.assistant {
			font-size: 24px;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.line,
		.control {
			transition: none;
		}
		.control:active:not(:disabled) {
			transform: none;
		}
	}
</style>
