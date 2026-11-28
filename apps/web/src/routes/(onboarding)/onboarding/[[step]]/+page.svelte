<!--
  /onboarding: Setup, the one flow (agents/build/onboarding.md, "Setup").

  The steps are `ORDER` in setup.svelte.ts: Welcome, Server, You, Your AI,
  this Mac, your phone (the phone first on an iPhone), Chats, Connections,
  then Meet yourself. Server, You and Your AI are required; Meet yourself is
  the close, and the rest can be skipped. Leaving Connections starts the
  server's setup pass, so it runs while the person reaches Meet yourself.
  The founder's letter is not a step: the pair code lasts 20 minutes at most,
  so it waits at Meet yourself as "A note from us", which opens the letter
  as one of the server's default pages.

  A renamed step's old address (`/onboarding/subscription`) is redirected
  by +page.ts before this page draws.

  Every step but Welcome is a sheet on the desk, in the theme's surface, with a watercolor
  along the bottom of the window (setup.css). Along the sheet's top is the
  page bar (SetupBar): back, forward and "Setup / <step>", whose "Setup"
  opens the list of every step with what was chosen in each. Welcome draws
  its own page (StepWelcome): it fills the window, without the bar.

  THE FIRST HALF (Server: finding it and pairing) runs here only before this
  device has a server: on the iPhone and the Mac, whose shells open
  /onboarding from their own copy of the app when unpaired, or in dev with
  `?radio=fake` (prepair.svelte.ts). Anywhere else it is done by design.
  Opened on a device that is already paired, from the list or by its
  address, Server shows the same "Where Virtues runs" page, with a line
  saying this device is paired and Continue in place of "Find my server".

  A DEVICE THAT HAS JUST PAIRED opens on its own step (`OWN_STEP`): the
  connect page sends a phone to `/onboarding?paired` once pairing finishes,
  and pairing here by address does the same on a server whose You and Your
  AI steps are already done. While an earlier step is still open the
  device's step cannot be entered yet, so it lands on the first step still
  open (`resumeAt`), which on a new server is Welcome or You. When every required
  step was already done, the device's step is its whole Setup, and it closes
  on a plain "Open Virtues": Meet yourself belongs to the first Setup on a
  server.

  `/onboarding` alone decides where to begin: the first step still to do,
  which is Welcome on a new server. `/onboarding/{step}` is a step, so a
  reload lands where it left off. Welcome stays in the list once it is done,
  so it can be read again.

  The close is Meet yourself (StepMeet), or the plain close above. The app
  shell holds anyone out while `onboarding_status` is not active, so going
  on into the app releases it first; leaving without that would bounce
  straight back here. Meet yourself releases it on the way out, by Open
  Virtues or by any of its links into the app.
