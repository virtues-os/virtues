<script lang="ts">
	/**
	 * The composer's voice button: starts talking to your assistant in this
	 * chat, and ends it while it runs here. Drawn like the composer's other
	 * round buttons (ChatInput's `.pill-btn`), since it sits among them.
	 */
	import Icon from "$lib/components/Icon.svelte";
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

	const active = $derived(voice.activeIn(chatId));

	function toggle() {
		if (active) {
			voice.end();
			return;
		}
		onstart?.();
		void voice.start(chatId);
	}
</script>

<button
	type="button"
	class="voice-btn"
	class:active
	onclick={toggle}
	{disabled}
	aria-label={active ? "End voice" : "Talk to your assistant"}
	aria-pressed={active}
	title={active ? "End voice" : "Talk"}
>
	<Icon icon={active ? "mynaui:stop-solid" : "mynaui:waves"} width={active ? 15 : 17} style="color: inherit" />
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
	/* Talking: a stop in send's fill, as the mic is while it listens. */
	.voice-btn.active,
	.voice-btn.active:hover:not(:disabled) {
		background: var(--color-primary);
		color: var(--color-surface);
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
