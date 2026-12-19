<!--
	Welcome, Setup's first step: "What brings you here?"

	On a computer with no server yet (`prePair.active`, and the route gave
	`onconnect`), the step first asks "How do you want to start?" with two
	rows. "Connect to my server" is for a server that already runs, and goes
	to pairing (`onconnect`). "Install Virtues" goes on to the question, whose
	Back returns to the two rows. A computer that has a server, and a phone,
	which opens on pairing, go straight to the question. A phone never gets
	the two rows: it can never be the server, so it has nothing to install.

	Until Welcome is passed on this device it opens with "Welcome to
	Virtues" in the middle of the window. That lifts away, the first question
	on screen rises in its place and moves up to its spot at the top left,
	and the rest arrives under it. Read again later (Welcome already passed),
	or with reduced motion, the page is simply there. The question after the
	two rows arrives at once, without the opening.

	The five answers are Setup's one picker (SetupChoices), as on every step
	that asks for a choice. Each is a native radio, so the arrow keys move
	between them. The pick turns the sheet's pieces
	into a picture of that answer (WelcomeSheet.svelte). It is the profile's
	`start_with` ($lib/settings/startWith). It waits on this device until a
	server takes it, which before pairing is once this device has one
	(`setup.setStartWith`). It orders Meet yourself. It is optional: Begin
	works with nothing picked.

	Welcome follows the app's light or dark theme, like every step after it.
	Its sheet draws only with theme tokens, and its shadows are black in both.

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
	import { onMount, untrack } from "svelte";
	import { PLAN_PRICE } from "$lib/settings/plan";
	import Button from "$lib/components/Button.svelte";
	import SetupChoices from "../SetupChoices.svelte";
	import WelcomeSheet from "../welcome/WelcomeSheet.svelte";
	import { SHEET_H } from "../welcome/life";
	import { START_WITH, type StartWith } from "$lib/settings/startWith";
	import Icon from "$lib/components/Icon.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import { openExternal } from "$lib/tauri/bridge";
	import { setup } from "../setup.svelte";
	import { prePair } from "../prepair.svelte";
	import { isIOS, isMacOS, isPhoneBrowser } from "$lib/utils/platform";

	interface Props {
		onbegin: () => void;
		/** Pair with a server that already runs. Given, on a computer with
		 *  no server yet, the step opens on the two ways to start. */
		onconnect?: () => void;
	}

	let { onbegin, onconnect }: Props = $props();

	const reduced = typeof window !== "undefined" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
	/** The opening plays until Welcome is passed on this device. */
	const intro = !setup.passed("welcome") && !reduced;
	/** The two ways to start come first, on a computer with no server. */
	const fork = $derived(!!onconnect && prePair.active && !isIOS && !isPhoneBrowser);
	/** The question "What brings you here?" is on screen. */
	let asking = $state(untrack(() => !fork));
	/** When the line under the first heading arrives, in seconds. Nothing
	 *  waits once the opening has played. */
	let T = $state(intro ? 3.55 : 0);
	const here = isMacOS ? "this Mac" : "this computer";

	/** On from the two ways to start, to the question. */
	function install() {
		T = 0;
		asking = true;
	}

	/** How to choose and set up a computer for the server, in the browser. */
	const INSTALL_GUIDE = "https://virtues.com/docs/setup/prerequisites";
	function openInstallGuide(e: MouseEvent) {
		e.preventDefault();
		void openExternal(INSTALL_GUIDE);
	}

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

	/** The frame and the heading on screen: the two ways to start, or the
	 *  question. The opening plays on the first. */
	let frame = $state<HTMLElement>();
	let heading = $state<HTMLElement>();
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
		if (!frame || !heading) {
			held = false;
			shown = true;
			return;
		}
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
				{ duration: 1400, delay: 2250, fill: "backwards" },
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
		threads: "your projects",
		numbers: "your numbers",
	};
	const goLine = $derived(
		pick && STARTS[pick] ? `About 10 minutes. You start with ${STARTS[pick]}.` : "About 10 minutes",
	);
</script>

<svelte:window bind:innerWidth />

