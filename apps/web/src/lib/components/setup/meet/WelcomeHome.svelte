<!--
	Welcome home: the one time the app opens out of Setup, its page area is
	covered for a moment with "Welcome home, Nick" and a line on what is
	underneath (answerPage.ts says which page that is). Then the words lift
	away and the cover fades, and the page is there. A click or a key takes
	it away at once. The sidebar stays in view the whole time, so it reads
	as arriving in the app.

	Setup sets the cover on its way out (`markWelcomeHome`), as does the
	ready notice's Open; this takes it, so a reload or a later visit opens
	without it.
-->
<script lang="ts">
	import { onDestroy, onMount } from "svelte";
	import { reducedMotion } from "$lib/stores/motion.svelte";
	import { takeWelcomeHome, WELCOME_HOME_EVENT, type WelcomeHomeCover } from "./answerPage";

	/** How long the words stand before they lift. */
	const HOLD_MS = 2200;
	/** How long the lift and the fade take, before the cover leaves. */
	const LEAVE_MS = 700;

	let cover = $state<WelcomeHomeCover | null>(null);
	let leaving = $state(false);
	let timers: ReturnType<typeof setTimeout>[] = [];

	function leave() {
		if (!cover || leaving) return;
		leaving = true;
		timers.push(setTimeout(() => (cover = null), reducedMotion() ? 0 : LEAVE_MS));
	}

	function show() {
		const next = takeWelcomeHome();
		if (!next) return;
		timers.forEach(clearTimeout);
		timers = [setTimeout(leave, HOLD_MS)];
		leaving = false;
		cover = next;
	}

	onMount(() => {
		show();
		window.addEventListener(WELCOME_HOME_EVENT, show);
	});
	onDestroy(() => {
		timers.forEach(clearTimeout);
		window.removeEventListener(WELCOME_HOME_EVENT, show);
	});
</script>

<svelte:window onkeydown={() => leave()} />

{#if cover}
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (a key anywhere takes it away too: the window's keydown) -->
	<div class="wh" class:leaving onclick={leave}>
		<div class="wh-in" role="status">
			<h1>Welcome home{cover.who ? `, ${cover.who}` : ""}</h1>
			<p>{cover.line}</p>
		</div>
	</div>
{/if}

<style>
	.wh {
		position: absolute;
		inset: 0;
		z-index: 40;
		display: flex;
		align-items: center;
		justify-content: center;
		padding: 24px;
		background: color-mix(in srgb, var(--color-background) 94%, transparent);
		animation: wh-fade 320ms var(--ease-premium) both;
		transition: opacity 520ms var(--ease-premium) 120ms;
		cursor: default;
	}
	.wh.leaving {
		opacity: 0;
		pointer-events: none;
	}
	.wh-in {
		max-width: 520px;
		text-align: center;
		transition:
			transform 640ms cubic-bezier(0.5, 0, 0.1, 1),
			opacity 420ms var(--ease-premium);
	}
	.leaving .wh-in {
		transform: translateY(-18px);
		opacity: 0;
	}
	h1 {
		margin: 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 48px;
		line-height: 56px;
		color: var(--color-foreground);
		animation: wh-rise 640ms var(--ease-premium) 120ms both;
	}
	p {
		margin: 12px 0 0;
		font-size: var(--text-label);
		line-height: 22px;
		color: var(--color-foreground-subtle);
		animation: wh-rise 640ms var(--ease-premium) 260ms both;
	}
	@media (max-width: 720px) {
		h1 {
			font-size: 36px;
			line-height: 44px;
		}
	}
	@keyframes wh-fade {
		from {
			opacity: 0;
		}
	}
	@keyframes wh-rise {
		from {
			opacity: 0;
			transform: translateY(6px);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.wh,
		h1,
		p {
			animation: none;
		}
		.leaving .wh-in {
			transform: none;
		}
	}
</style>
