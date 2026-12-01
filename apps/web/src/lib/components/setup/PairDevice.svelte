<!--
	Pairing another device from inside Setup. The pairing itself is
	`DevicePairing`, the same one the Sources sheet runs. It starts when this
	mounts and is undone when it unmounts unpaired. Once the device has paired
	it says so and mints nothing more, since the server's device list can lag
	behind (and a Mac paired this way is not a collector until its own Setup
	turns collecting on).

	An iPhone gets two codes, one at a time: the two steps are Setup's picker
	on the left (SetupChoices), and the picked step's code is on the right.
	One gets the app (a fixed code for virtues.com/downloads,
	static/onboarding/get-the-app.svg) and one pairs it (`session.scanQr`:
	this Mac app's handoff code, which works on any network, else the
	server's, which works on the server's network). The
	address and code to type are one tap away, and open on their own when
	there is no code to scan. When only the server's code is there, a line
	under it says so, and, in the Mac app, why the code for any network is
	missing (`handoffReason`).

	A Mac has nothing to scan, so it gets the numbered steps and the address
	and code to type.

	A failure says what happened and offers a new code. The pairing's own
	error text goes to the console, not the page (`createPairHandoff` logs
	its own).
-->
<script lang="ts">
	import { onDestroy, onMount } from "svelte";
	import { openExternal } from "$lib/tauri/bridge";
	import { DevicePairing, DOWNLOADS_URL, handoffReason, unreachableLine } from "$lib/devices/pairing.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import SetupChoices from "./SetupChoices.svelte";
	import SetupSplit from "./SetupSplit.svelte";

	let { deviceType, onpaired }: { deviceType: "ios" | "mac"; onpaired: () => void } = $props();

	const device = $derived(deviceType === "ios" ? "iPhone" : "Mac");
	let paired = $state(false);
	const session = new DevicePairing(() => {
		paired = true;
		onpaired();
	});

	onMount(() => void session.start(deviceType, device));
	onDestroy(() => session.cancel());

	$effect(() => {
		if (session.error) console.error("[setup] pairing failed:", session.error);
	});

	/** The address and code to type, shown by "Can't scan?". */
	/** Which of the two codes is on show: the one to get the app, then the
	 *  one to pair it. */
	let step = $state<"get" | "pair">("get");
	let typing = $state(false);
	const typedOpen = $derived(typing || !session.scanQr);
	/** Under the pairing code, when only the server's code is there. */
	const scanNote = $derived.by(() => {
		if (!session.scanNeedsServerNetwork) return null;
		const reason = session.handoffUnavailable ? handoffReason(session.handoffUnavailable) : null;
		const where = "This code works when your iPhone is on your server's network.";
		return reason ? `${reason} ${where}` : where;
	});

	function openDownloads(e: MouseEvent) {
		e.preventDefault();
		void openExternal(DOWNLOADS_URL);
	}
</script>

