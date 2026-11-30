<!--
	Welcome, Setup's first step: "What brings you here?"

	Until Welcome is passed on this device it opens with "Welcome to
	Virtues" in the middle of the window. That lifts away, the question rises
	in its place and moves up to its spot at the top left, and the rest
	arrives under it: the note, the five answers, the sheet and Begin. Read
	again later (Welcome already passed), or with reduced motion, the page is
	simply there.

	The five answers are one list between hairlines. Each is a native radio,
	so the arrow keys move between them. The pick turns the sheet's pieces
	into a picture of that answer (WelcomeSheet.svelte). It is the profile's
	`start_with` ($lib/settings/startWith). It waits on this device until a
	server takes it, which before pairing is once this device has one
	(`setup.setStartWith`). It orders Meet yourself. It is optional: Begin
	works with nothing picked.

	Welcome is light only: it comes before the person picks an appearance on
	You, so the page sets `data-theme="oxford"` on itself and reads the light
	theme's tokens whatever the app's theme. The bridged `--color-` tokens
	and the hover ramp resolve on <html>, under the app's theme, so `.welcome`
	resolves the ones this page and Button use again under its own (as
	YouPreview.svelte does). The steps after it follow the app's theme.

	Wide windows follow the 1280 x 800 design: the question, the note, then
	the answers with Begin right under them on the left, and the sheet on the
	right, starting level with the question. The sheet's column is as tall as
	the left column, and never shorter than what keeps the sheet's labels
	readable (`READABLE`): its five pictures are drawn in a 672 x 720 frame,
	and the quantified self needs the numbers picture's labels. So the sheet
	can end below Begin. Below 900px the page is one column, with the sheet
	between the note and the answers.
-->
<script lang="ts">
	import { onMount } from "svelte";
	import Button from "$lib/components/Button.svelte";
	import WelcomeSheet from "../welcome/WelcomeSheet.svelte";
	import { SHEET_H } from "../welcome/life";
	import { START_WITH, type StartWith } from "$lib/settings/startWith";
	import { setup } from "../setup.svelte";

	interface Props {
		onbegin: () => void;
	}

	let { onbegin }: Props = $props();

	const reduced = typeof window !== "undefined" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
	/** The opening plays until Welcome is passed on this device. */
	const intro = !setup.passed("welcome") && !reduced;
	/** When the note under the question arrives, in seconds. */
	const T = intro ? 3.05 : 0;

	let pick = $state<StartWith | null>(setup.startWith);
	let prev = $state<StartWith | null>(null);

	function choose(v: StartWith) {
		if (pick === v) return;
		chosen = true;
		prev = pick;
		pick = v;
		setup.setStartWith(v);
	}

	let innerWidth = $state(1280);
	/** The left column's parts: the question, the note, and the answers with
	 *  Begin. */
	let headH = $state(52);
	let noteH = $state(28);
	let answersH = $state(436);
	let frameH = $state(800);
	/** The room the frame gives its content, inside its padding (52px for
	 *  the window controls on top, 48px at the bottom). */
	const roomH = $derived(frameH - 100);
	/** The sheet's column height below which its labels would hide: the
	 *  sheet at three quarters (WelcomeSheet's `small`), and its caption. */
	const READABLE = SHEET_H * 0.76 + 44;
	const stacked = $derived(innerWidth < 900);
	const sheetMax = $derived(
		stacked ? SHEET_H * 1.2 : Math.min(roomH, Math.max(headH + noteH + 40 + answersH, READABLE)),
	);

	let frame: HTMLElement;
	let heading: HTMLElement;
	/** The heading waits hidden until its opening is set up. */
	let held = $state(intro);
	/** The sheet, the answers and Begin take no clicks or keys while the
	 *  opening still hides them. */
	let shown = $state(!intro);
	/** An answer remembered from before is drawn once the sheet is up,
	 *  rather than under it during the opening. */
	let chosen = $state(false);

	onMount(() => {
		if (!intro) return;
		const reveal = setTimeout(() => (shown = true), T * 1000);
		// The question rises in the middle of the window, where the splash
		// was, holds, then moves to where the layout puts it. The offsets come
		// from the untransformed layout, and the horizontal one is to the
		// heading's own center (`- 50%`), so a serif that loads late moves
		// nothing. Web Animations can't read var(), so the curve is read off
		// the token.
		const ARRIVE = getComputedStyle(frame).getPropertyValue("--ease-premium").trim() || "cubic-bezier(0.2, 0, 0, 1)";
		const box = frame.getBoundingClientRect();
		const x = window.innerWidth / 2 - box.left - heading.offsetLeft;
		const y = window.innerHeight / 2 - box.top - (heading.offsetTop + heading.offsetHeight / 2);
		const at = (dy: number) => `translate(calc(${x}px - 50%), ${y + dy}px)`;
		held = false;
		let anim: Animation | null = null;
		try {
			anim = heading.animate(
				[
					{ opacity: 0, transform: at(8), easing: ARRIVE },
					{ opacity: 1, transform: at(0), offset: 0.55 / 1.4 },
					{ opacity: 1, transform: at(0), offset: 0.7 / 1.4, easing: ARRIVE },
					{ opacity: 1, transform: "translate(0px, 0px)" },
				],
				{ duration: 1400, delay: 1750, fill: "backwards" },
			);
			// Leaving mid-opening cancels it, which rejects `finished`.
			anim.finished?.catch(() => {});
		} catch {
			/* no Web Animations: the heading is simply in place */
		}
		return () => {
			clearTimeout(reveal);
			anim?.cancel();
		};
	});

	const s = (n: number) => `${n}s`;

	/** Where Virtues opens after Setup, said beside Begin. Ownership has
	    no view of its own to name. */
	const STARTS: Partial<Record<StartWith, string>> = {
		insights: "insights",
		days: "your days",
		threads: "your threads",
		numbers: "your numbers",
	};
	const goLine = $derived(
		pick && STARTS[pick] ? `About ten minutes. You start with ${STARTS[pick]}.` : "About ten minutes",
	);