<div class="welcome">
	{#if intro}
		<div class="splash" aria-hidden="true"><span>Welcome to Virtues</span></div>
	{/if}

	{#if !asking}
	<div class="frame frame-start" bind:this={frame}>
		<section class="start" aria-labelledby="welcome-start">
			<span class="start-mark rise5" style:--d={s(T)} aria-hidden="true">∴</span>
			<h1 id="welcome-start" bind:this={heading} style:opacity={held ? 0 : null}>How do you want to start?</h1>
			<p class="start-lead rise5" style:--d={s(T)}>Virtues runs on a server you own, and {here} connects to it.</p>
			<nav class="start-ways rise5" style:--d={s(T + 0.1)} aria-label="Ways to start" inert={!shown}>
				<button type="button" class="start-row" onclick={() => onconnect?.()}>
					<span class="start-icon"><Icon icon="mynaui:link" width="20" height="20" /></span>
					<span class="start-text">
						<span class="start-title">Connect to my server<span class="start-tag">Recommended</span></span>
						<span class="start-line">Virtues already runs on a computer of yours. Pair {here} with it.</span>
					</span>
					<span class="start-time">About 2 minutes</span>
					<Icon icon="mynaui:chevron-right" width="16" height="16" class="start-chev" />
				</button>
				<button type="button" class="start-row" onclick={install}>
					<span class="start-icon"><Icon icon="mynaui:servers" width="20" height="20" /></span>
					<span class="start-text">
						<span class="start-title">Install Virtues</span>
						<span class="start-line">You don't have a server yet. Set one up on a mini computer, or on {here} for now.</span>
					</span>
					<span class="start-time">About 10 minutes</span>
					<Icon icon="mynaui:chevron-right" width="16" height="16" class="start-chev" />
				</button>
			</nav>
			<p class="start-foot rise5" style:--d={s(T + 0.2)}>
				No server yet? <a href={INSTALL_GUIDE} onclick={openInstallGuide}>Read how to set one up</a>
			</p>
		</section>
	</div>
	{:else}
	<div class="frame" class:frame-after={fork} bind:this={frame} bind:clientHeight={frameH}>
		<h1 id="welcome-question" bind:this={heading} bind:clientHeight={headH} style:opacity={held ? 0 : null}>What brings you here?</h1>

		<p class="note rise5" style:--d={s(T)} bind:clientHeight={noteH}>You get all of Virtues either way. Use the AI you already pay for, or ours for {PLAN_PRICE}.</p>

		<div class="sheet-area" inert={!shown}>
			<WelcomeSheet {pick} {prev} at={T + 0.15} pictureAt={chosen ? 0 : T + 0.65} maxHeight={sheetMax} />
		</div>

		<div class="answers" bind:clientHeight={answersH}>
			<div class="opts rise5" style:--d={s(T + 0.1)} inert={!shown}>
				<SetupChoices label="What brings you here?" name="start-with" choices={START_WITH} value={pick} onchange={(id) => choose(id as StartWith)} />
			</div>

			<div class="go rise5" style:--d={s(T + 0.4)} inert={!shown}>
				{#if fork}<TextAction quiet onclick={() => (asking = false)}>Back</TextAction>{/if}
				<Button onclick={onbegin}>Begin Setup</Button>
				<span class="go-time">{goLine}</span>
			</div>
		</div>
	</div>
	{/if}
</div>

<style>
	.welcome {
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
		/* A full title, larger than other steps' (setup.css). */
		font-size: 48px;
		line-height: 56px;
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

	/* The two ways to start: one column, as wide as a step's, level with
	   where the steps' titles start (setup.css, --setup-column-left). */
	.frame-start {
		display: block;
		padding-top: 120px;
		padding-left: calc(240px + 72px - 12px);
	}
	.start {
		display: flex;
		flex-direction: column;
		max-width: 640px;
	}
	.start-mark {
		height: 28px;
		margin-bottom: 28px;
		font-family: var(--font-serif);
		font-size: 28px;
		line-height: 28px;
	}
	.frame-start h1 {
		justify-self: auto;
		align-self: flex-start;
	}
	.start-lead {
		margin: 8px 0 0;
		font-size: var(--text-body);
		line-height: 24px;
		color: var(--color-foreground-muted);
	}
	.start-ways {
		display: flex;
		flex-direction: column;
		margin-top: 40px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		overflow: hidden;
	}
	.start-row {
		display: flex;
		align-items: center;
		gap: 16px;
		padding: 20px;
		border: 0;
		background: none;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
		transition: background-color 150ms var(--ease-premium);
	}
	.start-row + .start-row {
		border-top: 1px solid var(--color-border-subtle);
	}
	.start-row:hover {
		background: color-mix(in srgb, var(--color-foreground) 4%, transparent);
	}
	.start-row:active {
		background: color-mix(in srgb, var(--color-foreground) 7%, transparent);
	}
	.start-icon {
		flex: none;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 40px;
		height: 40px;
		border-radius: var(--radius-lg);
		border: 1px solid var(--color-border);
		color: var(--color-foreground-muted);
	}
	.start-text {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.start-title {
		font-family: var(--font-serif);
		font-size: 22px;
		line-height: 26px;
	}
	.start-tag {
		margin-left: 8px;
		padding: 0 8px;
		border-radius: var(--radius-full);
		background: color-mix(in srgb, var(--color-primary) 14%, transparent);
		color: var(--color-primary);
		font-family: var(--font-sans);
		font-size: var(--text-caption);
		line-height: 20px;
		vertical-align: 3px;
	}
	.start-line {
		font-size: var(--text-small);
		line-height: 19px;
		color: var(--color-foreground-muted);
		text-wrap: pretty;
	}
	.start-time {
		flex: none;
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
	}
	.start-row :global(.start-chev) {
		flex: none;
		color: var(--color-foreground-subtle);
		transition: transform 150ms var(--ease-premium);
	}
	.start-row:hover :global(.start-chev) {
		transform: translateX(2px);
	}
	.start-foot {
		margin: 16px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.start-foot a {
		color: var(--color-foreground);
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
		font-size: 48px;
		line-height: 56px;
		animation:
			rise 0.8s var(--ease-premium) 0.1s both,
			liftout 0.35s var(--ease-exit) 1.8s forwards;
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
		.frame.frame-start {
			padding-left: 48px;
		}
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
		.frame.frame-start {
			padding-left: max(24px, calc(env(safe-area-inset-left) + 16px));
		}
		.start-time {
			display: none;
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
