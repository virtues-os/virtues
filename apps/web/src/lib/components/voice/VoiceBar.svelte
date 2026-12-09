<script lang="ts">
	/**
	 * What the composer's field shows while you talk to your assistant: what
	 * the session is doing, and the request on its way to your server. It sits
	 * over the field, so the composer keeps its size and nothing around it
	 * moves. The voice button beside it ends the session. The turns
	 * themselves appear in the chat as they would typed.
	 */
	import { voice } from "$lib/voice/voice.svelte";

	const WORDS = {
		connecting: "Connecting",
		listening: "Listening",
		thinking: "Working on it",
		speaking: "Speaking",
		ended: "Ending",
		idle: "",
	} as const;

	const phase = $derived(voice.state.phase);
	// While your server works, the request you made, as it was heard.
	const request = $derived(phase === "thinking" ? voice.state.heard : "");
</script>

<div class="voice-bar" data-phase={phase}>
	<span class="dot" aria-hidden="true"></span>
	<span class="status" role="status" aria-live="polite">{WORDS[phase]}</span>
	{#if request}
		<span class="request" title={request}>{request}</span>
	{/if}
</div>

<style>
	/* Over the field, in its face and size, where the placeholder would be. */
	.voice-bar {
		position: absolute;
		inset: 0;
		display: flex;
		align-items: center;
		gap: 0.5rem;
		min-width: 0;
		padding: 0 0.25rem;
		font-family: var(--prose-family);
		font-size: var(--prose-size);
		color: var(--color-foreground-muted);
		cursor: default;
	}

	/* The accent means now: the session is live. */
	.dot {
		flex-shrink: 0;
		width: 0.5rem;
		height: 0.5rem;
		border-radius: 50%;
		background: var(--color-primary);
		opacity: 0.5;
		transition: opacity var(--motion-state) var(--ease-premium);
	}
	/* It breathes while the session hears you or speaks, which is work. */
	[data-phase="listening"] .dot,
	[data-phase="speaking"] .dot {
		opacity: 1;
		animation: voice-breathe 1.6s var(--ease-premium) infinite;
	}
	@keyframes voice-breathe {
		50% {
			transform: scale(0.6);
		}
	}

	.status {
		flex-shrink: 0;
		color: var(--color-foreground);
	}

	.request {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	@media (prefers-reduced-motion: reduce) {
		.dot {
			transition: none;
		}
		[data-phase="listening"] .dot,
		[data-phase="speaking"] .dot {
			animation: none;
		}
	}
</style>