{#snippet typed()}
	<dl>
		<dt>Address</dt>
		<dd class="pair-address">{session.address ?? "…"}</dd>
		<dt>Code</dt>
		<!-- In two groups of three, so it is easy to read and type. -->
		<dd class="pair-digits">
			{#if session.code}<span>{session.code.slice(0, 3)}</span><span>{session.code.slice(3)}</span>{:else}…{/if}
		</dd>
		{#if session.fingerprint}
			<!-- A device that types the code shows the server's fingerprint
			     after it pairs, to compare with this. -->
			<dt>Server fingerprint</dt>
			<dd class="pair-fingerprint">{session.fingerprint}</dd>
		{/if}
	</dl>
{/snippet}

{#if paired}
	<div class="pair-done" role="status">
		<p class="pair-done-title">Your {device} is paired.</p>
		<p class="pair-done-line">
			{deviceType === "ios" ? "Open Virtues on it to choose what it shares." : "Open Virtues on it to turn on collecting."}
		</p>
	</div>
{:else if session.phase === "starting" || session.phase === "idle"}
	<p class="setup-quiet">Making a pairing code…</p>
{:else if session.phase === "expired"}
	<p>The code expired before your {device} used it.</p>
	<p><TextAction onclick={() => void session.start(deviceType, device)}>Make a new code</TextAction></p>
{:else if session.phase === "failed" && !session.pairing}
	<p role="alert">Your server couldn't make a pairing code. Check your connection and try again.</p>
	<p><TextAction onclick={() => void session.start(deviceType, device)}>Try again</TextAction></p>
{:else if session.phase === "failed"}
	<!-- The server revoked the code before the device used it. -->
	<p role="alert">Your server cancelled this code before your {device} used it. Make a new code to try again.</p>
	<p><TextAction onclick={() => void session.start(deviceType, device)}>Make a new code</TextAction></p>
{:else if deviceType === "ios"}
	<!-- One code at a time: the step picked on the left decides which code
	     is on the right, so the wrong one can't be scanned first. -->
	<SetupSplit>
		{#snippet choices()}
			<SetupChoices
				label="Steps to connect your iPhone"
				name="pair-step"
				choices={[
					{ id: "get", title: "1. Get the app", line: "Scan with your iPhone's camera to install Virtues." },
					{
						id: "pair",
						title: "2. Pair it",
						line: session.scanQr
							? "In the app, tap Begin Setup, then Open the camera, and scan this."
							: "In the app, tap Begin Setup, then Type the address and code.",
					},
				]}
				value={step}
				onchange={(id) => (step = id as "get" | "pair")}
			/>
		{/snippet}
		{#snippet detail()}
			<div class="pair-panel" hidden={step !== "get"}>
				<div class="pair-qr">
					<img src="/onboarding/get-the-app.svg" alt="Code to get the Virtues app" width="176" height="176" />
				</div>
				<p class="pair-note">
					<TextAction onclick={() => (step = "pair")}>I have the app</TextAction>
				</p>
			</div>
			<div class="pair-panel" hidden={step !== "pair"}>
				{#if session.scanQr}
					<div class="pair-qr" role="img" aria-label="Code to pair your iPhone">
						<!-- eslint-disable-next-line svelte/no-at-html-tags -->
						{@html session.scanQr}
					</div>
				{:else}
					<div class="pair-qr pair-qr-none">
						<p>There's no code to scan. Type the address and code below.</p>
					</div>
				{/if}
				{#if scanNote}<p class="pair-note">{scanNote}</p>{/if}
				{#if session.scanQr}
					<button
						type="button"
						class="pair-toggle"
						aria-expanded={typing}
						aria-controls="pair-typed"
						onclick={() => (typing = !typing)}
					>
						Can't scan? Type the address and code
					</button>
				{/if}
				{#if typedOpen}
					<div id="pair-typed" class="pair-typed">
						{@render typed()}
						<p class="pair-note">
							{session.doorOrigin
								? "Your iPhone needs to be on this computer's network. Your server doesn't have to be on it."
								: "Your iPhone needs to be on the same network as your server."}
						</p>
					</div>
				{/if}
			</div>
		{/snippet}
	</SetupSplit>

	<p class="pair-wait" role="status">Waiting for your iPhone. The code works for five minutes.</p>
	{#if session.unreachable}<p class="pair-note" role="alert">{unreachableLine(device)}</p>{/if}
{:else}
	<ol class="pair-steps">
		<li>
			<span>
				Install Virtues on your {device} from
				<TextAction inline href={DOWNLOADS_URL} onclick={openDownloads}>virtues.com/downloads</TextAction>.
			</span>
		</li>
		<li><span>Open it, and type the address and code below where it asks for your server.</span></li>
	</ol>

	<div class="pair-typed">{@render typed()}</div>

	<p class="pair-note">
		{session.doorOrigin
			? `Your ${device} needs to be on this computer's network. Your server doesn't have to be on it.`
			: `Your ${device} needs to be on the same network as your server.`}
	</p>

	<p class="pair-wait" role="status">Waiting for your {device}. The code works for five minutes.</p>
	{#if session.unreachable}<p class="pair-note" role="alert">{unreachableLine(device)}</p>{/if}
{/if}

<style>
	.pair-steps {
		display: flex;
		flex-direction: column;
		gap: 12px;
		margin: 0 0 24px;
		padding: 0;
		list-style: none;
		counter-reset: pair-step;
	}
	.pair-steps li {
		display: flex;
		gap: 12px;
		counter-increment: pair-step;
	}
	.pair-steps li::before {
		content: counter(pair-step);
		flex: none;
		width: 16px;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 20px;
		color: var(--color-foreground-subtle);
		font-variant-numeric: lining-nums tabular-nums;
	}

	/* The code for the picked step, with what goes with it under it. */
	.pair-panel[hidden] {
		display: none;
	}
	.pair-qr {
		margin-bottom: 16px;
		box-sizing: border-box;
		width: 208px;
		height: 208px;
		padding: 16px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: #ffffff;
	}
	.pair-qr img,
	.pair-qr :global(svg) {
		display: block;
		width: 100%;
		height: 100%;
	}
	.pair-qr-none {
		display: flex;
		align-items: center;
		background: var(--color-surface);
	}
	.pair-qr-none p {
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
		text-wrap: pretty;
	}
	.pair-toggle {
		margin: 0 0 16px;
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground);
		text-decoration: underline;
		text-underline-offset: 3px;
		cursor: pointer;
	}
	.pair-typed {
		margin-bottom: 16px;
	}
	.pair-typed dl {
		margin: 0;
	}
	.pair-typed dt {
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}
	.pair-typed dd {
		margin: 4px 0 12px;
	}
	.pair-address {
		font-size: var(--text-label);
		line-height: 20px;
		font-variant-numeric: lining-nums tabular-nums;
		overflow-wrap: anywhere;
		user-select: all;
	}
	/* In groups of four, with even digits, so it reads like the code above. */
	.pair-fingerprint {
		font-variant-numeric: lining-nums tabular-nums;
		font-size: var(--text-label);
		line-height: 20px;
		letter-spacing: 0.04em;
	}
	.pair-digits {
		display: flex;
		gap: 8px;
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		line-height: 28px;
		letter-spacing: 0.04em;
		font-variant-numeric: lining-nums tabular-nums;
	}
	.pair-note {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.pair-wait {
		color: var(--color-foreground-muted);
	}

	/* Paired: the device's name in the serif, and what to do on it next. */
	.pair-done-title {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		line-height: 28px;
	}
	.pair-done-line {
		margin: 4px 0 16px;
		color: var(--color-foreground-muted);
	}
</style>
