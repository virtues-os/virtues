<!--
	Use your ChatGPT plan: sign in with ChatGPT so the server's text work
	(chat, day pages, project suggestions and the rest of the text roles) goes
	to the models the person's plan includes. Setup's Connect your AI step and
	Settings mount it, plain: text, native buttons and status in words, styled
	by the page around it.

	The sign-in runs in three hops (`$lib/api/chatgptPlan`): the server starts
	an attempt and returns OpenAI's authorize URL, the desktop app opens it in
	the browser and catches OpenAI's redirect on 127.0.0.1:1455
	(`chatGptSignIn`, src-tauri/src/chatgpt_plan.rs), and the server finishes
	with the code. Only the desktop app can catch the redirect, so a browser or
	the phone says where to sign in instead.

	Pressing the button again while the browser is open starts a fresh attempt,
	for someone who closed the tab. The app stops the earlier wait, and this
	page ignores what the earlier attempt returns.

	The warning is the one place the product says where plan requests go: it
	sits where the person chooses the plan. It says only what
	agents/build/privacy-boundary.md allows: the requests go to OpenAI under
	the person's ChatGPT account, outside the zero data retention Virtues AI
	asks for. OpenAI's Sign in with ChatGPT docs require `store: false` and
	name no retention period or terms for plan usage, so the warning claims
	neither. The words "Using ChatGPT plan" are the model picker's
	(settings/ModelRows.svelte), as OpenAI asks.

	A plan whose sign-in ended still holds the text work, which the server
	refuses until the person signs in again or signs out, so that state
	offers both.

	After the first sign-in on a server, OpenAI's UI guidelines ask for a
	one-time confirmation titled "You're using your ChatGPT plan" with a Got
	it action. The server says when it is due (`confirmation_due`) and records
	Got it (`confirmChatGptPlan`), so it shows once per server, on whichever
	device opens this first. It sits inline with the rest of this component,
	plain like it, so Setup and Settings style it as they style the rest.

	A host can draw the main button itself (`onbutton`): Setup puts it with
	its step's other ways on, at the corner of the sheet. Then this component
	draws no Continue with ChatGPT, and tells the host what the button says,
	whether it is off, and what pressing it does, or null while there is no
	button to show. Without `onbutton` it draws the button itself.

	A callback that carried an OAuth error instead of a code goes to the
	server too (`error` on finish). The server ends the attempt, words the
	refusal, and forgets a saved registration OpenAI no longer accepts, so
	pressing Continue with ChatGPT again registers anew.

	ERRORS. Every failure goes to the console as it came. The page shows a
	sentence only when it was written for the person: a refusal this
	server's ChatGPT routes sent as JSON (api/chatgpt_plan/mod.rs), or one of
	the app's own sentences (src-tauri/src/chatgpt_plan.rs). Anything that
	repeats OpenAI's or the system's own text is mapped to this page's
	words, and anything else shows the fallback for what was being done.
-->
<script lang="ts" module>
	/** The main button, for a host that draws it (`onbutton`). */
	export interface ChatGptPlanButton {
		label: string;
		disabled: boolean;
		press: () => void;
	}
</script>

