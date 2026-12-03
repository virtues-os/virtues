<!--
	Meet yourself, the close of Setup. It opens once Your AI is connected.
	Leaving Connections has usually started the server's one-time setup pass
	already; this page asks for it again (POST /api/setup/pass, which is
	idempotent), for a server whose Connections step was settled elsewhere,
	and reads what the pass has made (GET /api/setup/meet), every five
	seconds while it runs.

	Three phases, each filling the window over the same ground (the
	designers' plaster: the theme's background with soft light):
	  - wait (MeetWait): while the pass runs, what your server is making and
	    why, step by step, with the reading rings. A server with the compose
	    step is waited on until it composes; an older one until its first day
	    is written. "Open Virtues now" leaves, and the pass keeps going.
	  - wall (MeetWall): the glass wall of what the pass made. Get started
	    goes on to the projects, or into the app when there are none.
	  - projects (MeetProjects): start the suggested projects you want, with
	    their first tasks.

	The page shows no counts, percentages or tallies, because someone in
	recovery sees it too. A chart's values are measurements, written as text.

	Going on into the app, by Open Virtues or by any card, is the page's
	`onenter`: the Setup page releases the app's gate first, so a link into
	a day page does not bounce back here. The founder's letter is not linked
	here: it waits in Pages, as one of the server's default pages
	(api/default_pages.rs).
