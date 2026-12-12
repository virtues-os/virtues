<script lang="ts">
	/**
	 * The small live view. Moving to another tab or page never ends a voice
	 * session or hides it: while the session's chat is not on screen, this
	 * floats over the app with a small dot cloud, the latest caption and End.
	 * Clicking it opens the chat again, where the full live view takes over.
	 *
	 * Mounted once, in the app shell. It also tells the session what you
	 * are looking at (`$lib/voice/looking.ts`), so "this page" means the
	 * page you have open.
	 */
	import { onDestroy, untrack } from "svelte";
	import { fly } from "$lib/utils/transitions";
	import Icon from "$lib/components/Icon.svelte";
	import DotCloud from "./DotCloud.svelte";
	import { SMALL, cloudPhase } from "$lib/voice/cloud";
	import { lookingAt } from "$lib/voice/looking";
	import { PHASE_WORDS, voice } from "$lib/voice/voice.svelte";
	import { windowShellStore, parseRoute } from "$lib/stores/window-shell.svelte";
	import { identityOf } from "$lib/refs/identity.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";

	const reducedQuery = typeof window !== "undefined" ? window.matchMedia("(prefers-reduced-motion: reduce)") : null;
	let reduced = $state(reducedQuery?.matches ?? false);
	const onReduced = (e: MediaQueryListEvent) => (reduced = e.matches);
	reducedQuery?.addEventListener("change", onReduced);
	onDestroy(() => reducedQuery?.removeEventListener("change", onReduced));

	const vs = $derived(voice.state);
	const running = $derived(vs.phase !== "idle" && vs.phase !== "ended");
	const open = $derived(running && !voice.onScreen);

	// What you are looking at, kept current for the session while one runs.
	const looking = $derived.by(() => {
		const tab = windowShellStore.focusedTab;
		if (!tab) return lookingAt(null);
		const parsed = parseRoute(tab.route);
		return lookingAt({
			type: parsed.type,
			entityId: parsed.entityId,
			label: parsed.label,
			title: identityOf(tab.route, { title: tab.label }).title,
			sessionChat: voice.onScreen || (parsed.type === "chat" && parsed.entityId === vs.chatId),
		});
	});
	$effect(() => voice.lookAt(looking));

	// One line: the latest caption, or what the session is doing.
	const line = $derived.by(() => {
		const last = vs.lines[vs.lines.length - 1];
		if (vs.phase === "thinking" || !voice.captions || !last) return PHASE_WORDS[vs.phase];
		return last.text;
	});

	// The tab the session started in. A new chat's tab keeps its new-chat
	// route until its first turn, so looking it up by route would open a
	// second tab on the same chat.
	let startedIn: string | null = null;
	let wasIdle = true;
	$effect(() => {
		const idle = vs.phase === "idle";
		if (wasIdle && !idle) startedIn = untrack(() => windowShellStore.focusedTab?.id ?? null);
		wasIdle = idle;
	});

	function back() {
		if (!vs.chatId) return;
		const chatId = vs.chatId;
		const byRoute = windowShellStore.findOnScreen((t) => t.route === `/chat/${chatId}`);
		// The tab it started in may have left the screen since; it comes back.
		const started = startedIn ? windowShellStore.getTab(startedIn) : undefined;
		const tab = byRoute ?? started;
		if (tab) windowShellStore.showTab(tab.id);
		else windowShellStore.open(`/chat/${chatId.startsWith("chat_") ? chatId : `chat_${chatId}`}`, { label: "Chat", focusExisting: true });
	}
</script>

{#if open}
	<div
		class="mini-live"
		class:narrow={mobileLayout.isMobile}
		role="region"
		aria-label="Talking live"
		transition:fly={{ y: 12, duration: reduced ? 0 : 240 }}
	>
		<button type="button" class="back" aria-label="Open live mode" title="Open live mode" onclick={back}>
			<span class="cloud">
				<DotCloud
					phase={cloudPhase(vs.phase)}
					steps={vs.steps}
					spoken={vs.spoken}
					words={0}
					{reduced}
					density={SMALL}
				/>
			</span>
			<span class="line" aria-live="polite">{line}</span>
		</button>
		<button type="button" class="end" aria-label="End" title="End" onclick={() => voice.end()}>
			<Icon icon="mynaui:stop-solid" width={14} style="color: inherit" />
		</button>
	</div>
{/if}

<style>
	/* Over everything but menus and tooltips: the session follows you anywhere. */
	.mini-live {
		position: fixed;
		right: 20px;
		bottom: 20px;
		z-index: calc(var(--z-lightbox) + 1);
		display: flex;
		align-items: center;
		gap: 4px;
		max-width: min(360px, calc(100vw - 32px));
		padding: 4px 6px 4px 4px;
		border-radius: var(--radius-full);
		border: 1px solid color-mix(in srgb, var(--color-foreground) 12%, transparent);
		background: color-mix(in srgb, var(--color-background) 92%, transparent);
		backdrop-filter: blur(18px);
		color: var(--color-foreground);
	}
	.mini-live.narrow {
		right: auto;
		left: 50%;
		bottom: calc(var(--shell-dock-inset, 0px) + 16px);
		translate: -50% 0;
	}
	@media (max-width: 560px) {
		.mini-live {
			right: auto;
			left: 50%;
			bottom: calc(var(--shell-dock-inset, 0px) + 16px);
			translate: -50% 0;
		}
	}

	.back {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
		padding: 0 6px 0 0;
		border: 0;
		border-radius: var(--radius-full);
		background: transparent;
		color: inherit;
		cursor: pointer;
		text-align: left;
	}

	.cloud {
		flex: none;
		width: 44px;
		height: 44px;
	}

	.line {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-family: var(--font-serif);
		font-size: 15px;
	}

	.end {
		flex: none;
		width: 32px;
		height: 32px;
		display: flex;
		align-items: center;
		justify-content: center;
		border: 0;
		border-radius: var(--radius-full);
		background: var(--color-foreground);
		color: var(--color-background);
		cursor: pointer;
		transition: transform var(--motion-release) var(--ease-premium);
	}
	.end:active {
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press);
	}

	@media (prefers-reduced-motion: reduce) {
		.end {
			transition: none;
		}
		.end:active {
			transform: none;
		}
	}
</style>
