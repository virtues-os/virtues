<!--
  /onboarding: Setup, the one flow (agents/build/onboarding.md, "Setup").

  The steps are `ORDER` in setup.svelte.ts: Welcome, Server, Look, Your
  AI, this Mac, your phone (the phone first on an iPhone), Your accounts,
  Your AI chats, Meet the assistant, then Meet yourself. Server, Your AI
  and Meet the assistant are required; the rest can be skipped. Meet
  yourself starts the server's setup pass, and from it "Open Virtues" goes
  into the app. The founder's letter is not part of Setup: it waits in
  Pages, as one of the server's default pages.

  A renamed step's old address (`/onboarding/subscription`) is redirected
  by +page.ts before this page draws.

  The window is the app's: the desk, and a page standing on it. Server
  through Meet the assistant have the sidebar on the desk beside the page
  (SetupSide), listing those steps with what was said in each, and the step
  on screen marked by one fill that glides from row to row. The screens
  that are not steps (waiting on another device, the plain close, an
  unreachable server) are the page alone, with "Setup" and the step named
  along its top. Welcome and Meet yourself draw their own pages
  (StepWelcome, StepMeet), each filling the window.

  PAIRING WITH A SERVER THAT RUNS is its own short path, "Pair this Mac":
  Welcome's "Connect to my server" (or the sidebar's "Connect to my server
  instead" on Server) opens Server on finding it (`/onboarding/server?connect`,
  StepServer's `via` "connect"), and a device that joins a Setup goes on to
  its own step. Both are the page alone, "1 of 2" and "2 of 2".
  Every framed step but Server offers Back to the step before it, as the
  first of its ways on (StepFrame's `setBack`); Server's phases draw their
  own.

  THE FIRST HALF (Server: finding it and pairing) runs here only before this
  device has a server: on the iPhone and the Mac, whose shells open
  /onboarding from their own copy of the app when unpaired, or in dev with
  `?radio=fake` (prepair.svelte.ts). Anywhere else it is done by design.
  Opened on a device that is already paired, from the list or by its
  address, Server shows the same "Where Virtues runs" page, with a line
  saying this device is paired and Continue in place of "Find my server".

  A DEVICE THAT HAS JUST PAIRED opens on its own step (`OWN_STEP`): the
  connect page sends a phone to `/onboarding?paired` once pairing finishes,
  and pairing here by address does the same on a server whose Look and
  Your AI steps are already done. While an earlier step is still open the
  device's step cannot be entered yet, so it lands on the first step still
  open (`resumeAt`), which on a new server is Welcome or Look.

  A DEVICE THAT JOINS a Setup under way on another device (`joinsSetup`:
  another app of yours is already paired to the server) sets up only its
  own step, and closes on a plain "Open Virtues": Meet yourself belongs to
  the device running the owner's Setup. Setup remembers this per
  pairing, so a relaunch mid-step still knows. While Your AI is still open
  on the other device, a joining device waits on "Setup is open on another
  device", since its own step comes after it (`ownStepReady`). Its close never
  releases the server's gate, which would let the other device skip Meet
  yourself; this device alone goes in (`finishJoined`, read by the app's
  gate).

  SETTINGS' "Run the introduction again" opens `/onboarding/welcome?replay`.
  The walk then shows every step in order, done or not (`nextStep`), and
  closes the server's Setup at the end, whichever device runs it.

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
	import { onMount, tick, type Component } from "svelte";
	import { fade } from "svelte/transition";
	import { loadRenderer, type DrawnProps } from "$lib/backgrounds/renderers";
	import { reducedMotion } from "$lib/stores/motion.svelte";
	import "$lib/components/setup/setup.css";
	import { isIOS, isIPad, isMacOS, isPhoneBrowser } from "$lib/utils/platform";
	import {
		setup,
		isSetupStep,
		joinsSetup,
		ORDER,
		OWN_STEP,
		SIDE_GROUPS,
		SIDE_STEPS,
		type SetupStepId,
	} from "$lib/components/setup/setup.svelte";
	import { background } from "$lib/stores/background.svelte";
	import { prePair } from "$lib/components/setup/prepair.svelte";
	import StepFrame, { setBack } from "$lib/components/setup/StepFrame.svelte";
	import SetupSide from "$lib/components/setup/SetupSide.svelte";
	import Button from "$lib/components/Button.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import StepWelcome from "$lib/components/setup/steps/StepWelcome.svelte";
	import StepServer from "$lib/components/setup/steps/StepServer.svelte";
	import StepNames from "$lib/components/setup/steps/StepNames.svelte";
	import StepLook from "$lib/components/setup/steps/StepLook.svelte";
	import StepMac from "$lib/components/setup/steps/StepMac.svelte";
	import StepPhone from "$lib/components/setup/steps/StepPhone.svelte";
	import StepChats from "$lib/components/setup/steps/StepChats.svelte";
	import StepMore from "$lib/components/setup/steps/StepMore.svelte";
	import StepAi from "$lib/components/setup/steps/StepAi.svelte";
	import StepMeet from "$lib/components/setup/steps/StepMeet.svelte";
	import { gettingStarted } from "$lib/stores/gettingStarted.svelte";
	import { openApp } from "$lib/stores/appOpening";
	import { getProfile, updateProfile, getSetupState, skipOnboarding } from "$lib/api/client";
	import { boxBelowFloor } from "$lib/boxApi";
	import ServerUnreachable from "./ServerUnreachable.svelte";
	import { bounceTarget, isBounceBack, nextStep, redirectFor, serverAnswered, startAt } from "./routing";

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
	/** "Check again" on the waiting page is reading the server. */
	let checking = $state(false);
	/** Which path the Server step is on (StepServer's `via`). */
	let serverVia = $state<"install" | "connect">("install");
	let serverStep = $state<ReturnType<typeof StepServer> | null>(null);
	/** The device in hand, as the pairing path names it. */
	const thisDevice = isIOS ? (isIPad ? "this iPad" : "this iPhone") : isMacOS ? "this Mac" : "this device";
	/** What a joining device finds already there, on its last page: the
	 *  server it paired with, the other apps on it, and the assistant. A
	 *  loopback address says nothing to the person, so it is left out. */
	const joinedRows = $derived.by(() => {
		const rows: { label: string; value: string }[] = [];
		const at = prePair.pairedAt;
		if (at && !/^(localhost|127\.|\[::1\])/.test(at)) rows.push({ label: "Server", value: at });
		const others = setup.devices
			.filter((d) => !d.is_current && (d.kind === "mobile_app" || d.kind === "desktop_app"))
			.map((d) => d.label);
		if (others.length) {
			rows.push({ label: "Also paired", value: new Intl.ListFormat("en-US", { type: "conjunction" }).format(others) });
		}
		rows.push({ label: "Assistant", value: setup.assistantName });
		return rows;
	});

	// `/reconnect` runs on the app's own copy: the phone and the Mac.
	const canDiagnose =
		typeof window !== "undefined" &&
		!!((window as unknown as Record<string, unknown>).__VIRTUES_BACKEND_ORIGIN__ ||
			(window as unknown as Record<string, unknown>).__VIRTUES_MOBILE__);

	const param = $derived(page.params.step ?? null);
	const step = $derived<SetupStepId | null>(isSetupStep(param) ? param : null);
	const current = $derived(setup.steps.find((s) => s.id === step) ?? null);
	/** Welcome and Meet yourself draw their own pages; every other page
	 *  sits on the sheet. Until the page knows which, it draws neither, so
	 *  neither opens on an empty sheet. */
	const bare = $derived(ready && (step === "welcome" || step === "meet") && !closed && !unreachable);
	/** This device joined a Setup whose Your AI is still open on the device
	 *  running it. */
	const waiting = $derived(ready && !step && !closed && !unreachable && setup.joining && !setup.ownStepReady);
	const framed = $derived((ready || unreachable) && !bare);
	/** Pairing with a server that runs: finding it, then this device's own
	 *  step when it joined a Setup. */
	const pairing = $derived(
		step === "server" ? serverVia === "connect" : setup.joining && step === OWN_STEP,
	);
	/** On Look, a gradient picked as the background fills the window
	 *  behind the page, which turns to glass, so the pick shows at once. */
	const ground = $derived.by(() => {
		if (!framed || step !== "look") return null;
		const s = background.shown;
		return s.kind === "drawn" && s.renderer === "gradient" ? s : null;
	});
	let GroundField = $state<Component<DrawnProps> | null>(null);
	$effect(() => {
		if (ground && !GroundField) void loadRenderer("gradient").then((c) => (GroundField = c));
	});
	/** A gradient left behind stays whole while the next one fades in over it. */
	const hold = (_: Element, { duration }: { duration: number }) => ({ duration, css: () => "" });
	const ms = (n: number) => (reducedMotion() ? 0 : n);
	/** The sidebar stands beside the steps it lists, off the pairing path. */
	const sided = $derived(
		framed && !!step && SIDE_STEPS.includes(step) && !pairing && !closed && !waiting && !unreachable,
	);
	/** What the top of the page names: "Setup" and the step, with how far
	 *  along its group is, which shows on a narrow window, where the sidebar
	 *  doesn't fit. */
	const crumb = $derived.by(() => {
		if (!current) return null;
		if (pairing) return { root: `Pair ${thisDevice}`, label: "", of: step === "server" ? "1 of 2" : "2 of 2" };
		if (current.id === "meet") return { root: "Setup", label: "", of: "" };
		const g = SIDE_GROUPS.find((x) => x.ids.includes(current.id));
		const at = g ? g.ids.indexOf(current.id) : -1;
		return { root: "Setup", label: current.label, of: g && g.ids.length > 1 ? `${at + 1} of ${g.ids.length}` : "" };
	});
	/** Back from a framed step: the step before it. None on Server, whose
	 *  phases draw their own, on a device joining another's Setup, which
	 *  sets up only its own step, or while Setup closes. */
	const back = $derived.by(() => {
		if (!step || step === "server" || closing || setup.joining || !ready) return null;
		const at = setup.steps.findIndex((s) => s.id === step);
		const prev = at > 0 ? setup.steps[at - 1] : null;
		if (!prev || prev.id === "welcome") return null;
		const id = prev.id;
		return () => go(id);
	});
	setBack({
		get to() {
			return back;
		},
	});
	// Your AI is where a new server's account starts paying, which is what
	// lets it download background styles. The first step after it lists the
	// styles again, so Watercolors picked on Look (the app's starter part)
	// starts downloading whole during Setup (`#completeStarter`).
	let relistedAfterAi = false;
	$effect(() => {
		if (relistedAfterAi || !step || ORDER.indexOf(step) <= ORDER.indexOf("ai")) return;
		relistedAfterAi = true;
		void background.refresh();
	});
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
			// The sidebar stays on screen from step to step, so focus left on
			// one of its rows moves to the new step's heading too.
			const a = document.activeElement;
			if (a && a !== document.body && !a.closest(".setup-side")) return;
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
				// A phone that launches with no server lands on connecting to
				// one, whichever step its start address names: the app opens
				// on Welcome, and a phone is nearly always joining a server
				// someone already answered Welcome's question on. This runs
				// once, at launch, so Welcome can still be opened from the list.
				if ((isIOS || isPhoneBrowser) && (!step || step === "welcome")) {
					await goto("/onboarding/server", { replaceState: true });
					ready = true;
					return;
				}
				ready = true;
				route();
				return;
			}
			await setup.refresh();
			if (!serverAnswered(gettingStarted)) {
				unreachable = true;
				return;
			}
			// Settings asked for the whole walk again.
			if (page.url.searchParams.has("replay")) {
				setup.startReplay();
				await goto(page.url.pathname, { replaceState: true });
			}
			// The connect page's hand-off after pairing: `?paired`, or the
			// address a shell built before the device steps were split sends.
			if (param === "connections" || page.url.searchParams.has("paired")) {
				setup.arrive(joinsSetup(setup.devices));
				await goto(ownStepOrWait(), { replaceState: true });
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

	/** A joining device's place: its own step once the other device is past
	 *  the required steps, the waiting page before. Anyone else's own step,
	 *  which moves on to the first step still open while it can't be entered. */
	function ownStepOrWait(): string {
		return setup.joining && !setup.ownStepReady ? "/onboarding" : `/onboarding/${OWN_STEP}`;
	}

	function route() {
		if (step) return;
		if (setup.joining) {
			if (setup.ownStepReady) void goto(`/onboarding/${OWN_STEP}`, { replaceState: true });
			return;
		}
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

	/** On to the next step (`nextStep`). Any earlier step can still be
	 *  opened from the sidebar. A joining device closes after its own step,
	 *  and Setup closes when nothing is left. */
	async function advance(from: SetupStepId) {
		if (setup.joining && from === OWN_STEP) return finish();
		await setup.refresh();
		const next = nextStep(setup.steps, from, setup.replaying);
		if (next) go(next);
		else await finish();
	}

	// While this device waits on the other one, it reads the server every
	// few seconds and goes on to its own step once it can.
	$effect(() => {
		if (!waiting) return;
		const t = setInterval(() => document.visibilityState === "visible" && void checkAgain(), 5000);
		return () => clearInterval(t);
	});

	async function checkAgain() {
		if (checking) return;
		checking = true;
		try {
			await setup.refresh();
			if (setup.ownStepReady) await goto(`/onboarding/${OWN_STEP}`, { replaceState: true });
		} finally {
			checking = false;
		}
	}

	/** The other device was set aside: this one runs the owner's Setup. */
	function setUpHere() {
		setup.leaveJoined();
		const start = startAt(setup.resumeAt);
		if (start === "finish") void finish();
		else void goto(start.to, { replaceState: true });
	}

	/**
	 * Paired by address and code: wait for the server to answer here (this
	 * device's connection to it is seconds old), then go on. A new server
	 * goes to Look, and one with no AI yet to Your AI, since every device
	 * step comes after it. A server that is already set up still gives this
	 * device its own step, for its permissions. A server that never answers
	 * reloads into Setup, which says it can't reach it. Each read is cut off
	 * after five seconds: a connection that accepts the request and never
	 * answers would otherwise hold the page on "paired" with nothing to
	 * press, past the minute. One below this app's
	 * floor goes to "Your server needs an update", as the layout sends a
	 * device paired before it opened Setup.
	 */
	/** The ∴ a typed code gathered into, in the window's coordinates, and
	 *  once the next step is open, where the sidebar draws its own ∴. */
	let flight = $state<{ x: number; y: number; to: { x: number; y: number; scale: number; color: string } | null } | null>(null);
	/** How long the ∴ takes to reach the sidebar. */
	const FLY_MS = 760;
	/** Fly the ∴ to the sidebar's, which the window opens beside it. With no
	 *  sidebar (a phone) it fades where it is. */
	async function land() {
		await tick();
		// The sidebar can take a few frames to draw beside the next step.
		let mark: SVGElement | null = null;
		for (let i = 0; i < 10 && !mark; i++) {
			mark = document.querySelector<SVGElement>(".setup-side .side-mark");
			if (!mark) await new Promise((r) => requestAnimationFrame(r));
		}
		if (!flight) return;
		const r = mark?.getBoundingClientRect();
		// A narrow window hides the sidebar: no ∴ to fly to.
		if (!mark || !r || r.width === 0) {
			flight = null;
			return;
		}
		flight.to = { x: r.left + r.width / 2, y: r.top + r.height / 2, scale: r.width / 40, color: getComputedStyle(mark).color };
		setTimeout(() => (flight = null), FLY_MS);
	}

	async function pairedByAddress(at?: { x: number; y: number }) {
		if (at) flight = { ...at, to: null };
		const until = Date.now() + 60_000;
		for (;;) {
			await Promise.race([setup.refresh(), new Promise((r) => setTimeout(r, 5000))]);
			if (serverAnswered(gettingStarted)) break;
			if (Date.now() > until) {
				location.replace("/onboarding");
				return;
			}
			await new Promise((r) => setTimeout(r, 1500));
		}
		if (await boxBelowFloor()) {
			location.replace("/server-update");
			return;
		}
		setup.arrive(joinsSetup(setup.devices));
		if (setup.joining) {
			await goto(ownStepOrWait());
		} else if (setup.status("look") === "open") {
			await goto("/onboarding/look");
		} else if (setup.status("ai") === "open") {
			await goto("/onboarding/ai");
		} else {
			await goto(`/onboarding/${OWN_STEP}`);
		}
		holdServer = false;
		if (flight) void land();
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

	/** The plain close: release the gate, then offer the app. A joining
	 *  device leaves the server's gate to the device running Setup and lets
	 *  only itself in. */
	async function finish() {
		if (closing) return;
		closing = true;
		closeError = null;
		if (setup.joining) {
			setup.finishJoined();
			closed = true;
			return;
		}
		if (await release()) {
			setup.endReplay();
			closed = true;
		} else closing = false;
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
			setup.endReplay();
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

{#if flight}
	<svg
		class="setup-fly"
		class:setup-fly-go={!!flight.to}
		style:left="{flight.x}px"
		style:top="{flight.y}px"
		style:fill={flight.to?.color}
		style:transform={flight.to ? `translate(${flight.to.x - flight.x}px, ${flight.to.y - flight.y}px) scale(${flight.to.scale})` : undefined}
		style:transition-duration="{FLY_MS}ms"
		aria-hidden="true"
		viewBox="0 0 24 24"><circle cx="12" cy="6" r="2.2" /><circle cx="5.5" cy="17.5" r="2.2" /><circle cx="18.5" cy="17.5" r="2.2" /></svg
	>
{/if}

<div class="setup" class:setup-bare={!framed} class:setup-framed={framed} class:setup-sided={sided} class:setup-mac={isMacOS && !isIOS} class:setup-lit={!!ground} class:setup-flying={!!flight}>
	{#if ground && GroundField}
		<div class="setup-ground" aria-hidden="true" transition:fade={{ duration: ms(900) }}>
			{#key ground.key}
				<div class="setup-ground-layer" in:fade={{ duration: ms(600) }} out:hold={{ duration: ms(600) }}>
					<GroundField params={ground.params} appearance={background.appearance} />
				</div>
			{/key}
		</div>
	{/if}
	{#if sided && step}
		<!-- Out of reach while Setup closes, like the step, so a click can't
		     read as a bounce back from the app. -->
		<div inert={closing}>
			<SetupSide
				steps={setup.steps}
				current={step}
				ongo={go}
				foot={step === "server" && prePair.active && !isIOS && !isPhoneBrowser
					? { label: "Connect to my server instead", icon: "mynaui:link", onclick: () => serverStep?.pairInstead() }
					: undefined}
			/>
		</div>
	{/if}
	<div class={framed ? "setup-sheet" : "setup-plain"}>
	{#if framed}
		<header class="setup-head" data-tauri-drag-region>
			<span class="setup-crumb" data-tauri-drag-region>
				{#if crumb && !closed && !waiting && !unreachable}
					<span class:setup-crumb-here={!crumb.label}>{crumb.root}</span>
					{#if crumb.label}<span class="setup-crumb-sep" aria-hidden="true">›</span><span class="setup-crumb-here">{crumb.label}</span>{/if}
					{#if crumb.of}<span class="setup-crumb-of">{crumb.of}</span>{/if}
				{:else}
					<span>Setup</span>
				{/if}
			</span>
		</header>
	{/if}
	<div class={framed ? "setup-body" : "setup-plain"}>
	{#if unreachable}
		<main>
			<ServerUnreachable {canDiagnose} />
		</main>
	{:else if waiting}
		<main>
			<StepFrame
				title="Setup is open on another device"
				subtitle="Finish Your AI on that device. Then this one goes on to its own step."
			>
				{#snippet actions()}
					<TextAction quiet onclick={setUpHere}>Set up on this device instead</TextAction>
					<Button onclick={checkAgain} loading={checking}>Check again</Button>
				{/snippet}
			</StepFrame>
		</main>
	{:else if closed && setup.joining}
		<main>
			<StepFrame
				title={`${thisDevice.charAt(0).toUpperCase()}${thisDevice.slice(1)} is paired`}
				subtitle="Everything you set up on your other devices is already here."
			>
				<dl class="setup-done">
					{#each joinedRows as r (r.label)}
						<div><dt>{r.label}</dt><dd>{r.value}</dd></div>
					{/each}
				</dl>
				{#snippet actions()}
					<Button onclick={() => enter()} disabled={entering}>Open Virtues</Button>
				{/snippet}
			</StepFrame>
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
					onconnect={() => {
						setup.pass("welcome");
						void goto("/onboarding/server?connect");
					}}
				/>
			{:else if step === "server"}
				<StepServer
					bind:this={serverStep}
					bind:via={serverVia}
					pairFirst={page.url.searchParams.has("connect")}
					onstart={() => go("welcome")}
					paired={!prePair.active && !holdServer}
					oncontinue={() => advance("server")}
					onpairing={() => (holdServer = true)}
					onpaired={pairedByAddress}
				/>
			{:else if step === "names"}
				<StepNames onnext={() => advance("names")} />
			{:else if step === "look"}
				<StepLook onnext={() => advance("look")} />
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
