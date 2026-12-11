<!--
	The phone step. What it asks depends on the device in hand:

	  - This iPhone (or iPad): one row per thing it can share, in order:
	    Location, Health, Microphone, Photos, Contacts, Calendar.
	    Each says what it brings, its state in words, and offers "Turn on".
	    iOS shows a sheet once; after a refusal the row sends the person to
	    Settings. The microphone first shows the same consent Settings shows,
	    because it records everyone in the room. Photos, Contacts
	    and Calendar start sending as soon as they are on, so they arrive
	    ahead of the Health backlog.
	    The rows are the app's Card list, each with its state in a word at
	    the right.
	  - Anywhere else: pair the phone right here (PairDevice: a code to get
	    the app and a code to pair it), then it is the phone's own step that
	    chooses what it shares. Once paired, the step says so, and a drawing
	    of the phone (PhonePicture) shows a row per thing it shares, marked
	    On only once the server's streams show that data arriving. On a
	    narrow sheet the drawing goes.

	Continue records that this device left the step by Continue, and Skip
	records a skip (`setup.pass`).
-->
<script lang="ts">
	import { onDestroy, onMount } from "svelte";
	import { isIOS, isIPad } from "$lib/utils/platform";
	import {
		AppTooOldError,
		audioStatus,
		collectSheet,
		enableAudio,
		enableHealth,
		enableSheet,
		healthPermissionOf,
		healthStatus,
		locationStatus,
		micPermission,
		openAppSettings,
		requestLocation,
		sheetStatus,
		type HealthPermission,
		type LocationAuth,
		type MicPermission,
		type SheetStream,
	} from "$lib/tauri/devicePermissions";
	import { HEALTH_STREAMS, SENDS, nextStepLine, setup } from "../setup.svelte";
	import Button from "$lib/components/Button.svelte";
	import Card from "$lib/components/Card.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import StepFrame from "../StepFrame.svelte";
	import PairDevice from "../PairDevice.svelte";
	import PhonePicture from "../PhonePicture.svelte";

	let { onnext }: { onnext: () => void } = $props();

	const phoneName = isIPad ? "iPad" : "iPhone";

	// ── this iPhone ───────────────────────────────────────────────────────
	let location = $state<LocationAuth>("unknown");
	let health = $state<HealthPermission>("unknown");
	let mic = $state<MicPermission>("unavailable");
	let recording = $state(false);
	let sheets = $state<Record<SheetStream, boolean>>({ photos: false, contacts: false, calendar: false });
	/** Sheet streams whose `enable` came back refused on this visit. */
	let refused = $state<SheetStream[]>([]);
	/** The row whose sheet is up, or the microphone's consent. */
	let asking = $state<string | null>(null);
	let consent = $state(false);
	let error = $state<string | null>(null);

	async function read() {
		const [loc, h, m, a, photos, contacts, calendar] = await Promise.all([
			locationStatus(),
			healthStatus(),
			micPermission(),
			audioStatus(),
			sheetStatus("photos"),
			sheetStatus("contacts"),
			sheetStatus("calendar"),
		]);
		location = loc;
		health = healthPermissionOf(h);
		mic = m;
		recording = !!(a?.enabled ?? a?.recording);
		sheets = { photos: !!photos?.authorized, contacts: !!contacts?.authorized, calendar: !!calendar?.authorized };
	}

	const locationOn = $derived(location === "when_in_use" || location === "always");
	const micOn = $derived(mic === "granted" && recording);
	/** Health can't say what was refused (iOS hides it), only whether it was
	 *  asked; its data arriving is the proof. */
	const healthArriving = $derived(setup.receiving(...HEALTH_STREAMS));

	async function ask(row: string, run: () => Promise<void>) {
		if (asking) return;
		asking = row;
		error = null;
		try {
			await run();
		} catch (e) {
			console.error(`[setup] turning on ${row} failed`, e);
			error = e instanceof AppTooOldError ? e.message : `${row} didn't turn on. Try again.`;
		}
		await read();
		asking = null;
		void setup.refresh();
	}

	const turnOnLocation = () => ask("Location", async () => void (await requestLocation()));
	const turnOnHealth = () => ask("Health", async () => void (await enableHealth()));
	const turnOnMic = () =>
		ask("Microphone", async () => {
			await enableAudio();
			consent = false;
		});
	function turnOnSheet(stream: SheetStream, row: string) {
		void ask(row, async () => {
			const s = await enableSheet(stream);
			if (!s?.authorized) {
				refused = [...refused.filter((x) => x !== stream), stream];
				return;
			}
			// Start sending now, ahead of the Health backlog.
			await collectSheet(stream);
		});
	}

	async function openSettings() {
		if (!(await openAppSettings())) error = "Open the Settings app, then Virtues, to turn it on.";
	}

	// Back from Settings: read again, so a permission turned on there shows.
	function onVisible() {
		if (document.visibilityState === "visible") void read();
	}

	let timer: ReturnType<typeof setInterval> | null = null;
	onMount(() => {
		// What has arrived follows the server while the page is open.
		timer = setInterval(() => document.visibilityState === "visible" && void setup.refresh(), 5000);
		if (!isIOS) return;
		void read();
		document.addEventListener("visibilitychange", onVisible);
	});
	onDestroy(() => {
		if (timer) clearInterval(timer);
		if (typeof document !== "undefined") document.removeEventListener("visibilitychange", onVisible);
	});

	/** A phone paired from here, before the server's device list shows it. */
	let phonePaired = $state(false);

	const arrived = $derived(setup.arrived("phone"));
	/** Something here is on. Health counts once it was asked, since iOS never
	 *  says what was allowed, and its readings take a few minutes. */
	const anythingOn = $derived(
		isIOS
			? locationOn || micOn || healthArriving || health === "requested" || Object.values(sheets).some(Boolean)
			: !!setup.iphone || phonePaired,
	);

	/** The phone has paired, from here or before. */
	const paired = $derived(!!setup.iphone || phonePaired);
	/** The drawing's rows: On only once the server is receiving that data. */
	const pictureRows = $derived(SENDS.phone.map((k) => ({ name: k.name, on: setup.receiving(...k.streams) })));

	function skip() {
		setup.pass("phone");
		onnext();
	}
	function next() {
		setup.pass("phone", "continued");
		onnext();
	}
