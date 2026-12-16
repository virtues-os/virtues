<!--
	EssayTitle.svelte

	The chat's name at the top of the essay layout.

	  carry     on the first send, home's headline flies here (720 ms)
	  waiting   no name yet: the provisional name stays in muted ink
	  swap      a real name arrived: the old name lifts 6px and blurs out
	            (400 ms) while the new one rises 8px out of a 5px blur
	            into sharp type (640 ms, 80 ms behind)
	  settled   plain type

	The name never repeats your first message. A generated title that does
	is passed over, and the day-part name ("Friday afternoon") settles in
	its place. The name is plain contenteditable: click anywhere in it to
	type, Enter or leaving it keeps the name, Escape puts it back. A
	settled name renamed elsewhere, or any name with Reduce motion on,
	swaps without motion.
-->
<script lang="ts" module>
	/** Where home's headline was when you sent, for the carry. */
	export interface CarryFrom {
		left: number;
		top: number;
		fontSize: number;
	}
</script>

<script lang="ts">
	import { onMount, tick } from "svelte";
	import { dayPartHeadline } from "$lib/utils/dateUtils";
	import { reducedMotion } from "$lib/stores/motion.svelte";

	interface Props {
		/** The stored title, "" until one is written. */
		title: string;
		/** Your first message, which the name must not repeat. */
		firstMessage: string;
		/** When the chat started; now for a chat started this moment. */
		startedAt?: string;
		/** Home's headline, when this chat was started from it just now. */
		from?: CarryFrom | null;
		/** The carry is over, so home's headline can go. */
		oncarried?: () => void;
		/** Save a name typed into the title. */
		onrename?: (title: string) => void;
	}

	let { title, firstMessage, startedAt, from = null, oncarried, onrename }: Props = $props();

	const CARRY_MS = 720;
	const OUT_MS = 400;
	const IN_MS = 640;
	const IN_DELAY_MS = 80;
	// A chat this new is still waiting on its name. An older one with none
	// never got one, and its day-part name is final, not provisional.
	const FRESH_MS = 3 * 60_000;

	const words = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim();
	function repeats(t: string, message: string): boolean {
		const a = words(t);
		const b = words(message);
		return a !== "" && (a === b || b.startsWith(a));
	}

	// A name you typed, shown as typed even if it repeats your message.
	let typed = $state<string | null>(null);
	const started = $derived(startedAt ? new Date(startedAt) : new Date());
	const real = $derived(title && !repeats(title, firstMessage) ? title : "");
	const target = $derived(typed ?? (real || dayPartHeadline(started)));
	// A title that only repeats your message is the placeholder the chat
	// starts with, so it still counts as waiting. Past FRESH_MS no real name
	// is coming and the day-part name settles.
	let expired = $state(false);
	const waiting = $derived(
		typed === null && !real && !expired && (from !== null || Date.now() - started.getTime() < FRESH_MS),
	);

	let shown = $state("");
	let leaving = $state<string | null>(null);
	let ready = $state(false);
	let editing = $state(false);
	let el: HTMLHeadingElement | undefined = $state();
	let wordsEl: HTMLSpanElement | undefined = $state();
	let leavingEl: HTMLSpanElement | undefined = $state();
	// Whether the name on screen was provisional, read when the next one lands.
	let wasWaiting = false;
	let swaps: Animation[] = [];

	async function swap(next: string) {
		for (const a of swaps) a.cancel();
		leaving = shown;
		shown = next;
		await tick();
		const out = leavingEl?.animate(
			[
				{ opacity: 1, filter: "blur(0)", transform: "none" },
				{ opacity: 0, filter: "blur(3px)", transform: "translateY(-6px)" },
			],
			{ duration: OUT_MS, easing: "cubic-bezier(0.4, 0, 1, 1)", fill: "forwards" },
		);
		const rise = wordsEl?.animate(
			[
				{ opacity: 0, filter: "blur(5px)", transform: "translateY(8px)" },
				{ opacity: 1, filter: "blur(0)", transform: "none" },
			],
			{ duration: IN_MS, delay: IN_DELAY_MS, easing: "cubic-bezier(0.2, 0, 0, 1)", fill: "backwards" },
		);
		swaps = [out, rise].filter((a): a is Animation => !!a);
		const done = () => {
			if (swaps.includes(out!)) leaving = null;
		};
		if (out) {
			out.onfinish = done;
			out.oncancel = done;
		} else done();
	}

	$effect(() => {
		const next = target;
		const resting = waiting;
		if (!ready || editing) return;
		const was = wasWaiting;
		wasWaiting = resting;
		if (next === shown) return;
		if (was && !reducedMotion()) void swap(next);
		else shown = next;
	});

	// The words are set by hand, not by Svelte, because typing into a
	// contenteditable replaces the text node Svelte would otherwise update.
	$effect(() => {
		const text = shown;
		if (wordsEl && !editing && wordsEl.textContent !== text) wordsEl.textContent = text;
	});

	onMount(() => {
		const left = from ? FRESH_MS : FRESH_MS - (Date.now() - started.getTime());
		const expiry = setTimeout(() => (expired = true), Math.max(left, 0));
		let flight: Animation | null = null;
		let cancelled = false;

		shown = target;
		wasWaiting = waiting;
		void (async () => {
			await document.fonts.ready;
			if (!cancelled) ready = true;
		})();

		if (from && el && !reducedMotion()) {
			const me = el.getBoundingClientRect();
			const scale = from.fontSize / parseFloat(getComputedStyle(el).fontSize);
			flight = el.animate(
				[{ transform: `translate(${from.left - me.left}px, ${from.top - me.top}px) scale(${scale})` }, { transform: "none" }],
				{ duration: CARRY_MS, easing: "cubic-bezier(0.2, 0, 0, 1)" },
			);
			flight.onfinish = () => oncarried?.();
			flight.oncancel = () => oncarried?.();
		} else {
			oncarried?.();
		}

		return () => {
			cancelled = true;
			clearTimeout(expiry);
			flight?.cancel();
			for (const a of swaps) a.cancel();
		};
	});

	// ── Renaming in place ──

	function onFocus() {
		editing = true;
		// Typing into a provisional name makes it yours; no generated name
		// replaces it after this.
		expired = true;
		for (const a of swaps) a.finish();
	}

	function onBlur() {
		if (!editing) return;
		editing = false;
		const next = (wordsEl?.textContent ?? "").replace(/\s+/g, " ").trim();
		if (!next) {
			if (wordsEl) wordsEl.textContent = shown;
			return;
		}
		if (next !== shown) {
			typed = next;
			shown = next;
			onrename?.(next);
		}
	}

	function onKeydown(e: KeyboardEvent) {
		if (e.key === "Enter") {
			e.preventDefault();
			wordsEl?.blur();
		} else if (e.key === "Escape") {
			e.preventDefault();
			editing = false;
			if (wordsEl) wordsEl.textContent = shown;
			wordsEl?.blur();
		}
	}