<script lang="ts">
	import { onMount } from 'svelte';
	import {
		confirmChatGptPlan,
		finishChatGptSignIn,
		getChatGptPlan,
		signOutChatGpt,
		startChatGptSignIn,
		type ChatGptPlanStatus,
	} from '$lib/api/chatgptPlan';
	import { ApiError } from '$lib/api/client';
	import { chatGptSignIn, chatGptSignInSupport } from '$lib/tauri/bridge';

	/** `onsignedout` lets a host page that says where calls go (ByoPage)
	 *  stop naming the plan. `onbutton` hands the main button to the host
	 *  (see the note above). */
	let {
		onconnected,
		onsignedout,
		onbutton,
	}: {
		onconnected?: () => void;
		onsignedout?: () => void;
		onbutton?: (button: ChatGptPlanButton | null) => void;
	} = $props();

	const WARNING =
		"Your server sends your assistant's text requests to OpenAI under your ChatGPT account. They aren't covered by the zero data retention Virtues AI asks for, and OpenAI's docs don't say how long OpenAI keeps them.";

	let status = $state<ChatGptPlanStatus | null>(null);
	let support = $state<'ready' | 'update' | 'elsewhere' | null>(null);
	type Phase = 'idle' | 'starting' | 'waiting' | 'finishing' | 'signing-out';
	let phase = $state<Phase>('idle');
	let note = $state<string | null>(null);
	let problem = $state<string | null>(null);
	/** The newest sign-in. An older one that returns late is ignored. */
	let attempt = 0;

	/** The app's sign-in failures that are whole sentences for the person
	 *  (`chatGptSignIn` in the bridge passes them on as errors). */
	const APP_SENTENCES = new Set([
		'Sign in from the Virtues app on your Mac.',
		'Another app on this computer is using port 1455, which ChatGPT\'s sign-in needs. Quit that app and try again. Codex signs in on the same port.',
		'Signing in took longer than 5 minutes, so it stopped. Try again.',
		'Your server sent a sign-in address that is not a secure web address. Try again.',
		"ChatGPT's sign-in came back without a code. Try again.",
	]);
	/** Failures that end in someone else's text, mapped by how they start. */
	const MAPPED: [RegExp, string][] = [
		[/OpenAI said:/, "ChatGPT didn't sign you in. Choose Continue with ChatGPT to try again."],
		[/^Your browser could not open ChatGPT's sign-in page/, "Your browser couldn't open ChatGPT's sign-in page. Try again."],
		[/^Virtues (could not listen|stopped listening) for ChatGPT's sign-in/, "Virtues couldn't listen for ChatGPT's sign-in on this computer. Quit and reopen the Virtues app, then try again."],
		[/^The sign-in stopped unexpectedly/, 'The sign-in stopped unexpectedly. Try again.'],
	];

	/** What to show for a failure, in words written for the person. The raw
	 *  failure goes to the console. */
	function reason(e: unknown, fallback: string): string {
		console.error('[chatgpt plan]', e);
		const said = e instanceof Error ? e.message : typeof e === 'string' ? e : '';
		for (const [pattern, words] of MAPPED) if (pattern.test(said)) return words;
		// A refusal this server's ChatGPT routes wrote, or a sentence the
		// app's client wrote itself (no body). A proxy's page arrives as text.
		if (e instanceof ApiError && said && typeof e.body !== 'string') return said;
		if (!(e instanceof ApiError) && APP_SENTENCES.has(said)) return said;
		return fallback;
	}

	onMount(async () => {
		const [where, read] = await Promise.allSettled([chatGptSignInSupport(), getChatGptPlan()]);
		support = where.status === 'fulfilled' ? where.value : 'elsewhere';
		if (read.status === 'fulfilled') {
			status = read.value;
		} else if ((read.reason as { status?: number } | null)?.status === 404) {
			console.warn('[chatgpt plan] this server has no ChatGPT plan routes', read.reason);
			problem = "Your server can't use a ChatGPT plan yet. Update your server, then try again.";
		} else {
			problem = reason(read.reason, "Your server couldn't say whether your ChatGPT plan is connected. Try again.");
		}
	});

	async function signIn() {
		const mine = ++attempt;
		note = null;
		problem = null;
		phase = 'starting';
		try {
			const started = await startChatGptSignIn();
			if (mine !== attempt) return;
			phase = 'waiting';
			const callback = await chatGptSignIn(started.auth_url);
			if (mine !== attempt) return;
			phase = 'finishing';
			const done = await finishChatGptSignIn(
				callback.error
					? {
							state: callback.state,
							error: callback.error,
							...(callback.errorDescription ? { error_description: callback.errorDescription } : {}),
						}
					: {
							code: callback.code,
							state: callback.state,
							...(callback.clientId ? { client_id: callback.clientId } : {}),
						},
			);
			if (mine !== attempt) return;
			status = {
				connected: true,
				sign_in_ended: false,
				email: done.email,
				plan: done.plan,
				models: status?.models ?? [],
				slot_models: status?.slot_models ?? {},
				confirmation_due: done.confirmation_due ?? false,
			};
			phase = 'idle';
			onconnected?.();
		} catch (e) {
			if (mine !== attempt) return;
			problem = reason(e, 'Signing in with ChatGPT stopped. Try again.');
			phase = 'idle';
		}
	}

	/** The main button, while there is one to press. */
	const button = $derived<ChatGptPlanButton | null>(
		status && !status.connected && support === 'ready'
			? { label: 'Continue with ChatGPT', disabled: phase === 'starting' || phase === 'finishing', press: () => void signIn() }
			: null,
	);
	$effect(() => {
		onbutton?.(button);
	});
	$effect(() => () => onbutton?.(null));

	async function signOut() {
		note = null;
		problem = null;
		phase = 'signing-out';
		try {
			const done = await signOutChatGpt();
			status = {
				connected: false,
				sign_in_ended: false,
				email: null,
				plan: null,
				models: [],
				slot_models: {},
				confirmation_due: false,
			};
			note = done?.warning || 'Signed out. Your assistant no longer uses your ChatGPT plan.';
			onsignedout?.();
		} catch (e) {
			problem = reason(e, "Your server couldn't sign out of ChatGPT. Try again.");
		} finally {
			phase = 'idle';
		}
	}

	/** Got it: hidden at once, and recorded on the server so no device shows
	 *  it again. A failed save says so, and the confirmation returns the next
	 *  time this page opens. */
	async function dismissConfirmation() {
		if (status) status = { ...status, confirmation_due: false };
		problem = null;
		try {
			await confirmChatGptPlan();
		} catch (e) {
			problem = reason(e, "Your server couldn't save that, so this message may show again.");
		}
	}
</script>

<h2>Use your ChatGPT plan</h2>
<p>
	Sign in with your ChatGPT account. Your assistant uses the models your plan includes, and its use counts against
	your plan's limits.
</p>
<p>{WARNING}</p>

{#snippet signOutButton()}
	<p><button type="button" disabled={phase === 'signing-out'} onclick={signOut}>Sign out</button></p>
{/snippet}

{#if status?.connected}
	{#if status.confirmation_due}
		<section aria-labelledby="chatgpt-plan-confirmation">
			<h3 id="chatgpt-plan-confirmation">You're using your ChatGPT plan</h3>
			<p>
				Your assistant's chat and background writing now use your ChatGPT plan and count against its limits. You can
				manage its usage in ChatGPT's settings.
			</p>
			<p><button type="button" onclick={dismissConfirmation}>Got it</button></p>
		</section>
	{/if}
	<p role="status">{status.email ? `Signed in as ${status.email}.` : 'Signed in to ChatGPT.'}</p>
	{@render signOutButton()}
{:else if status}
	{#if status.sign_in_ended}
		<p role="status">
			Your ChatGPT sign-in has ended, so your assistant can't answer with your plan. Sign in again, or sign out to
			stop using your plan.
		</p>
	{/if}
	{#if support === 'ready'}
		{#if !onbutton}
			<p>
				<button type="button" disabled={phase === 'starting' || phase === 'finishing'} onclick={signIn}
					>Continue with ChatGPT</button
				>
			</p>
		{/if}
		{#if phase === 'waiting'}
			<p role="status">
				Finish signing in on ChatGPT's page in your browser. If you closed it, press Continue with ChatGPT again.
			</p>
		{:else if phase === 'finishing'}
			<p role="status">Finishing the sign-in…</p>
		{/if}
	{:else if support === 'update'}
		<p>Update the Virtues app to sign in with ChatGPT.</p>
	{:else if support === 'elsewhere'}
		<p>Sign in from the Virtues app on your Mac.</p>
	{/if}
	{#if status.sign_in_ended}
		{@render signOutButton()}
	{/if}
{/if}

{#if note}
	<p role="status">{note}</p>
{/if}
{#if problem}
	<p role="alert">{problem}</p>
{/if}