-->
<script lang="ts">
	import { afterNavigate, goto } from "$app/navigation";
	import { page } from "$app/state";
	import { onMount, tick } from "svelte";
	import "$lib/components/setup/setup.css";
	import { isIOS, isMacOS } from "$lib/utils/platform";
	import { setup, isSetupStep, OWN_STEP, type SetupStepId } from "$lib/components/setup/setup.svelte";
	import { prePair } from "$lib/components/setup/prepair.svelte";
	import StepFrame from "$lib/components/setup/StepFrame.svelte";
	import SetupBar from "$lib/components/setup/SetupBar.svelte";
	import Button from "$lib/components/Button.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import StepWelcome from "$lib/components/setup/steps/StepWelcome.svelte";
	import StepServer from "$lib/components/setup/steps/StepServer.svelte";
	import StepNames from "$lib/components/setup/steps/StepNames.svelte";
	import StepMac from "$lib/components/setup/steps/StepMac.svelte";
	import StepPhone from "$lib/components/setup/steps/StepPhone.svelte";
	import StepChats from "$lib/components/setup/steps/StepChats.svelte";
	import StepMore from "$lib/components/setup/steps/StepMore.svelte";
	import StepAi from "$lib/components/setup/steps/StepAi.svelte";
	import StepMeet from "$lib/components/setup/steps/StepMeet.svelte";
	import { gettingStarted } from "$lib/stores/gettingStarted.svelte";
	import { openApp } from "$lib/stores/appOpening";
	import { getProfile, updateProfile, getSetupState, skipOnboarding } from "$lib/api/client";
	import ServerUnreachable from "./ServerUnreachable.svelte";
	import { bounceTarget, isBounceBack, redirectFor, serverAnswered, startAt } from "./routing";

	let ready = $state(false);
	let unreachable = $state(false);
	/** The close is under way, or done. */
	let closing = $state(false);
	/** The plain close went through: its "Open Virtues" is on screen. */
	let closed = $state(false);
	let entering = $state(false);
	/** A failed close, or a failed open into the app, said until they move on. */
	let closeError = $state<string | null>(null);
	/** The server step keeps its pairing flow through its paired moment,
	 *  after pairing has made this device paired (StepServer's `onpairing`). */
	let holdServer = $state(false);
	/** This device paired to a server whose required steps were all done:
	 *  its own step is the whole of its Setup. */
	let solo = $state(false);

	// `/reconnect` runs on the app's own copy: the phone and the Mac.
	const canDiagnose =
		typeof window !== "undefined" &&
		!!((window as unknown as Record<string, unknown>).__VIRTUES_BACKEND_ORIGIN__ ||
			(window as unknown as Record<string, unknown>).__VIRTUES_MOBILE__);

	const param = $derived(page.params.step ?? null);
	const step = $derived<SetupStepId | null>(isSetupStep(param) ? param : null);
	const current = $derived(setup.steps.find((s) => s.id === step) ?? null);
	/** Welcome draws its own page; every other page sits on the sheet. Until
	 *  the page knows which, it draws neither, so Welcome never opens on an
	 *  empty sheet. */
	const bare = $derived(ready && step === "welcome" && !closed && !unreachable);
	const framed = $derived((ready || unreachable) && !bare);
	/** A bounce back from the app's gate says why; landing on the step it
	 *  sends you to must not clear that. */
	let keepError = false;

	// Arriving on a step, or on the plain close, puts focus on its heading,
	// since the button that brought them here is gone. A step that focused
	// its own field keeps it.
	$effect(() => {
		// Both read on every run, so a change to either moves focus.
		const on = [step, closed];
		if (!ready || !on.some(Boolean)) return;
		void tick().then(() => {
			// The bar's back and forward stay on screen from step to step, so
			// focus left on them moves to the new step's heading too.
			const a = document.activeElement;
			if (a && a !== document.body && !a.closest(".setup-bar")) return;
			const h = document.querySelector<HTMLElement>("main h1");
			if (!h) return;
			if (!h.hasAttribute("tabindex")) h.setAttribute("tabindex", "-1");
			h.focus({ preventScroll: true });
		});
	});

	$effect(() => {
		void step;
		if (keepError) {
			keepError = false;
			return;
		}
		closeError = null;
	});

	onMount(() => {
		void (async () => {
			// No server yet: the first half runs here, and there is nothing
			// to reach until it pairs.
			if (prePair.active) {
				ready = true;
				route();
				return;
			}
			await setup.refresh();
			if (!serverAnswered(gettingStarted)) {
				unreachable = true;
				return;
			}
			// The connect page's hand-off after pairing: `?paired`, or the
			// address a shell built before the device steps were split sends.
			if (param === "connections" || page.url.searchParams.has("paired")) {
				solo = setup.requiredDone;
				await goto(`/onboarding/${OWN_STEP}`, { replaceState: true });
			}
			void captureTimezone();
			ready = true;
			route();
		})();
	});

	// A step in the URL that cannot be entered yet (typed, or a stale link)
	// goes to where setup actually stands; an unknown one to the start.
	$effect(() => {
		if (!ready || closing) return;
		const to = redirectFor(param, step ? current : null, setup.resumeAt);
		if (to) void goto(to, { replaceState: true });
	});

	function route() {
		if (step) return;
		const start = startAt(setup.resumeAt);
		if (start === "finish") void finish();
		else void goto(start.to, { replaceState: true });
	}

	// The server's home zone, from this browser, where the server has none or
	// reads UTC (a datacenter box). A real appliance keeps its own. The You
	// step refines it with a city. See agents/record/timezone-model.md.
	async function captureTimezone() {
		try {
			const tz = Intl.DateTimeFormat().resolvedOptions().timeZone;
			if (!tz) return;
			const p = await getProfile();
			if (!p.home_timezone || p.home_timezone === "UTC") {
				if (p.home_timezone !== tz) await updateProfile({ home_timezone: tz });
			}
		} catch {
			/* non-essential */
		}
	}

	function go(id: SetupStepId) {
		void goto(`/onboarding/${id}`);
	}

	/** On to the next step still to do. Steps already done are passed over:
	 *  in the web app Server always is, and AI connected before pairing is
	 *  too. Any earlier step can still be opened from the list. */
	async function advance(from: SetupStepId) {
		if (solo && from === OWN_STEP) return finish();
		await setup.refresh();
		const steps = setup.steps;
		const i = steps.findIndex((s) => s.id === from);
		const next = steps.slice(i + 1).find((s) => s.status !== "done");
		if (next) go(next.id);
		else await finish();
	}

	/**
	 * Paired by address and code: wait for the server to answer here (this
	 * device's connection to it is seconds old), then go on. A new server
	 * goes to You, and one with no AI yet to Your AI, since every device
	 * step comes after it. A server that is already set up still gives this
	 * device its own step, for its permissions. A server that never answers
	 * reloads into Setup, which says it can't reach it.
	 */
	async function pairedByAddress() {
		const until = Date.now() + 60_000;
		for (;;) {
			await setup.refresh();
			if (serverAnswered(gettingStarted)) break;
			if (Date.now() > until) {
				location.replace("/onboarding");
				return;
			}
			await new Promise((r) => setTimeout(r, 1500));
		}
		if (setup.status("names") === "open") {
			await goto("/onboarding/names");
		} else if (setup.status("ai") === "open") {
			await goto("/onboarding/ai");
		} else {
			solo = setup.requiredDone;
			await goto(`/onboarding/${OWN_STEP}`);
		}
		holdServer = false;
	}

	/** Release the app shell's gate. False, with the reason said, when the
	 *  server didn't take it: opening the app anyway only bounces back here,
	 *  onto this same page with nothing to press. */
	async function release(): Promise<boolean> {
		try {
			const s = await getSetupState();
			// `active` is what the gate lets through, whatever else is true.
			if (s.onboarding_status !== "active") await skipOnboarding(true);
			return true;
		} catch {
			closeError = "Your server couldn't finish Setup. Check your connection, then try again.";
			return false;
		}
	}

	/** The plain close: release the gate, then offer the app. */
	async function finish() {
		if (closing) return;
		closing = true;
		closeError = null;
		if (await release()) closed = true;
		else closing = false;
	}

	/** Into the app at `to`: from the plain close, whose gate is already
	 *  released, or from Meet yourself, which releases it on the way out. */
	async function enter(to = "/chat") {
		if (entering) return;
		entering = true;
		closeError = null;
		if (!closed) {
			closing = true;
			if (!(await release())) {
				closing = false;
				entering = false;
				return;
			}
			setup.pass("meet");
		}
		try {
			await openApp(to);
		} catch (e) {
			// A failed open leaves the way in pressable, with the reason.
			console.error("[setup] opening the app failed", e);
			entering = false;
			closing = closed;
			closeError = "Virtues couldn't open. Try again.";
		}
	}

	// The app's gate can still send the close back here (the server changed
	// its mind between the two reads). This page is reused, not remounted, so
	// it has to leave the close itself.
	/** Said after a bounce. The "Try again" link after it says the rest; on
	 *  Meet yourself, which has no link, the page adds it in words. */
	const BOUNCED = "Your server still has Setup open.";
	afterNavigate((nav) => {
		if (!isBounceBack(closing, nav)) return;
		closing = false;
		closed = false;
		entering = false;
		closeError = BOUNCED;
		// Bounced to bare /onboarding: stand on the step still open. (Not
		// `route()`, which would close again and loop.)
		const to = bounceTarget(step, setup.resumeAt);
		if (to) {
			keepError = true;
			void goto(to, { replaceState: true });
		}
	});
