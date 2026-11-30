<!--
	Connect your AI, the step after You and before the devices. The Mac, the
	phone, the chats and the connections all send data that the server's AI
	reads as it arrives, so AI is connected before any of them. It is
	required with no way past: everything the assistant does needs AI.

	THREE CHOICES, as native radios: a Virtues subscription (chosen when the
	page opens), your ChatGPT plan (ChatGptPlan, the same sign-in Settings
	mounts) and your own AI. The ChatGPT plan is hidden while
	`chatgptPlanOffer.shown` is false (`$lib/api/chatgptPlan`). The way forward follows the choice. Signing in
	to an account that already pays is a link under the subscription,
	because it is not another kind of AI. The prices are written here and in
	BillingSettings: the app has no price source to read them from.

	YOUR OWN AI, WITHOUT A COMMAND LINE. Saving the key carries the app's
	owner proof (api/owner_proof.rs), which the app signs with this device's
	key without an extra step, so setup never sends anyone to a command line
	for it.

	DONE IS A STATE. Once the server reports `connect_ai` done, by any of the
	paths or because it already was, the step says so and offers the way on.
	Saving your own AI's key is the server saying so too: the step shows it
	done even if the getting-started read lags, and Continue reads the
	server again until it agrees, since Setup's order follows that read.
	Nothing advances on its own.

	ONE REQUEST AT A TIME. While the sign-in email is sending or checkout is
	starting, the choices and the main way are off, and every await checks
	`gen`, which each change of choice bumps, so an answer that lands late
	cannot act under another choice.

	ERRORS. Each says what happened and how to fix it in this page's words,
	and the raw text goes to the console. ChatGptPlan does the same for its
	sign-in: it shows only sentences written for the person.

	THE LAYOUT. Wide, the choices are one framed list on the left with what
	the chosen one needs under it (the email, the ChatGPT sign-in, the
	address and key), and the right column says what the choice means: who
	answers and what it can't do. The page shows no sample answer, because
	any answer it showed would be an invented day. The main way on is in the
	sheet's bottom right, the ChatGPT sign-in's too: ChatGptPlan hands its
	button over (`onbutton`). Narrow, the right column goes under the left.
