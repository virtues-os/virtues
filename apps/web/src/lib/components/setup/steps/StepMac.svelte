<!--
	The Mac step. What it asks depends on the device in hand:

	  - This Mac: turn on the collector (a one-time token, then the app
	    installs it), then Full Disk Access, which Messages and Safari history
	    need, and Accessibility, which is optional. macOS has no prompt for
	    either, so the permissions (MacPermissions) open the right System
	    Settings pane, with the drag tile on a shell that has it, and check
	    again when the window comes back.
	  - The Windows or Linux app, an iPhone or a browser: the Mac as the
	    server's device list knows it, or a code to pair one. Collecting is
	    Mac only, so the Windows or Linux app says so first.

	The page is two columns. On the left, what this Mac needs, in the app's
	Card list: a row for collecting and a row per permission, each with its
	state in words and the button that changes it ("Collect from this Mac"
	sits in the Collecting row until collecting is on). A Mac seen from elsewhere
	has nothing to press here, so its permissions are unframed rows. On the
	right, what your server is receiving from the Mac, read off the server's
	streams: one sentence, then an unframed row per kind of data with when
	the last of it arrived. Nothing there is drawn before the server has it.
	On a narrow sheet the columns stack.

	Continue waits until the Mac is ready and records that this device left
	the step by Continue, the only main button at the foot of the page. On this Mac that means Full Disk Access is on, or
	messages are arriving: other data arriving is not enough, since the apps
	you use arrive without it. Until then the quiet way beside it moves on,
	and what Continue waits for is said beside it, in words a keyboard user
	sees too. "Skip for now" records a skip (`setup.pass`). "Go on without
	Messages and Safari history" shows once this Mac collects, so it records
	a Continue.
-->
<script lang="ts">
	import { onDestroy, onMount } from "svelte";
	import Button from "$lib/components/Button.svelte";
	import Card from "$lib/components/Card.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import Icon from "$lib/components/Icon.svelte";
	import MacPermissions from "$lib/components/devices/MacPermissions.svelte";
	import * as api from "$lib/api/client";
	import { getCollectorStatus, installCollector, recheckCollector, type CollectorStatus } from "$lib/tauri/bridge";
	import { macReady } from "$lib/devices/shared";
	import { whenInWords } from "$lib/utils/dateUtils";
	import { isIOS, isMacOS, isTauri } from "$lib/utils/platform";
	import { SENDS, nextStepLine, setup } from "../setup.svelte";
	import StepFrame from "../StepFrame.svelte";
	import PairDevice from "../PairDevice.svelte";

	let { onnext }: { onnext: () => void } = $props();

	/** iOS first: an iPad reports a Mac platform. */
	const here: "mac" | "computer" | "elsewhere" = isIOS ? "elsewhere" : isMacOS ? "mac" : isTauri ? "computer" : "elsewhere";
	const theMac = here === "mac" ? "this Mac" : "your Mac";

	let mac = $state<CollectorStatus | null>(null);
	let turningOn = $state(false);
	let error = $state<string | null>(null);
	let pairing = $state(false);
	/** A Mac paired from here. It is not the server's collector until its
	 *  own Setup turns collecting on, so `setup.mac` stays empty until then. */
	let macPaired = $state(false);
	let timers: ReturnType<typeof setInterval>[] = [];

	async function readMac() {
		const s = await getCollectorStatus();
		if (s) mac = s;
	}
	async function recheckMac() {
		const s = await recheckCollector();
		if (s) mac = s;
		else await readMac();
	}

	async function turnOnMac() {
		turningOn = true;
		error = null;
		try {
			const { token } = await api.mintCollectorToken();
			await installCollector(token);
			// Install can return OK while launchd fails to start it, so wait
			// for the daemon to say it is running.
			const deadline = Date.now() + 12_000;
			while (Date.now() < deadline) {
				await readMac();
				if (mac?.running) break;
				await new Promise((r) => setTimeout(r, 1000));
			}
			if (!mac?.running) {
				error = "This Mac didn't start collecting. Try again, and if it still won't, restart this Mac.";
			}
			void setup.refresh();
		} catch (e) {
			// The raw reason is for whoever debugs it, not for the page.
			console.error("[setup] turning on this Mac failed", e);
			error = "This Mac couldn't turn on collecting. Try again, and if it still won't, restart this Mac.";
		} finally {
			turningOn = false;
		}
	}

	// While the page is open, its status follows what arrives and what the
	// collector reports, so a permission granted in System Settings shows here.
	onMount(() => {
		timers.push(setInterval(() => document.visibilityState === "visible" && void setup.refresh(), 5000));
		if (here === "mac") {
			void readMac();
			timers.push(setInterval(() => document.visibilityState === "visible" && void readMac(), 2000));
		}
	});
	onDestroy(() => timers.forEach(clearInterval));

	/** On this Mac with collecting off, what the server has is from before,
	 *  so the sentence is in the past. */
	const arrived = $derived(setup.arrived("mac", here === "mac" && !!mac && !mac.running));
	/** Collecting, but without Full Disk Access: going on loses Messages and
	 *  Safari history, so the way on says so. */
	const halfway = $derived(here === "mac" && !!mac?.running && !macReady(mac));
	const ready = $derived(
		here === "mac" ? macReady(mac) || setup.receiving("communication_message") : !!setup.mac || macPaired,
	);

	/** A row per kind of data the server is receiving from the Mac, with
	 *  when the last of it arrived. No counts: Setup shows none. */
	const received = $derived(
		SENDS.mac.filter((k) => setup.receiving(...k.streams)).map((k) => {
			const at = setup.streams.find((s) => s.name === k.streams[0])?.last_ingest;
			const noun = k.words[0].toUpperCase() + k.words.slice(1);
			return { stream: k.streams[0], noun, when: at ? `Last arrived ${whenInWords(at)}` : k.name };
		}),
	);

	function skip() {
		setup.pass("mac");
		onnext();
	}
	function next() {
		setup.pass("mac", "continued");
		onnext();
	}
