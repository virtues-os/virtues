<script lang="ts">
	/**
	 * The composer's voice button: opens live mode in this chat, where you
	 * talk to your assistant out loud. Live mode covers the chat while it
	 * runs and ends there, so the button only ever starts a session. Drawn
	 * like the composer's other round buttons (ChatInput's `.pill-btn`).
	 */
	import VoiceMark from "./VoiceMark.svelte";
	import { voice } from "$lib/voice/voice.svelte";

	let {
		chatId,
		disabled = false,
		onstart,
	}: {
		chatId: string;
		disabled?: boolean;
		/** Just before a session starts, so the composer can stop dictating into the same microphone. */
		onstart?: () => void;
	} = $props();

	function start() {
		onstart?.();
		void voice.start(chatId);
	}
</script>

<button
	type="button"
	class="voice-btn"
	onclick={start}
	{disabled}
	aria-label="Talk live"
	title="Talk live"
>
	<VoiceMark />
</button>

<style>
	.voice-btn {
		flex-shrink: 0;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 2rem;
		height: 2rem;
		border-radius: var(--radius-full);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}
	.voice-btn:hover:not(:disabled) {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in), var(--motion-hover-in), var(--motion-release);
	}
	.voice-btn:active:not(:disabled) {
		background: var(--press-bg);
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press);
	}
	.voice-btn:disabled {
		color: var(--color-foreground-subtle);
		cursor: not-allowed;
	}
	/* A finger aims at 44pt, so the hit area grows and the button does not. */
	@media (max-width: 768px), (pointer: coarse) {
		.voice-btn {
			position: relative;
		}
		.voice-btn::after {
			content: "";
			position: absolute;
			top: 50%;
			left: 50%;
			width: max(100%, 44px);
			height: max(100%, 44px);
			transform: translate(-50%, -50%);
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.voice-btn {
			transition: none;
		}
		.voice-btn:active:not(:disabled) {
			transform: none;
		}
	}
</style>