-->
<script lang="ts">
	import { onDestroy, onMount } from "svelte";
	import { goto } from "$app/navigation";
	import { ApiError, getSetupMeet, getSetupReadiness, startSetupPass, type SetupMeet, type ProjectSuggestion } from "$lib/api/client";
	import { setup } from "../setup.svelte";
	import MeetWait from "../meet/MeetWait.svelte";
	import MeetWall from "../meet/MeetWall.svelte";
	import { markMeetSeen, markMeetSkipped } from "../meet/MeetReadyNotice.svelte";
	import MeetGate, { type GateSource } from "../meet/MeetGate.svelte";
	import MeetProjects from "../meet/MeetProjects.svelte";

	interface Props {
		/** Go on into the app, at `to`. */
		onenter: (to: string) => void;
		/** Going on is under way. */
		entering?: boolean;
	}

	let { onenter, entering = false }: Props = $props();

	const POLL_MS = 5000;
	/** Reads that fail in a row, with nothing read yet, before the page stops
	 *  waiting and shows what it can say without the pass. */
	const GIVE_UP_AFTER = 3;

	let meet = $state<SetupMeet | null>(null);
	/** The server took the start. A pass it took can still read as not
	 *  started for a moment, so that reads as running. */
	let started = $state(false);
	/** Nothing could be read: a server older than the setup pass, or one
	 *  that stopped answering. */
	let unavailable = $state(false);
	/** Get started was pressed: the projects step is showing. */
	let onProjects = $state(false);
	let failures = 0;
	let live = true;
	let timer: ReturnType<typeof setTimeout> | null = null;

	const running = $derived(
		meet ? meet.pass.state === "running" || (meet.pass.state === "not_started" && started) : !unavailable,
	);
	/** Wait while the pass makes the wall: until it composes, on a server with
	 *  the compose step, or until its first day is written on an older one. */
	const waiting = $derived.by(() => {
		if (!meet) return !unavailable;
		if (!running) return false;
		const compose = meet.compose;
		if (compose) return compose.state !== "done" && compose.state !== "skipped";
		return !meet.days.some((d) => d.state === "written");
	});
	/** Little to read yet: the gate stands before the pass starts. */
	let gate = $state<{ has: string[]; missing: GateSource[] } | null>(null);
	let gateTimer: ReturnType<typeof setTimeout> | null = null;
	const GATE_POLL_MS = 15_000;
	let gateBusy = $state(false);
	const phase = $derived(
		gate ? "gate" : unavailable && !meet ? "unavailable" : waiting ? "wait" : onProjects ? "threads" : "wall",
	);

	// ── suggestions ───────────────────────────────────────────────────────
	/** The suggestions as shown: one keeps its place once read, until the
	 *  server stops listing it as open. */
	let ordinary = $state<ProjectSuggestion[]>([]);

	function merge(shown: ProjectSuggestion[], open: ProjectSuggestion[]): ProjectSuggestion[] {
		const byId = new Map(open.map((s) => [s.id, s]));
		const kept = shown.filter((s) => byId.has(s.id)).map((s) => byId.get(s.id) ?? s);
		const ids = new Set(kept.map((s) => s.id));
		return [...kept, ...open.filter((s) => !ids.has(s.id))];
	}

	const hasProjects = $derived(ordinary.length > 0);

	/** Why some days come later, said once under the wall's title. */
	const note = $derived(
		meet?.pass.stopped_for_wallet
			? "Your wallet ran out, so your server stopped writing your days. It writes the rest once you top up in Settings › Billing."
			: meet?.pass.stopped_at_limit
				? "Your server writes more of your last week later, one day at a time."
				: null,
	);

	// ── the pass ──────────────────────────────────────────────────────────
	async function read() {
		timer = null;
		try {
			const next = await getSetupMeet();
			if (!live) return;
			failures = 0;
			meet = next;
			ordinary = merge(ordinary, next.suggestions.ordinary);
		} catch (e) {
			if (!live) return;
			failures += 1;
			// A 404 is a server older than the setup pass. It will never have
			// one to show, so the page says so at once instead of reading as
			// working through three more polls.
			if (!meet && (isMissing(e) || failures >= GIVE_UP_AFTER)) unavailable = true;
		}
		// The pass reads as running until the skill's discoveries are in, so
		// the wall keeps reading while it stands, and they fade in.
		if (live && running) timer = setTimeout(read, POLL_MS);
	}

	function isMissing(e: unknown): boolean {
		return e instanceof ApiError && e.status === 404;
	}

	/** The wall's sources only an iPhone sends. */
	const PHONE_SOURCES = ["health", "places", "photos"];
	/** What your server already has, in words, by source id. */
	const HAS_WORDS: Record<string, string> = {
		messages: "your messages",
		calendar: "your calendar",
		browser: "your Safari history",
		mail: "your mail",
		health: "your health data",
		places: "the places you went",
		photos: "your photos",
		bank: "your bank",
	};

	/** Before a pass that has not started: whether there is enough to read.
	 *  A server without the question, or a pass already under way, goes
	 *  straight on. A pass that ended with nothing (it ran before anything
	 *  arrived) is asked about again, and the server lets it run again. */
	async function needsGate(): Promise<boolean> {
		try {
			const first = await getSetupMeet();
			const foundNothing =
				first.pass.state === "done" && first.compose?.state === "skipped" && !first.days.some((d) => d.state === "written");
			if (first.pass.state !== "not_started" && !foundNothing) return false;
			const ready = await getSetupReadiness();
			const phone = ready.sources.some((s) => PHONE_SOURCES.includes(s)) || !!setup.iphone;
			if (ready.enough_days && phone) return false;
			const missing: GateSource[] = [];
			if (!phone) missing.push("phone");
			if (!ready.sources.includes("mail")) missing.push("mail");
			if (!ready.sources.includes("bank")) missing.push("bank");
			gate = { has: ready.sources.map((s) => HAS_WORDS[s]).filter(Boolean), missing };
			// What has arrived changes while the page stands: ask again, and
			// go on by itself once there is enough.
			if (gateTimer) clearTimeout(gateTimer);
			gateTimer = setTimeout(async () => {
				gateTimer = null;
				if (!live || !gate) return;
				if (!(await needsGate()) && live && gate) await continueAnyway();
			}, GATE_POLL_MS);
			return true;
		} catch {
			return false;
		}
	}

	/** Start the pass, then read what it makes. */
	async function begin() {
		try {
			await startSetupPass();
			started = true;
		} catch (e) {
			// A server older than the pass has nothing to read either.
			if (isMissing(e)) {
				unavailable = true;
				return;
			}
			// A pass that could not start reads as not started: the read
			// below shows it.
		}
		if (live) await read();
	}

	async function continueAnyway() {
		gateBusy = true;
		if (gateTimer) clearTimeout(gateTimer);
		gateTimer = null;
		gate = null;
		await begin();
		gateBusy = false;
	}

	function skipForNow() {
		if (gateTimer) clearTimeout(gateTimer);
		gateTimer = null;
		markMeetSkipped();
		onenter("/chat");
	}

	function connect(source: GateSource) {
		void goto(source === "phone" ? "/onboarding/phone" : "/onboarding/more");
	}

	onMount(() => {
		void (async () => {
			if (await needsGate()) return;
			await begin();
		})();
	});

	// The wall on screen means this device has seen its pass's page, so the
	// app shell's notice (MeetReadyNotice) has nothing to say about it.
	$effect(() => {
		if (phase === "wall") markMeetSeen(meet?.pass.started_at);
	});

	onDestroy(() => {
		live = false;
		if (gateTimer) clearTimeout(gateTimer);
		if (timer) clearTimeout(timer);
		timer = null;
	});