</script>

<svelte:head>
	<title>Setup</title>
</svelte:head>

{#if isMacOS && !isIOS}<div class="setup-drag" data-tauri-drag-region aria-hidden="true"></div>{/if}

<div class="setup" class:setup-bare={!framed} class:setup-framed={framed}>
	{#if framed}
		<!-- The watercolor stands along the bottom of the window and shows in
		     the frame around the sheet. -->
		<img class="setup-scene" src="/onboarding/ridgelines.webp" alt="" aria-hidden="true" />
	{/if}
	<div class={framed ? "setup-sheet" : "setup-plain"}>
	{#if ready && step && step !== "welcome" && !closed && !unreachable}
		<!-- Out of reach while Setup closes, like the step, so a click can't
		     read as a bounce back from the app. -->
		<div class="setup-bar-holder" inert={closing}>
			<SetupBar steps={setup.steps} current={step} ongo={go} />
		</div>
	{/if}
	<div class={framed ? "setup-body" : "setup-plain"}>
	{#if unreachable}
		<main>
			<ServerUnreachable {canDiagnose} />
		</main>
	{:else if closed}
		<main>
			<StepFrame title="This device is set up">
				{#snippet actions()}
					<Button onclick={() => enter()} disabled={entering}>Open Virtues</Button>
				{/snippet}
			</StepFrame>
		</main>
	{:else if ready && step}
		<main inert={closing}>
			{#if step === "welcome"}
				<StepWelcome
					onbegin={() => {
						setup.pass("welcome");
						void advance("welcome");
					}}
				/>
			{:else if step === "server"}
				<StepServer
					paired={!prePair.active && !holdServer}
					oncontinue={() => advance("server")}
					onpairing={() => (holdServer = true)}
					onpaired={pairedByAddress}
				/>
			{:else if step === "names"}
				<StepNames onnext={() => advance("names")} />
			{:else if step === "mac"}
				<StepMac onnext={() => advance("mac")} />
			{:else if step === "phone"}
				<StepPhone onnext={() => advance("phone")} />
			{:else if step === "chats"}
				<StepChats onnext={() => advance("chats")} />
			{:else if step === "more"}
				<StepMore onnext={() => advance("more")} />
			{:else if step === "ai"}
				<StepAi onnext={() => advance("ai")} />
			{:else if step === "meet" && current?.reachable}
				<!-- Only once it can be entered: opening it starts the server's
				     one-time setup pass, and a typed /onboarding/meet before the
				     devices are in would spend that pass on a server with little
				     to read. The effect above moves an early visit on. -->
				<StepMeet onenter={enter} {entering} />
			{/if}
		</main>
	{/if}
	</div>

	{#if closeError}
		<p role="alert">
			{closeError}
			{#if !closed && step !== "meet"}<TextAction inline onclick={finish}>Try again</TextAction>{:else if closeError === BOUNCED}Try again.{/if}
		</p>
	{/if}
	</div>
</div>