</script>

<svelte:window bind:innerWidth />

<div class="welcome" data-theme="oxford">
	{#if intro}
		<div class="splash" aria-hidden="true"><span>Welcome to Virtues</span></div>
	{/if}

	<div class="frame" bind:this={frame} bind:clientHeight={frameH}>
		<h1 id="welcome-question" bind:this={heading} bind:clientHeight={headH} style:opacity={held ? 0 : null}>What brings you here?</h1>

		<p class="note rise5" style:--d={s(T)} bind:clientHeight={noteH}>You get all of Virtues either way. This sets what you see first.</p>

		<div class="sheet-area" inert={!shown}>
			<WelcomeSheet {pick} {prev} at={T + 0.15} pictureAt={chosen ? 0 : T + 0.65} maxHeight={sheetMax} />
		</div>

		<div class="answers" bind:clientHeight={answersH}>
			<div class="opts" role="radiogroup" aria-labelledby="welcome-question" inert={!shown}>
				{#each START_WITH as c, k (c.id)}
					<label class="opt rise5" class:on={pick === c.id} style:--d={s(T + 0.1 + k * 0.05)}>
						<input
							type="radio"
							name="start-with"
							value={c.id}
							checked={pick === c.id}
							aria-labelledby="start-with-{c.id}"
							aria-describedby="start-with-{c.id}-line"
							onchange={() => choose(c.id)}
						/>
						<span class="opt-title" id="start-with-{c.id}">{c.title}</span>
						<span class="opt-line" id="start-with-{c.id}-line">{c.line}</span>
					</label>
				{/each}
			</div>

			<div class="go rise5" style:--d={s(T + 0.4)} inert={!shown}>
				<Button onclick={onbegin}>Begin Setup</Button>
				<span class="go-time">{goLine}</span>
			</div>
		</div>
	</div>
</div>

<style>
	.welcome {
		/* Resolved again under the page's own light theme (see the note above). */
		--color-background: var(--background);
		--color-surface: var(--surface);
		--color-surface-elevated: var(--surface-elevated);
		--color-border: var(--border);
		--color-border-subtle: var(--border-subtle);
		--color-border-strong: var(--border-strong);
		--color-foreground: var(--foreground);
		--color-foreground-muted: var(--foreground-muted);
		--color-foreground-subtle: var(--foreground-subtle);
		--color-primary: var(--primary);
		--color-primary-hover: var(--primary-hover);
		--color-primary-active: var(--primary-active);
		--color-highlight: var(--highlight);

		position: relative;
		min-height: 100vh;
		display: flex;
		align-items: center;
		overflow-x: hidden;
		background: var(--desk);
		color: var(--color-foreground);
		font-family: var(--font-sans);
	}

	/* The top 52px stays clear for the window controls. With 48px kept at
	   the bottom, the centered composition sits a little above the middle:
	   at 800px tall the question starts 124px down. The side margins are
	   equal. The left column is wide enough for every answer's line to fit
	   on one row. */
	.frame {
		position: relative;
		box-sizing: border-box;
		width: 100%;
		max-width: 1280px;
		height: min(100vh, 800px);
		min-height: 680px;
		margin: 0 auto;
		padding: max(52px, calc(env(safe-area-inset-top) + 16px)) 72px 48px;
		display: grid;
		grid-template-columns: 440px minmax(0, 1fr);
		grid-template-areas:
			"head sheet"
			"note sheet"
			"answers sheet";
		/* Centered, unless the content is taller than the window: then it
		   starts at the top and the page scrolls. */
		align-content: safe center;
		column-gap: 56px;
	}

	/* Under .frame, so these win over setup.css's own h1 and label rules. */
	.frame h1 {
		grid-area: head;
		justify-self: start;
		width: max-content;
		max-width: 100%;
		margin: 0;
		font-family: var(--font-serif);
		font-weight: 400;
		/* Above design.md's largest step (36), as the Welcome design sets it. */
		font-size: 44px;
		line-height: 52px;
	}

	.note {
		grid-area: note;
		margin: 8px 0 0;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground-subtle);
	}

	/* The sheet starts level with the question. */
	.sheet-area {
		grid-area: sheet;
		align-self: start;
		min-width: 0;
	}

	.answers {
		grid-area: answers;
		align-self: start;
		margin-top: 40px;
	}
	.opts {
		display: flex;
		flex-direction: column;
	}
	.frame .opt {
		position: relative;
		display: flex;
		flex-direction: column;
		margin: 0;
		padding: 12px;
		border-top: 1px solid var(--color-border);
		cursor: pointer;
		transition: background 0.18s var(--ease-premium);
	}
	.frame .opt:last-child {
		border-bottom: 1px solid var(--color-border);
	}
	.opt:not(.on):hover {
		background: var(--hover-bg);
	}
	.opt.on {
		background: var(--active-bg);
	}
	.opt input {
		position: absolute;
		width: 1px;
		height: 1px;
		margin: 0;
		opacity: 0;
		pointer-events: none;
	}
	.opt-title {
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		line-height: 28px;
	}
	.opt-line {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
	}

	.go {
		display: flex;
		align-items: center;
		gap: 16px;
		margin-top: 24px;
	}
	/* Begin is sized as Continue is in the steps after it. */
	.go > :global(.v-btn) {
		min-width: 200px;
		min-height: 44px;
	}
	.go-time {
		font-size: var(--text-small);
		color: var(--color-foreground-subtle);
	}

	/* The opening line, in the middle of the window, at the question's size.
	   It rises, holds, and lifts away quicker than it came. */
	.splash {
		position: fixed;
		inset: 0;
		z-index: 1;
		display: flex;
		align-items: center;
		justify-content: center;
		pointer-events: none;
	}
	.splash span {
		font-family: var(--font-serif);
		font-size: 44px;
		line-height: 52px;
		animation:
			rise 0.8s var(--ease-premium) 0.1s both,
			liftout 0.35s var(--ease-exit) 1.3s forwards;
	}

	.rise5 {
		animation: rise 0.5s var(--ease-premium) var(--d, 0s) both;
	}

	@keyframes rise {
		from {
			opacity: 0;
			transform: translateY(8px);
		}
		to {
			opacity: 1;
			transform: translateY(0);
		}
	}
	@keyframes liftout {
		from {
			opacity: 1;
			transform: translateY(0);
		}
		to {
			opacity: 0;
			transform: translateY(-16px);
		}
	}

	/* A smaller window keeps two columns with a narrower left one and
	   narrower margins, so the sheet keeps its room. */
	@media (max-width: 1179px) {
		.frame {
			padding-left: 48px;
			padding-right: 48px;
			grid-template-columns: 360px minmax(0, 1fr);
			column-gap: 40px;
		}
		/* The question shares the narrower left column with the answers. */
		.frame h1 {
			font-size: 36px;
			line-height: 44px;
		}
	}

	/* One column: the question, the note, the sheet, the answers, Begin. */
	@media (max-width: 899px) {
		.welcome {
			align-items: flex-start;
		}
		.frame {
			max-width: 600px;
			height: auto;
			min-height: 0;
			/* Clear of a phone's status bar and rounded corners. */
			padding: max(48px, calc(env(safe-area-inset-top) + 16px)) max(24px, calc(env(safe-area-inset-right) + 16px))
				max(40px, calc(env(safe-area-inset-bottom) + 16px)) max(24px, calc(env(safe-area-inset-left) + 16px));
			grid-template-columns: minmax(0, 1fr);
			grid-template-areas:
				"head"
				"note"
				"sheet"
				"answers";
			align-content: start;
		}
		.frame h1,
		.splash span {
			font-size: var(--text-title);
			line-height: 44px;
		}
		.sheet-area,
		.answers {
			margin-top: 24px;
		}
		.go {
			margin-top: 32px;
		}
	}
	@media (max-width: 480px) {
		.frame {
			padding: max(40px, calc(env(safe-area-inset-top) + 16px)) max(16px, env(safe-area-inset-right))
				max(32px, calc(env(safe-area-inset-bottom) + 16px)) max(16px, env(safe-area-inset-left));
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.rise5,
		.splash span {
			animation-duration: 0.01s;
			animation-delay: 0s;
		}
	}
</style>