</script>

<div class="meet-ground">
	{#if phase === "gate" && gate}
		<MeetGate has={gate.has} missing={gate.missing} canContinue={gate.has.length > 0} onconnect={connect} oncontinue={continueAnyway} onskip={skipForNow} busy={gateBusy || entering} />
	{:else if phase === "wait"}
		<MeetWait {meet} onleave={() => onenter("/chat")} leaving={entering} />
	{:else if phase === "threads"}
		<MeetProjects {ordinary} tasks={meet?.compose?.tasks ?? {}} {onenter} {entering} />
	{:else if phase === "wall" && meet}
		<MeetWall
			{meet}
			{ordinary}
			startWith={setup.startWith}
			startLabel={hasProjects ? "Get started" : "Open Virtues"}
			onstart={() => (hasProjects ? (onProjects = true) : onenter("/chat"))}
			onopen={onenter}
			{note}
			{entering}
		/>
	{:else}
		<div class="meet-plain">
			<h1>Welcome home</h1>
			<p>Your server writes a page for each day after it ends, and what it finds shows up in the app.</p>
			<button type="button" class="meet-go" onclick={() => onenter("/chat")} disabled={entering}>Open Virtues</button>
		</div>
	{/if}
</div>

<style>
	/* The ground every phase stands on: the theme's background, lit softly
	   from the upper left and the lower right, as the designers' plaster. */
	.meet-ground {
		min-height: 100vh;
		background-color: var(--color-background);
		background-image:
			radial-gradient(
				ellipse 60% 55% at 22% 16%,
				color-mix(in srgb, var(--color-surface) 70%, transparent),
				transparent 70%
			),
			radial-gradient(
				ellipse 50% 45% at 82% 78%,
				color-mix(in srgb, var(--color-surface) 45%, transparent),
				transparent 70%
			);
	}
	.meet-plain {
		box-sizing: border-box;
		min-height: 100vh;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 16px;
		padding: 48px 24px;
		text-align: center;
		color: var(--color-foreground);
	}
	.meet-plain h1 {
		margin: 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 48px;
		line-height: 56px;
	}
	.meet-plain p {
		max-width: 460px;
		margin: 0;
		font-size: var(--text-label);
		line-height: 22px;
		color: var(--color-foreground-subtle);
	}
	.meet-go {
		min-width: 168px;
		min-height: 46px;
		padding: 0 22px;
		border: 0;
		border-radius: var(--radius-full);
		background: var(--color-foreground);
		color: var(--color-surface);
		font: inherit;
		font-size: 15px;
		cursor: pointer;
	}
</style>