</script>

<!-- A filled check for on, an empty ring for off, as MacPermissions marks
     its rows. The line under the title still says the state in words. -->
{#snippet mark(on: boolean)}
	<span class="mac-mark" class:on aria-hidden="true">
		{#if on}
			<Icon icon="mynaui:check-circle-solid" width="18" height="18" />
		{:else}
			<svg viewBox="0 0 20 20" width="18" height="18"><circle cx="10" cy="10" r="8" /></svg>
		{/if}
	</span>
{/snippet}

<StepFrame
	title={here === "mac" ? "Connect this Mac" : "Connect your Mac"}
	subtitle={here === "computer"
		? "Collecting works on a Mac for now. Pair one here, or skip this step."
		: "Your Mac sends all your messages, your browser history and bookmarks, the apps you use and when you step away."}
	next={nextStepLine("mac")}
>
	<div class="mac">
		<div class="mac-grid">
			<div class="mac-left">
				{#if here === "mac"}
					<div class="mac-needs" role="group" aria-label="What this Mac needs">
						<Card list>
							<div class="mac-row mac-row-collecting">
								<div class="mac-row-words">
									<div class="mac-row-title">{@render mark(!!mac?.running)}Collecting</div>
									{#if mac?.running}
										<div class="mac-row-line">It's on. Your Mac sends what it reads to your server.</div>
									{:else}
										<div class="mac-row-line">It's off. Turn it on so your Mac can send what it reads to your server.</div>
									{/if}
								</div>
								{#if !mac?.running}
									<Button loading={turningOn} onclick={turnOnMac}>Collect from this Mac</Button>
								{/if}
							</div>
							{#if mac?.running}
								<MacPermissions status={mac} onRecheck={recheckMac} />
							{:else}
								<!-- The permissions wait for collecting: the collector is what
								     macOS grants them to, so there is nothing to open yet. -->
								<div class="mac-row">
									<div class="mac-row-title">{@render mark(false)}Full Disk Access</div>
									<div class="mac-row-line">
										It isn't on yet. Messages, their attachments up to 10 MB each, and Safari history need it.
									</div>
								</div>
								<div class="mac-row">
									<div class="mac-row-title">{@render mark(false)}Accessibility<span class="mac-row-optional"> (optional)</span></div>
									<div class="mac-row-line">It isn't on yet. It adds window titles to the apps you use.</div>
								</div>
							{/if}
						</Card>
					</div>
				{:else if setup.mac}
					<p>Your Mac is paired.</p>
					<!-- Nothing here can be pressed, so the rows are unframed. -->
					<div class="mac-allowed" role="group" aria-label="What your Mac has allowed">
						<MacPermissions device={setup.mac} canOpen={false} />
					</div>
				{:else if pairing}
					<PairDevice
						deviceType="mac"
						onpaired={() => {
							macPaired = true;
							void setup.refresh();
						}}
					/>
				{:else}
					<p>Pair your Mac with your server to bring in what it holds.</p>
				{/if}

				{#if error}<p role="alert">{error}</p>{/if}
			</div>

			<div class="mac-said" role="group" aria-label="What your server has received">
				<!-- Only this sentence is live: the times below change every few
				     seconds, and a screen reader would read each change. -->
				<p class="mac-said-line" class:is-none={!arrived} aria-live="polite">
					{arrived ?? `Your server hasn't received anything from ${theMac} yet.`}
				</p>
				{#if received.length}
					<ul class="mac-received">
						{#each received as r, i (r.stream)}
							<li class="mac-received-row" style:--delay={`${i * 80}ms`}>
								<span class="mac-received-noun">{r.noun}</span>
								<span class="mac-received-when">{r.when}</span>
							</li>
						{/each}
					</ul>
				{/if}
			</div>
		</div>
	</div>

	{#snippet actions()}
		<!-- One main way at a time: what this step needs next, then Continue.
		     On this Mac the first need, turning collecting on, has its button
		     in the Collecting row, so only the quiet way out is here. -->
		{#if ready}
			<Button onclick={next}>Continue</Button>
		{:else if halfway}
			<span class="mac-waiting">Allow Full Disk Access above, or go on without it.</span>
			<TextAction quiet onclick={next}>Go on without Messages and Safari history</TextAction>
		{:else}
			<TextAction quiet onclick={skip}>Skip for now</TextAction>
			{#if here !== "mac" && !pairing}
				<Button onclick={() => (pairing = true)}>Pair a Mac</Button>
			{/if}
		{/if}
	{/snippet}
</StepFrame>

<style>
	/* The step's own width decides when the columns stack, not the window's. */
	.mac {
		container-type: inline-size;
	}
	.mac-grid {
		display: grid;
		grid-template-columns: var(--setup-split);
		gap: var(--setup-split-gap);
	}
	@container (max-width: 800px) {
		.mac-grid {
			grid-template-columns: minmax(0, 1fr);
			gap: 32px;
		}
	}

	/* What this Mac needs: the app's Card list. The permission rows are
	   MacPermissions' own, so their type is set to match the rows here. */
	.mac-needs {
		margin: 0 0 16px;
	}
	.mac-row {
		padding: 16px;
	}
	/* MacPermissions puts "Check again" after its list, padded only below;
	   the Card's hairline above it would sit on the words. */
	.mac-needs :global(ul + div) {
		border-top: 0;
	}
	.mac-allowed :global(ul) {
		margin: 0 0 16px;
		padding: 0;
		list-style: none;
	}
	.mac-allowed :global(li) {
		padding: 8px 0;
	}
	/* The Collecting row: its words, then the button that turns it on. The
	   button drops under the words when the row is too narrow for both. */
	.mac-row-collecting {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 12px 16px;
	}
	.mac-row-words {
		flex: 1 1 240px;
		min-width: 0;
	}
	.mac-row-title {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.mac-mark {
		display: flex;
		flex: none;
		color: var(--color-foreground-subtle);
	}
	.mac-mark.on {
		color: var(--color-success);
	}
	.mac-mark svg circle {
		fill: none;
		stroke: currentColor;
		stroke-width: 1.5;
	}
	.mac-row-title,
	.mac-needs :global(li > div:first-child),
	.mac-allowed :global(li > div:first-child) {
		font-family: var(--font-serif-ui);
		font-size: var(--text-lead);
		line-height: 24px;
		color: var(--color-foreground);
	}
	.mac-row-optional,
	.mac-needs :global(li > div:first-child > span),
	.mac-allowed :global(li > div:first-child > span) {
		font-family: var(--font-sans);
		font-size: var(--text-small);
		color: var(--color-foreground-subtle);
	}
	.mac-row-line,
	.mac-needs :global(li > div + div),
	.mac-allowed :global(li > div + div) {
		font-size: var(--text-small);
		line-height: 20px;
	}
	.mac-row-line {
		margin-top: 4px;
		color: var(--color-foreground-muted);
		text-wrap: pretty;
	}

	/* What your server has received: unframed rows, since none is pressable. */
	.mac-said {
		min-width: 0;
	}
	.mac-said-line {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 28px;
		color: var(--color-foreground);
		text-wrap: pretty;
	}
	/* Nothing yet is a quiet note, so the empty side does not lead the page. */
	.mac-said-line.is-none {
		font-family: var(--font-sans);
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
	}
	.mac-received {
		display: flex;
		flex-direction: column;
		gap: 16px;
		margin: 24px 0 0;
		padding: 0;
		list-style: none;
	}
	/* Each row comes in as its data arrives; nothing around them moves. */
	.mac-received-row {
		display: flex;
		flex-direction: column;
		gap: 4px;
		animation: mac-arrive 0.5s var(--ease-premium) var(--delay) backwards;
	}
	.mac-received-noun {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
	}
	.mac-received-when {
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}

	.mac-waiting {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
	}

	@keyframes mac-arrive {
		from {
			opacity: 0;
			transform: translateY(8px);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.mac-received-row {
			animation: none;
		}
	}
</style>