-->
<script lang="ts">
	import { onDestroy, onMount } from "svelte";
	import { openExternal } from "$lib/tauri/bridge";
	import { ApiError, setupLinkPoll, setupLoginStart, setByoKey } from "$lib/api/client";
	import { startCheckout } from "$lib/api/checkout";
	import { gettingStarted } from "$lib/stores/gettingStarted.svelte";
	import ChatGptPlan, { type ChatGptPlanButton } from "$lib/components/ai/ChatGptPlan.svelte";
	import { chatgptPlanOffer } from "$lib/api/chatgptPlan";
	import Button from "$lib/components/Button.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import StepFrame from "../StepFrame.svelte";
	import { setup } from "../setup.svelte";

	let { onnext }: { onnext: () => void } = $props();

	type Mode = "choose" | "checkout" | "signin" | "sending" | "mailed" | "endpoint" | "saving";
	let mode = $state<Mode>("choose");
	/** Which way the assistant thinks, as chosen on the page. */
	type Pick = "sub" | "chatgpt" | "byo";
	let pick = $state<Pick>("sub");
	/** Checkout is being asked for: the choices and the main way wait. */
	let starting = $state(false);
	/** Bumped by every change of choice and by Back. A request that answers
	 *  after it moved acts on nothing. */
	let gen = 0;
	const locked = $derived(starting || mode === "checkout" || mode === "saving" || mode === "sending");
	function choose(next: Pick) {
		if (locked) return;
		gen += 1;
		// A sign-in link still being waited for belongs to the subscription:
		// left running, it would open checkout under another choice.
		stop();
		pick = next;
		error = null;
		intent = "signin";
		mode = next === "byo" ? "endpoint" : "choose";
		if (next === "byo") focusField("setup-endpoint");
	}

	let error = $state<string | null>(null);
	let timer: ReturnType<typeof setInterval> | null = null;

	let email = $state("");
	let endpointUrl = $state("");
	let apiKey = $state("");
	let chatModel = $state("");
	/** "Chat model" waits behind More options: almost nobody needs it. */
	let moreOptions = $state(false);
	let checkoutUrl = $state<string | null>(null);
	/** Why the email field is open: to sign in, or as the first half of
	 *  subscribing (a checkout needs an account to belong to). */
	let intent = $state<"signin" | "subscribe">("signin");

	const emailValid = $derived(/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email.trim()));
	const endpointValid = $derived(/^https?:\/\/\S+/.test(endpointUrl.trim()) && apiKey.trim().length > 0);

	// Unknown until the first read lands; an older box (404) has no such
	// state and is treated as set up, the way the store treats it.
	const loaded = $derived(gettingStarted.loaded);
	/** Your server took your own AI's key: `setByoKey` answered ok. */
	let byoSaved = $state(false);
	/** What the server said about the address as it saved the key, mapped. */
	let byoWarning = $state<string | null>(null);
	const done = $derived(gettingStarted.loaded && (gettingStarted.aiConnected || byoSaved));
	const via = $derived(gettingStarted.step("connect_ai")?.via ?? (byoSaved ? "byo" : null));
	/** ChatGptPlan's main button, drawn with the ways on. */
	let planButton = $state<ChatGptPlanButton | null>(null);
	/** Signed in already (before pairing, or earlier), with no subscription on
	 *  the account, or with the account service out of reach: signing in
	 *  again would change nothing. */
	const signedIn = $derived(via === "linked" || via === "unchecked");
	/** The server couldn't ask Virtues whether the account pays. It says so
	 *  in the step's own words (getting_started.rs `UNCHECKED_DETAIL`). */
	const unchecked = $derived(via === "unchecked" ? (gettingStarted.step("connect_ai")?.detail ?? null) : null);
	/** Named on You, the step before. */
	const name = $derived(setup.assistantName);

	onMount(() => {
		void gettingStarted.refresh();
	});

	// While the ChatGPT choice is showing, this page reads the server every
	// few seconds, on every platform, and shows the step done once the server
	// says AI is connected. Away from the desktop app that is how it learns
	// of a sign-in made on the Mac; in the desktop app `onconnected` also
	// reads it at once.
	$effect(() => {
		if (pick !== "chatgpt" || done) return;
		const id = setInterval(() => void gettingStarted.refresh(), 5000);
		return () => clearInterval(id);
	});

	/** The field waiting to be focused once it renders. Cleared on destroy,
	 *  so no try runs after the page is gone. */
	let focusTimer: ReturnType<typeof setTimeout> | null = null;
	function focusField(id: string) {
		if (focusTimer) clearTimeout(focusTimer);
		let tries = 0;
		const grab = () => {
			focusTimer = null;
			const el = document.getElementById(id);
			if (el) return el.focus();
			if (tries++ < 12) focusTimer = setTimeout(grab, 16);
		};
		focusTimer = setTimeout(grab, 0);
	}

	/** Bumped by every stop(), so a tick still awaiting the server when its
	    poll was stopped or replaced cannot act on the new state. */
	let pollGen = 0;
	function stop() {
		if (timer) clearInterval(timer);
		timer = null;
		pollGen += 1;
	}
	/** Polls in a row that failed before this page stops and says so: about
	 *  fifteen seconds of a server that can't reach Virtues. */
	const POLL_FAILURES = 5;
	function poll() {
		stop();
		const gen = pollGen;
		let failures = 0;
		timer = setInterval(async () => {
			try {
				const d = await setupLinkPoll<{ status: string }>();
				if (gen !== pollGen) return;
				failures = 0;
				if (d.status === "ready") {
					stop();
					// Paid accounts resolve as already subscribed; a new or
					// unpaid account goes on to checkout.
					await subscribe(true);
				} else if (d.status === "expired" || d.status === "none") {
					stop();
					mode = "choose";
					intent = "signin";
					error = "That sign-in link expired. Ask for a new one to go on.";
				}
			} catch (e) {
				if (gen !== pollGen) return;
				failures += 1;
				console.warn("[setup] checking the sign-in link failed", e);
				if (failures < POLL_FAILURES) return;
				stop();
				mode = "signin";
				error =
					"Your server couldn't reach Virtues to check the sign-in link. Check your server's internet connection, then ask for a new link.";
			}
		}, 3000);
	}
	function back() {
		gen += 1;
		stop();
		error = null;
		intent = "signin";
		mode = "choose";
	}
	function openSignIn() {
		error = null;
		intent = "signin";
		mode = "signin";
		focusField("setup-email");
	}

	/** Wait for the subscription to land. Ten minutes of checks: long
	 *  enough for a card and a 3-D Secure prompt. */
	function pollPaid() {
		stop();
		const gen = pollGen;
		let ticks = 0;
		timer = setInterval(async () => {
			ticks += 1;
			await gettingStarted.refresh();
			if (gen !== pollGen) return;
			if (gettingStarted.aiConnected) stop();
			else if (ticks >= 120) {
				stop();
				mode = "choose";
				intent = "signin";
				error =
					"This page stopped waiting for checkout after ten minutes. If you paid, choose Continue to checkout and it finds your subscription. If not, try again.";
			}
		}, 5000);
	}
	/** Open checkout for the linked account. An unlinked server signs in
	 *  first; `afterSignIn` is the second try, once the link is ready. */
	async function subscribe(afterSignIn = false) {
		if (starting) return;
		const mine = gen;
		error = null;
		starting = true;
		try {
			const r = await startCheckout();
			if (mine !== gen) return;
			if (r.kind === "opened") {
				checkoutUrl = r.url;
				mode = "checkout";
				// After an emailed sign-in the browser already shows a checkout
				// link on the attach page, so this one waits for a click.
				if (!afterSignIn) void openExternal(r.url);
				pollPaid();
			} else if (r.kind === "needs_signin" && !afterSignIn) {
				intent = "subscribe";
				mode = "signin";
				focusField("setup-email");
			} else if (r.kind === "needs_signin") {
				// The link said ready, but the server holds no account key: the
				// sign-in didn't reach it. Another link is the fix.
				mode = "signin";
				intent = "subscribe";
				error = "Your sign-in finished, but your server didn't get linked to the account. Ask for a new link and open it again.";
			} else if (r.kind === "already_subscribed") {
				await gettingStarted.refresh();
			} else {
				console.error("[setup] checkout did not open:", r.message, r.code);
				mode = "choose";
				intent = "signin";
				error =
					r.code === "atlas_unreachable"
						? "Virtues couldn't open checkout. Check your server's internet connection and try again."
						: "Virtues couldn't open checkout. Try again in a minute.";
			}
		} catch (e) {
			if (mine !== gen) return;
			console.error("[setup] checkout did not open", e);
			mode = "choose";
			intent = "signin";
			error = NO_SERVER;
		} finally {
			starting = false;
		}
	}
	async function signIn() {
		if (!emailValid || mode === "sending") return;
		const mine = gen;
		error = null;
		mode = "sending";
		try {
			const d = await setupLoginStart<{ status: string }>(email.trim());
			if (mine !== gen) return;
			if (d.status === "sent") {
				mode = "mailed";
				poll();
			} else {
				mode = "signin";
				if (d.status === "rate_limited") error = "Virtues has sent that email too many links. Try again in an hour.";
				else {
					console.error("[setup] the sign-in link was not sent:", d.status);
					error = "Virtues couldn't send a link to that email. Check the address and try again.";
				}
			}
		} catch (e) {
			if (mine !== gen) return;
			console.error("[setup] the sign-in link was not sent", e);
			mode = "signin";
			error = signInError(e);
		}
	}
	/** Why the sign-in link wasn't sent, by the code the server answered
	 *  with (api/setup.rs). */
	function signInError(e: unknown): string {
		if (!(e instanceof ApiError) || e.status === 0) return NO_SERVER;
		switch (e.message) {
			case "invalid_email":
				return "That isn't an email address Virtues can send to. Check it and try again.";
			case "atlas_unreachable":
				return "Your server couldn't reach Virtues to send the link. Check your server's internet connection, then try again.";
			case "login_failed":
				return "Virtues couldn't send a link to that email. Wait a minute, then try again.";
			default:
				return "Your server couldn't send the sign-in link. Try again.";
		}
	}
	async function saveEndpoint() {
		mode = "saving";
		error = null;
		let saved: { warning?: string } | null;
		try {
			saved = await setByoKey<{ warning?: string } | null>({
				endpoint_url: endpointUrl.trim(),
				api_key: apiKey,
				// `chat` is the Standard slot's old name. Every box reads it
				// (a renamed one maps it to `standard`); a box older than the
				// rename reads nothing else.
				models: chatModel.trim() ? { chat: chatModel.trim() } : {},
			});
		} catch (e) {
			console.error("[setup] saving your own AI failed", e);
			mode = "endpoint";
			error = byoError(e);
			return;
		}
		// The server took the key, so the step is done whatever the next
		// read says. A read that lags or fails only delays `via`.
		apiKey = "";
		byoSaved = true;
		setup.aiSavedHere = true;
		if (saved?.warning) {
			console.warn("[setup] your own AI saved with a warning:", saved.warning);
			byoWarning = chatModel.trim()
				? `Your server saved the key, but the address refused a test call for ${chatModel.trim()}. If replies fail, check the address and the model name in Settings → Models → Your own AI provider.`
				: "Your server saved the key, but the address refused a test call with Virtues' model name. If replies fail, enter your provider's model name under Chat in Settings → Models → Your own AI provider.";
		}
		mode = "endpoint";
		await gettingStarted.refresh().catch((e) => console.warn("[setup] reading the server after saving failed", e));
	}

	/** The server's own read says AI is connected. Setup's order follows it. */
	const serverSaysDone = () => gettingStarted.unsupported || gettingStarted.step("connect_ai")?.status === "done";
	/** Reading the server again before going on, after your own AI's key. */
	let leaving = $state(false);
	let leaveTimer: ReturnType<typeof setTimeout> | null = null;
	/** Continue. After your own AI's key the server's read may still lag,
	 *  and Setup would send the person back here. So this reads it again, up
	 *  to five times a second apart, and goes on once it agrees. */
	async function goOn() {
		if (leaving) return;
		if (byoSaved && !serverSaysDone()) {
			leaving = true;
			byoWarning = null;
			for (let i = 0; i < 5 && !serverSaysDone(); i++) {
				if (i > 0) await new Promise<void>((r) => (leaveTimer = setTimeout(r, 1000)));
				await gettingStarted.refresh().catch((e) => console.warn("[setup] reading the server failed", e));
			}
			leaving = false;
			if (!serverSaysDone()) {
				byoWarning = "Your server saved the key but hasn't confirmed it yet. Wait a moment, then choose Continue again.";
				return;
			}
		}
		onnext();
	}

	/** Why your own AI wasn't saved, in this page's words. The server's
	 *  refusals (api/settings_byo.rs) are mapped by what they say. */
	function byoError(e: unknown): string {
		const said = e instanceof Error ? e.message : "";
		if (e instanceof ApiError && e.status === 400) {
			if (/wouldn't take that key/i.test(said)) return "That address answered, but it wouldn't take the key. Check the key and try again.";
			if (/couldn't reach/i.test(said)) return "Your server couldn't reach that address. Check the address and try again.";
			if (/over https/i.test(said)) return "Your server can only reach that address over https. Change it to start with https://, then try again.";
			return "Your server couldn't use that address. Enter the full address of your model, starting with https://, then try again.";
		}
		return "Your server couldn't save your AI. Check your connection and try again.";
	}

	/** What each choice means, for the column beside the choices: who
	 *  answers, then what it covers and can't do (docs/understand/byo-ai.md). */
	const MEANS: Record<Pick, { who: string; lines: string[] }> = $derived({
		sub: {
			who: `${name} answers with Virtues AI.`,
			// No line about where requests go or what providers keep: retention
			// is a per-model choice (privacy-boundary.md), and the manual is
			// where that is written down, not this page.
			lines: [
				"Virtues AI is the set of models your server uses to read each day, write it up and find what you ask for.",
				"Your server picks a model for each kind of work. You can change any of them in Settings.",
			],
		},
		chatgpt: {
			who: `${name} answers with the models your ChatGPT plan includes.`,
			lines: [
				"Its use counts against your plan's limits. A ChatGPT plan can't make pictures or take audio.",
				"Web search, place search and bank connections still need a subscription.",
			],
		},
		byo: {
			who: `${name} answers with your own AI, at the address you give.`,
			lines: [
				"Any service that answers OpenAI-style chat completions works: a gateway such as OpenRouter, a provider's own API, or Ollama.",
				"Your server sends your assistant's requests to that provider, which keeps them under its own terms.",
				"Web search, place search and bank connections still need a subscription.",
			],
		},
	});

	/** The page itself couldn't reach the server. */
	const NO_SERVER = "This page couldn't reach your server. Check that it's on, then try again.";

	onDestroy(() => {
		stop();
		gen += 1;
		if (focusTimer) clearTimeout(focusTimer);
		if (leaveTimer) clearTimeout(leaveTimer);
	});
</script>

<StepFrame
	title={done
		? via === "byo"
			? "Your server is using your own AI"
			: via === "subscription"
				? "You've set up your subscription"
				: via === "chatgpt_plan"
					? "Your server is using your ChatGPT plan"
					: "Your AI is connected"
		: "Connect your AI"}
	subtitle={done ? `${name} can answer now.` : "Your server uses AI to read what arrives, write up your days and answer you."}
>
	{#if !loaded}
		<p>Checking your server…</p>
	{:else if done}
		{#if byoWarning}<p class="ai-note">{byoWarning}</p>{/if}
	{:else}
		<div class="ai">
			<div class="ai-choose">
				<fieldset class="ai-list" disabled={locked}>
					<legend>How {name} thinks</legend>
					<label>
						<input type="radio" name="how" value="sub" checked={pick === "sub"} onchange={() => choose("sub")} />
						<span class="ai-q">A Virtues subscription, $29 a month<span class="ai-tag">Recommended</span></span>
						<span class="ai-sub">Virtues is tuned for the models it picks: their system prompts, evals and benchmarks, with official support. You can still use any model.</span>
						<span class="ai-sub">Includes $20 of AI each month, plus bank data, places, maps and remote access. Need more? Top up anytime, with no markup on AI.</span>
					</label>
					{#if chatgptPlanOffer.shown}
						<label>
							<input type="radio" name="how" value="chatgpt" checked={pick === "chatgpt"} onchange={() => choose("chatgpt")} />
							<span class="ai-q">Your ChatGPT plan</span>
							<span class="ai-sub">Sign in with ChatGPT, and your server uses the models your plan includes.</span>
						</label>
					{/if}
					<label>
						<input type="radio" name="how" value="byo" checked={pick === "byo"} onchange={() => choose("byo")} />
						<span class="ai-q">Your own AI. You pay your provider.</span>
						<span class="ai-sub">An API key from a provider, or a model you run yourself. It covers your assistant.</span>
					</label>
				</fieldset>

				{#if pick === "chatgpt"}
					<!-- ChatGptPlan is plain on purpose, styled by the page around it. -->
					<div class="ai-follow ai-plan">
						<ChatGptPlan onconnected={() => void gettingStarted.refresh()} onbutton={(b) => (planButton = b)} />
					</div>
				{/if}

				{#if pick === "sub" && mode === "checkout"}
					<p class="ai-follow">
						Finish in the window that opened. This page picks up on its own, and Virtues charges nothing until you
						confirm there.
					</p>
				{:else if pick === "sub" && mode === "choose"}
					<p class="ai-follow ai-note">
						{unchecked
							? unchecked
							: signedIn
								? "You're signed in, and your account has no subscription yet. You'll confirm in your browser."
								: "Virtues confirms your email first, then you confirm in your browser."}
					</p>
				{/if}

				{#if !signedIn && pick === "sub" && mode === "choose"}
					<p class="ai-toggle">
						<TextAction disabled={starting} onclick={openSignIn}>I already have an account</TextAction>
					</p>
				{/if}

				{#if mode === "signin" || mode === "sending"}
					<form
						id="ai-signin"
						class="ai-follow ai-email"
						onsubmit={(e) => {
							e.preventDefault();
							void signIn();
						}}
					>
						{#if intent === "subscribe"}
							<p>First, your email. Virtues sends a link, and checkout opens once you've opened it.</p>
						{/if}
						<label>
							Email
							<input
								id="setup-email"
								type="email"
								bind:value={email}
								placeholder="you@example.com"
								autocomplete="email"
								disabled={mode === "sending"}
							/>
						</label>
					</form>
				{:else if mode === "mailed"}
					<p class="ai-follow">
						{intent === "subscribe"
							? `A link is on its way to ${email.trim()}. Open it and confirm on the page it opens, then continue to checkout.`
							: `A sign-in link is on its way to ${email.trim()}. Open it and confirm on the page it opens, and this page picks up on its own.`}
					</p>
				{:else if mode === "endpoint" || mode === "saving"}
					<form
						id="ai-byo"
						class="ai-follow ai-byo"
						onsubmit={(e) => {
							e.preventDefault();
							if (endpointValid) void saveEndpoint();
						}}
					>
						<label>
							Address
							<input
								id="setup-endpoint"
								type="url"
								bind:value={endpointUrl}
								placeholder="https://openrouter.ai/api/v1/chat/completions"
								disabled={mode === "saving"}
							/>
						</label>
						<label>
							API key
							<input
								type="password"
								bind:value={apiKey}
								placeholder="sk-…"
								autocomplete="off"
								aria-describedby="ai-key-help"
								disabled={mode === "saving"}
							/>
						</label>
						<p id="ai-key-help" class="ai-help">Your server stores the key encrypted.</p>
						{#if moreOptions || chatModel}
							<label class="ai-wide">
								Chat model
								<input bind:value={chatModel} placeholder="Leave empty for the default" disabled={mode === "saving"} />
							</label>
							<p class="ai-help">Only if this address uses a different name for its model. Your server uses it for chat, background work and deep research.</p>
						{:else}
							<p class="ai-wide"><TextAction quiet onclick={() => (moreOptions = true)}>More options</TextAction></p>
						{/if}
					</form>
				{/if}

				{#if error}
					<p class="ai-follow" role="alert">{error}</p>
				{/if}
			</div>

			<!-- What the chosen answer means. No sample answer: any the page
			     showed would be a day nobody lived. -->
			<section class="ai-means" aria-label="What this choice means" aria-live="polite">
				{#key pick}
					<p class="ai-who">{MEANS[pick].who}</p>
					{#each MEANS[pick].lines as line (line)}
						<p class="ai-line">{line}</p>
					{/each}
				{/key}
			</section>
		</div>
	{/if}

	{#snippet actions()}
		{#if loaded && done}
			<Button loading={leaving} onclick={() => void goOn()}>Continue</Button>
		{:else if loaded && pick === "sub" && mode === "checkout"}
			{#if checkoutUrl}
				<TextAction quiet onclick={() => checkoutUrl && void openExternal(checkoutUrl)}>Open checkout again</TextAction>
			{/if}
			<TextAction quiet onclick={back}>Back</TextAction>
		{:else if loaded && (mode === "signin" || mode === "sending")}
			<TextAction quiet disabled={mode === "sending"} onclick={back}>Back</TextAction>
			<!-- The form's own submit, so Return in the field sends it. -->
			<Button type="submit" form="ai-signin" disabled={!emailValid} loading={mode === "sending"}>
				{intent === "subscribe" ? "Email me a link" : "Email me a sign-in link"}
			</Button>
		{:else if loaded && mode === "mailed"}
			<TextAction quiet onclick={back}>Back</TextAction>
		{:else if loaded && pick === "sub"}
			<Button loading={starting} onclick={() => void subscribe()}>Continue to checkout</Button>
		{:else if loaded && pick === "chatgpt" && planButton}
			<Button disabled={planButton.disabled} onclick={() => planButton?.press()}>{planButton.label}</Button>
		{:else if loaded && (mode === "endpoint" || mode === "saving")}
			<Button type="submit" form="ai-byo" disabled={!endpointValid} loading={mode === "saving"}>Connect my AI</Button>
		{/if}
	{/snippet}
</StepFrame>

<style>
	.ai-tag {
		margin-left: 8px;
		font-family: var(--font-sans);
		padding: 0 8px;
		border-radius: var(--radius-full);
		background: color-mix(in srgb, var(--color-primary) 14%, transparent);
		color: var(--color-primary);
		font-size: var(--text-caption);
		line-height: 20px;
		vertical-align: middle;
	}
	/* The choices on the left, what the chosen one means on the right, as
	   the 1280 x 800 design: 560 and 440 across the 1040px column. */
	.ai {
		container-type: inline-size;
		display: grid;
		grid-template-columns: minmax(0, 14fr) minmax(0, 11fr);
		gap: 40px;
		align-items: start;
	}
	.ai-choose > :last-child {
		margin-bottom: 0;
	}
	.ai-list {
		max-width: none;
		margin: 0;
	}
	/* A row: the radio, the answer in the serif, its line under it. */
	.ai-list > label {
		padding-top: 12px;
		padding-bottom: 12px;
	}
	.ai-list input[type="radio"] {
		width: 16px;
		height: 16px;
		vertical-align: -2px;
	}
	.ai-q {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
		color: var(--color-foreground);
	}
	.ai-sub {
		display: block;
		margin-top: 4px;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
		text-wrap: pretty;
	}
	.ai-follow {
		margin-top: 16px;
		animation: ai-rise 0.4s var(--ease-premium) backwards;
	}
	.ai-note,
	.ai-help {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
	}
	.ai-note {
		margin-bottom: 4px;
	}
	.ai-toggle {
		margin-top: 0;
		font-size: var(--text-small);
	}
	.ai-email {
		max-width: 320px;
	}
	.ai-byo {
		display: grid;
		grid-template-columns: minmax(0, 1fr) 200px;
		gap: 0 12px;
	}
	.ai-byo > label,
	.ai-email > label {
		margin: 0;
	}
	.ai-byo .ai-help,
	.ai-byo .ai-wide {
		grid-column: 1 / -1;
		margin: 8px 0 0;
	}
	.ai-byo .ai-wide + .ai-help {
		margin-top: 4px;
	}
	/* ChatGptPlan's own title repeats the row just picked. */
	.ai-plan :global(h2) {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
		white-space: nowrap;
	}
	.ai-plan :global(p) {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.ai-plan :global(h3) {
		margin: 0 0 8px;
		font-size: var(--text-label);
		font-weight: 500;
	}

	.ai-means {
		padding-top: 4px;
	}
	.ai-who {
		margin: 0 0 12px;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
		color: var(--color-foreground);
		text-wrap: pretty;
		animation: ai-rise 0.4s var(--ease-premium) backwards;
	}
	.ai-line {
		margin: 0 0 12px;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
		animation: ai-rise 0.4s var(--ease-premium) 0.06s backwards;
	}

	/* Narrow, each column spans the grid, so what the choice means comes
	   under the choices. */
	@container (max-width: 760px) {
		.ai-choose,
		.ai-means {
			grid-column: 1 / -1;
		}
	}
	@container (max-width: 480px) {
		.ai-byo {
			grid-template-columns: minmax(0, 1fr);
		}
		.ai-byo > label + label {
			margin-top: 12px;
		}
	}

	@keyframes ai-rise {
		from {
			opacity: 0;
			transform: translateY(4px);
		}
		to {
			opacity: 1;
			transform: translateY(0);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.ai-follow,
		.ai-who,
		.ai-line {
			animation: none;
		}
	}
</style>