</script>

{#snippet settingsButton()}
	<div class="phone-row-act"><Button variant="secondary" onclick={openSettings}>Open Settings</Button></div>
{/snippet}

{#snippet turnOnButton(row: string, run: () => void)}
	<div class="phone-row-act">
		<Button variant="secondary" disabled={!!asking} loading={asking === row} onclick={run}>Turn on</Button>
	</div>
{/snippet}

{#snippet rowHead(name: string, state: string)}
	<div class="phone-row-head">
		<span class="phone-row-title">{name}</span>
		<span class="phone-row-state" class:on={state === "On"}>{state}</span>
	</div>
{/snippet}

{#snippet sheetRow(stream: SheetStream, name: string, line: string)}
	<li class="phone-row">
		{@render rowHead(name, sheets[stream] ? "On" : "Off")}
		<p class="phone-row-line">{line}</p>
		{#if sheets[stream]}
			<!-- On: nothing left to do in this row. -->
		{:else if refused.includes(stream)}
			<p class="phone-row-note">Turn it on in Settings.</p>
			{@render settingsButton()}
		{:else}
			{@render turnOnButton(name, () => turnOnSheet(stream, name))}
		{/if}
	</li>
{/snippet}

{#if isIOS}
	<StepFrame
		title="Connect this {phoneName}"
		subtitle="Turn on what you want to share, and your {phoneName} asks you about each one."
		next={nextStepLine("phone")}
	>
		<div class="phone-list">
			<Card list>
				<ul aria-label="What this {phoneName} can share">
					<li class="phone-row">
						{@render rowHead("Location", locationOn ? "On" : "Off")}
						<p class="phone-row-line">Where you go, so each day has its places.</p>
						{#if locationOn}
							<!-- On. -->
						{:else if location === "denied" || location === "restricted"}
							<p class="phone-row-note">Turn it on in Settings.</p>
							{@render settingsButton()}
						{:else}
							{@render turnOnButton("Location", turnOnLocation)}
						{/if}
					</li>
					<li class="phone-row">
						{@render rowHead("Health", healthArriving ? "On" : health === "requested" ? "Asked" : "Off")}
						<p class="phone-row-line">Sleep, steps, workouts and heart rate from Apple Health.</p>
						{#if healthArriving}
							<!-- On. -->
						{:else if health === "requested"}
							<p class="phone-row-note">
								Health readings arrive within a few minutes. If none do, allow them in the Health app, under Apps.
							</p>
						{:else}
							{@render turnOnButton("Health", turnOnHealth)}
						{/if}
					</li>
					<li class="phone-row">
						{@render rowHead("Microphone", micOn ? "On" : "Off")}
						<p class="phone-row-line">A recording when there is sound. Quiet time is noted without the audio.</p>
						{#if micOn}
							<!-- On. -->
						{:else if mic === "denied"}
							<p class="phone-row-note">Turn it on in Settings.</p>
							{@render settingsButton()}
						{:else if consent}
							<!-- The consent this one stream earns, as Settings asks it. -->
							<p class="phone-row-note">
								The microphone stays on while your phone is with you. Virtues keeps a recording when there is sound,
								and notes quiet time without keeping the audio. Everyone in the room is included. Recordings go to
								your server, which sends them to an AI model to write them down.
							</p>
							<p class="phone-row-note">In some places, recording a conversation needs everyone's consent. Getting it is up to you.</p>
							<div class="phone-row-act phone-row-acts">
								<Button variant="secondary" disabled={!!asking} loading={asking === "Microphone"} onclick={turnOnMic}>
									Turn the microphone on
								</Button>
								<TextAction quiet onclick={() => (consent = false)}>Not now</TextAction>
							</div>
						{:else}
							<div class="phone-row-act">
								<Button variant="secondary" disabled={!!asking} onclick={() => (consent = true)}>Turn on</Button>
							</div>
						{/if}
					</li>
					{@render sheetRow("photos", "Photos", "When and where you took each photo, and a copy of each one you favorite. Virtues describes your favorites so you can search them.")}
					{@render sheetRow("contacts", "Contacts", "The people in your contacts, so your server knows who is who.")}
					{@render sheetRow("calendar", "Calendar", "The events on your calendar.")}
				</ul>
			</Card>
		</div>

		{#if arrived}<p class="phone-arrived" role="status">{arrived}</p>{/if}
		{#if error}<p role="alert">{error}</p>{/if}

		{#snippet actions()}
			{#if anythingOn}
				<Button onclick={next}>Continue</Button>
			{:else}
				<TextAction quiet onclick={skip}>Skip for now</TextAction>
			{/if}
		{/snippet}
	</StepFrame>
{:else}
	<StepFrame
		title="Connect your phone"
		subtitle="Your phone sends where you go, your health, photos, contacts and calendar."
		next={nextStepLine("phone")}
	>
		<div class="phone">
			{#if paired}
				<div class="phone-grid">
					<div class="phone-left">
						<div class="phone-done" role="status">
							<p class="phone-done-title">Your iPhone is paired.</p>
							<p class="phone-done-line">Open Virtues on it to choose what it shares.</p>
						</div>
						{#if arrived}<p class="phone-arrived" role="status">{arrived}</p>{/if}
					</div>
					<div class="phone-right">
						<PhonePicture rows={pictureRows} />
					</div>
				</div>
			{:else}
				<PairDevice
					deviceType="ios"
					onpaired={() => {
						phonePaired = true;
						void setup.refresh();
					}}
				/>
			{/if}
		</div>

		{#snippet actions()}
			{#if anythingOn}
				<Button onclick={next}>Continue</Button>
			{:else}
				<TextAction quiet onclick={skip}>Skip for now</TextAction>
			{/if}
		{/snippet}
	</StepFrame>
{/if}

<style>
	/* This iPhone: the app's Card list, rising in as one block. */
	.phone-list {
		max-width: 640px;
		margin: 0 0 16px;
		animation: phone-step-rise 0.5s var(--ease-premium) 0.08s backwards;
	}
	.phone-row {
		padding: 16px;
	}
	.phone-row-head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: 16px;
	}
	.phone-row-title {
		font-family: var(--font-serif-ui);
		font-size: var(--text-lead);
		line-height: 24px;
	}
	.phone-row-state {
		flex: none;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
	}
	.phone-row-state.on {
		color: var(--color-foreground);
	}
	.phone-row-line,
	.phone-row-note {
		margin: 4px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.phone-row-note {
		margin-top: 8px;
		font-size: var(--text-caption);
		line-height: 16px;
	}
	.phone-row-act {
		margin-top: 12px;
	}
	.phone-row-acts {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px 24px;
	}
	.phone-arrived {
		color: var(--color-foreground-muted);
	}

	/* Your phone, from another device: pairing on the left, the drawing on
	   the right. The step's own width decides when they stack. */
	.phone {
		container-type: inline-size;
	}
	.phone-grid {
		display: grid;
		grid-template-columns: var(--setup-split);
		gap: var(--setup-split-gap);
	}
	.phone-right {
		display: flex;
		justify-content: center;
		padding-top: 24px;
	}
	@container (max-width: 800px) {
		.phone-grid {
			grid-template-columns: minmax(0, 1fr);
		}
		/* The drawing is decoration; a narrow sheet keeps the steps. */
		.phone-right {
			display: none;
		}
	}
	.phone-done-title {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		line-height: 28px;
	}
	.phone-done-line {
		margin: 4px 0 16px;
		color: var(--color-foreground-muted);
	}

	@keyframes phone-step-rise {
		from {
			opacity: 0;
			transform: translateY(8px);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.phone-list {
			animation: none;
		}
	}
</style>