</script>

<h1 bind:this={el} class="essay-title" data-page-heading aria-busy={waiting}>
	<span
		bind:this={wordsEl}
		class="words"
		class:provisional={waiting && !editing}
		contenteditable={onrename ? "plaintext-only" : "false"}
		spellcheck="false"
		role="textbox"
		tabindex={onrename ? 0 : -1}
		aria-label="Chat name"
		onfocus={onFocus}
		onblur={onBlur}
		onkeydown={onKeydown}
	></span>
	{#if leaving !== null}
		<span bind:this={leavingEl} class="leaving provisional" aria-hidden="true">{leaving}</span>
	{/if}
</h1>

<style>
	/* An h1, since it is the one title on the page, sized for a chat: a few
	   words over a column of 18px text, one clear step above a heading
	   inside a reply (--md-h1-size, 26px). */
	.essay-title {
		position: relative;
		margin: 0;
		font-family: var(--font-serif);
		font-size: 1.875rem;
		font-weight: 400;
		line-height: 1.2;
		letter-spacing: var(--tracking-serif);
		color: var(--color-foreground);
		transform-origin: left top;
	}

	/* Plain contenteditable: no box, no ring, the caret where you click.
	   A block, so the rise's transform applies. */
	.words {
		display: block;
		outline: none;
		cursor: text;
		transition: color 320ms var(--ease-premium);
	}

	.provisional {
		color: var(--color-foreground-muted);
	}

	.leaving {
		position: absolute;
		left: 0;
		top: 0;
		right: 0;
		pointer-events: none;
	}
</style>
