<!--
	Pairing another device from inside Setup: where to get the app, then the
	QR code when this computer's app can make one, and the address and code
	to type. The pairing itself is `DevicePairing`, the same one the Sources
	sheet runs. It starts when this mounts and is undone when it unmounts
	unpaired. Once the device has paired it says so and mints nothing more,
	since the server's device list can lag behind (and a Mac paired this way
	is not a collector until its own Setup turns collecting on).

	The steps are numbered in the serif. The code sits in a framed square,
	with the address and code to type beside it; without a code to scan the
	address and code stand alone.

	A failure says what happened and offers a new code. The pairing's own
	error text goes to the console, not the page (`createPairHandoff` logs
	its own).
-->
<script lang="ts">
	import { onDestroy, onMount } from "svelte";
	import { openExternal } from "$lib/tauri/bridge";
	import { DevicePairing, DOWNLOADS_URL } from "$lib/devices/pairing.svelte";
	import TextAction from "$lib/components/TextAction.svelte";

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

	function openDownloads(e: MouseEvent) {
		e.preventDefault();
		void openExternal(DOWNLOADS_URL);
	}
</script>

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
{:else}
	<ol class="pair-steps">
		<li>
			<span>
				Install Virtues on your {device} from
				<TextAction inline href={DOWNLOADS_URL} onclick={openDownloads}>virtues.com/downloads</TextAction>.
			</span>
		</li>
		{#if deviceType === "ios"}
			<!-- The iPhone's own words: its Setup step's card and buttons
			     (StepServer). -->
			<li><span>Open it. Where it asks where Virtues runs, choose I already have a server, then Find my server.</span></li>
			<li>
				<span>
					{session.handoffQr
						? "Choose Open the camera, and point your phone at this code."
						: "Choose Type the address and code, and type the ones below."}
				</span>
			</li>
		{:else}
			<li><span>Open it, and type the address and code below where it asks for your server.</span></li>
		{/if}
	</ol>

	<div class="pair-code">
		{#if session.handoffQr}
			<div class="pair-qr">
				<!-- eslint-disable-next-line svelte/no-at-html-tags -->
				{@html session.handoffQr}
			</div>
		{/if}
		<div class="pair-typed">
			{#if session.handoffQr}
				<p class="pair-hint">Can't scan? On your phone, choose Type the address and code, and type these.</p>
			{:else if session.handoffUnavailable?.kind === "too-old"}
				<p class="pair-hint">
					Scanning needs a newer app on this Mac. Update Virtues here, then come back to this step. Until then your
					phone has to reach this computer's network using the address below.
				</p>
			{:else if session.handoffUnavailable}
				<p class="pair-hint">This computer couldn't make a code to scan, so type the address and code below instead.</p>
			{/if}
			<dl>
				<dt>Address</dt>
				<dd class="pair-address">{session.address ?? "…"}</dd>
				<dt>Code</dt>
				<!-- In two groups of three, so it is easy to read and type. -->
				<dd class="pair-digits">
					{#if session.code}<span>{session.code.slice(0, 3)}</span><span>{session.code.slice(3)}</span>{:else}…{/if}
				</dd>
				{#if session.fingerprint}
					<!-- A device that types the code shows the server's
					     fingerprint after it pairs, to compare with this. -->
					<dt>Server fingerprint</dt>
					<dd class="pair-fingerprint">{session.fingerprint}</dd>
				{/if}
			</dl>
		</div>
	</div>

	<p class="pair-note">
		{session.doorOrigin
			? `Your ${device} needs to be on this computer's network. Your server doesn't have to be on it.`
			: `Your ${device} needs to be on the same network as your server.`}
	</p>

	<p class="pair-wait" role="status">Waiting for your {device}. The code works for five minutes.</p>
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

	/* The code to scan, framed, with what to type beside it. */
	.pair-code {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-start;
		gap: 24px;
		margin-bottom: 16px;
	}
	.pair-qr {
		flex: none;
		box-sizing: border-box;
		width: 224px;
		padding: 12px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-surface);
	}
	.pair-qr :global(svg) {
		display: block;
		width: 100%;
		height: auto;
	}
	.pair-typed {
		flex: 1;
		min-width: 200px;
	}
	.pair-hint {
		margin: 0 0 16px;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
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
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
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
