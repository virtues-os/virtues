<!--
	Connections: every other account the server can connect to, from the
	source catalog, less the two devices (their own steps), past chats
	(the Chats step) and Outlook, whose sign-in fails today. They stand in
	one framed list per kind (accounts, meetings, bookmarks, data
	downloads), with the app's Segmented control
	to pick the kind when there is more than one. Beside them, once anything
	is connected, a second column lists what each connected source gives
	the server, from the catalog's `provides`. Before that it is empty.

	Each row leads with the source's mark, the one Sources shows
	(`sourceMark`, lib/sources/brands.ts). A connected row names its
	accounts where the description was, as a source's page in Sources does.

	Each row connects the way Sources does
	(`connectIntent`, connectDispatch.ts): an account signs in through its
	provider, a key opens the key form, and a download opens the import form
	under its row. A connected account or key source also offers "Add another
	account", which starts a fresh sign-in. The server keeps each sign-in as
	its own credential, through virtues-api's Truto route as well, so a second
	Google account sits beside the first.

	A source signed in by logging in to its site (X, Instagram) says "Set this
	one up later in Virtues" where its Connect button would be
	(`connectsLaterInSetup`): that login needs the app's Browser pane, which
	Setup does not have.

	A failed connect is said in the step's own words, and the error itself
	goes to the console.

	Moving on, with Continue or Skip, acknowledges the server's
	`connect_world` step, which it counts done once something is also sending,
	and records on this device how the step was left (`setup.pass`), so the
	Setup bar can say "Connected" or "Not now".
	It also starts the server's setup pass (POST /api/setup/pass), so the
	pass reads what the devices, chats and connections sent while the person
	reaches Meet yourself. Meet yourself starts it too; the call is
	idempotent.
-->
<script lang="ts">
	import { onMount } from "svelte";
	import Button from "$lib/components/Button.svelte";
	import Card from "$lib/components/Card.svelte";
	import Icon from "$lib/components/Icon.svelte";
	import Segmented from "$lib/components/Segmented.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import ApiKeyConnectModal from "$lib/components/sources/ApiKeyConnectModal.svelte";
	import ImportCard from "$lib/components/sources/ImportCard.svelte";
	import { connectIntent, connectsLaterInSetup, reloadOnReturn } from "$lib/components/sources/connectDispatch";
	import {
		listCredentials,
		listSourceCatalog,
		startSetupPass,
		type Credential,
		type SourceCatalogItem,
	} from "$lib/api/client";
	import { isImportSource } from "$lib/imports";
	import { sourceMark } from "$lib/sources/brands";
	import { gettingStarted } from "$lib/stores/gettingStarted.svelte";
	import { setup } from "../setup.svelte";
	import StepFrame from "../StepFrame.svelte";

	let { onnext }: { onnext: () => void } = $props();

	/** Asked on their own steps. */
	const ELSEWHERE = new Set(["mac", "ios", "chat_import"]);
	/** Not offered in Setup: signing in to Outlook fails today, because
	 *  virtues-api in production has no Outlook routes yet and the server
	 *  then answers 503.
	 *  TODO(2026-11-29): offer it again once its sign-in works. */
	const NOT_IN_SETUP = new Set(["outlook"]);

	let catalog = $state<SourceCatalogItem[]>([]);
	let credentials = $state<Credential[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let busy = $state<string | null>(null);
	let importing = $state<string | null>(null);
	let apiKey = $state<SourceCatalogItem | null>(null);
	let moving = $state(false);

	async function load() {
		try {
			const [sources, creds] = await Promise.all([listSourceCatalog(), listCredentials()]);
			catalog = sources.filter((s) => !ELSEWHERE.has(s.id) && !NOT_IN_SETUP.has(s.id));
			credentials = creds;
		} catch (e) {
			console.error("[setup] reading the source catalog failed", e);
			error = "Your server couldn't list what it connects to. You can add accounts later in Sources.";
		} finally {
			loading = false;
		}
	}
	onMount(() => void load());

	/** The names of a source's working accounts, each once. A name that only
	 *  repeats the source is left out: the key form names a key after its
	 *  source, and a sign-in whose address the server could not look up is
	 *  "Google account". */
	function accountNames(s: SourceCatalogItem): string[] {
		const generic = new Set([s.name, `${s.name} account`]);
		const names = credentials.filter((c) => c.provider === s.id && c.is_active && !generic.has(c.name)).map((c) => c.name);
		return [...new Set(names)];
	}

	/** A sign-in or key source takes a second account. A download is
	 *  imported again from its own form, and a site login waits for Sources. */
	function takesAnother(s: SourceCatalogItem): boolean {
		if (isImportSource(s.id) || connectsLaterInSetup(s)) return false;
		return s.auth_kind === "via_proxy" || s.auth_kind === "api_key";
	}

	// ── kinds ─────────────────────────────────────────────────────────────
	type Kind = "accounts" | "meetings" | "bookmarks" | "downloads";
	const KINDS: readonly { value: Kind; label: string }[] = [
		{ value: "accounts", label: "Accounts" },
		{ value: "meetings", label: "Meetings" },
		{ value: "bookmarks", label: "Bookmarks" },
		{ value: "downloads", label: "Data downloads" },
	];
	/** The catalog has no kind of its own, so the step names the sources it
	 *  knows. A source added later lands in Accounts, or in Data downloads
	 *  when it is brought in with a file. */
	const MEETINGS = new Set(["fathom", "fireflies", "granola"]);
	const BOOKMARKS = new Set(["github", "x", "instagram"]);
	function kindOf(s: SourceCatalogItem): Kind {
		if (isImportSource(s.id)) return "downloads";
		if (MEETINGS.has(s.id)) return "meetings";
		if (BOOKMARKS.has(s.id)) return "bookmarks";
		return "accounts";
	}

	let picked = $state<Kind>("accounts");
	const kinds = $derived(KINDS.filter((k) => catalog.some((s) => kindOf(s) === k.value)));
	const kind = $derived(kinds.some((k) => k.value === picked) ? picked : (kinds[0]?.value ?? "accounts"));
	const shown = $derived(catalog.filter((s) => kindOf(s) === kind));

	/** What each connected source gives the server, in catalog order. */
	const connected = $derived(
		catalog
			.filter((s) => s.credential_count > 0)
			.map((s) => ({ id: s.id, name: s.name, what: s.provides?.length ? s.provides.join(", ") : s.description })),
	);

	/** A connect that could not start, in the step's words. The server's or
	 *  browser's own text goes to the console. */
	function connectFailed(s: SourceCatalogItem, raw: unknown) {
		console.error(`[setup] connecting ${s.id} failed`, raw);
		error = `Your server couldn't start connecting ${s.name}. Check your connection and try again.`;
	}

	async function connect(s: SourceCatalogItem) {
		if (busy) return;
		busy = s.id;
		error = null;
		try {
			const intent = await connectIntent(s, { next: "/onboarding/more" });
			if (intent.kind === "api_key") apiKey = intent.source;
			else if (intent.kind === "import") importing = intent.sourceId;
			else if (intent.kind === "oauth" && intent.external) reloadOnReturn(load);
			else if (intent.kind === "error") connectFailed(s, intent.message);
		} catch (e) {
			connectFailed(s, e);
		} finally {
			busy = null;
		}
	}

	async function moveOn(how: "continued" | "skipped") {
		if (moving) return;
		moving = true;
		// Nobody waits on it. A server whose AI is not connected yet refuses
		// it (400), and Meet yourself asks again.
		startSetupPass().catch((e) => console.info("[setup] the setup pass did not start here; Meet yourself asks again", e));
		try {
			await gettingStarted.skip("connect_world", true);
		} catch (e) {
			// Moving on waits for the server's answer, but never needs a
			// yes. Without one, Setup reads the step as not done until an
			// acknowledgement lands.
			console.info("[setup] the server did not take leaving Connections", e);
		}
		setup.pass("more", how);
		moving = false;
		onnext();
	}

	const anyConnected = $derived(catalog.some((s) => s.credential_count > 0));
</script>

<StepFrame title="Add other connections" subtitle="Connect any other account you use, now or later in Sources.">
	{#if loading}
		<p>Reading what your server can connect to…</p>
	{:else}
		<div class="more-room">
			<div class="more">
				<div class="more-lists">
					{#if kinds.length > 1}
						<div class="more-kinds">
							<Segmented value={kind} options={kinds} label="Kind of connection" onchange={(k) => (picked = k)} />
						</div>
					{/if}
					{#if shown.length}
						{@const label = KINDS.find((k) => k.value === kind)?.label}
						{#key kind}
							<Card list>
								<ul aria-label={label}>
									{#each shown as s, i (s.id)}
										{@const on = s.credential_count > 0}
										{@const names = on ? accountNames(s) : []}
										{@const mark = sourceMark(s.id, s.icon)}
										<li class="more-row" style="--more-d: {0.04 + i * 0.04}s">
											<div class="more-head">
												<span class="more-tile" aria-hidden="true">
													<Icon icon={mark.icon} width="20" style={mark.color ? `color: ${mark.color}` : undefined} />
												</span>
												<span class="more-words">
													<span class="more-name">{s.name}</span>
													{#if names.length}
														{#each names as n (n)}
															<span class="more-desc more-account" title={n}>{n}</span>
														{/each}
													{:else if s.description}
														<span class="more-desc">{s.description}</span>
													{/if}
													{#if on && takesAnother(s)}
														<span class="more-another">
															<TextAction
																disabled={!!busy && busy !== s.id}
																loading={busy === s.id}
																onclick={() => connect(s)}
															>
																<span>Add another <span class="sr-only">{s.name}</span> account</span>
															</TextAction>
														</span>
													{/if}
												</span>
												<span class="more-end" class:more-end-on={on}>
													{#if on}
														<span class="more-on">Connected</span>
													{:else if connectsLaterInSetup(s)}
														<span class="more-later">Set this one up later in Virtues</span>
													{:else if importing !== s.id}
														<Button
															variant="secondary"
															disabled={!!busy && busy !== s.id}
															loading={busy === s.id}
															onclick={() => connect(s)}
															label="Connect {s.name}"
														>
															Connect
														</Button>
													{/if}
												</span>
											</div>
											{#if !on && importing === s.id}
												<div class="more-import">
													<ImportCard sourceId={s.id} />
													<p><TextAction quiet onclick={() => (importing = null)}>Close</TextAction></p>
												</div>
											{/if}
										</li>
									{/each}
								</ul>
							</Card>
						{/key}
					{/if}
				</div>

				{#if connected.length}
					<section class="more-reads" aria-label="What your server reads">
						<p class="more-reads-label">What your server reads</p>
						<ul class="more-reads-list">
							{#each connected as c (c.id)}
								<li>
									<span class="more-reads-name">{c.name}</span>
									{#if c.what}<span class="more-reads-what">{c.what}</span>{/if}
								</li>
							{/each}
						</ul>
					</section>
				{/if}
			</div>
		</div>
	{/if}

	{#if error}<p role="alert">{error}</p>{/if}

	{#snippet actions()}
		<p class="more-note">When you go on, your server starts writing up your last two weeks.</p>
		{#if anyConnected}
			<Button disabled={moving} onclick={() => moveOn("continued")}>Continue</Button>
		{:else}
			<TextAction quiet disabled={moving} onclick={() => moveOn("skipped")}>Skip for now</TextAction>
		{/if}
	{/snippet}
</StepFrame>

<ApiKeyConnectModal
	source={apiKey}
	open={apiKey !== null}
	onClose={() => (apiKey = null)}
	onSuccess={() => {
		apiKey = null;
		void load();
	}}
/>

<style>
	/* Two columns: the list of one kind, and what is connected. They stack
	   when the step is narrow. */
	.more-room {
		container-type: inline-size;
	}
	.more {
		display: grid;
		grid-template-columns: minmax(0, 584px) minmax(0, 408px);
		column-gap: 48px;
		row-gap: 40px;
		align-items: start;
	}
	@container (max-width: 760px) {
		.more {
			grid-template-columns: minmax(0, 1fr);
		}
	}
	/* The segments scroll sideways on a phone rather than push the page. */
	.more-kinds {
		max-width: 100%;
		margin-bottom: 16px;
		overflow-x: auto;
		animation: more-rise 0.5s var(--ease-premium) 0.06s backwards;
	}

	/* One kind's rows, in the app's Card list. The rows rise in turn; the
	   list itself does not fade. */
	.more-row {
		animation: more-rise 0.4s var(--ease-premium) var(--more-d) backwards;
	}
	.more-head {
		display: flex;
		align-items: center;
		gap: 16px;
		box-sizing: border-box;
		min-height: 64px;
		padding: 12px 16px;
	}
	/* The source's mark, in the tile Sources draws it in. */
	.more-tile {
		flex: none;
		align-self: flex-start;
		width: 40px;
		height: 40px;
		box-sizing: border-box;
		display: flex;
		align-items: center;
		justify-content: center;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		background: var(--color-background);
		color: var(--color-foreground);
	}
	.more-words {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.more-name {
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground);
	}
	.more-desc {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
		text-wrap: pretty;
	}
	/* One account per line. An address has no spaces to wrap at, so a long
	   one ends in an ellipsis and its title holds the whole. */
	.more-account {
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.more-another {
		margin-top: 4px;
	}
	.more-end {
		flex: none;
		display: grid;
		justify-items: end;
		min-width: 92px;
		max-width: 240px;
	}
	/* "Connected" needs no room held for a button. */
	.more-end-on {
		min-width: 0;
	}
	.more-on {
		display: block;
		max-width: 100%;
		overflow: hidden;
		font-size: var(--text-small);
		line-height: 34px;
		color: var(--color-foreground-subtle);
		white-space: nowrap;
		text-overflow: ellipsis;
		animation: more-fade 0.3s var(--ease-premium) backwards;
	}
	/* In place of the button, for a source Setup leaves for later. It wraps
	   rather than ending in an ellipsis, so the whole sentence shows. */
	.more-later {
		display: block;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
		text-align: end;
		text-wrap: balance;
	}
	/* On a phone it takes two lines, leaving the description its room. */
	@container (max-width: 480px) {
		.more-later {
			max-width: 120px;
		}
	}
	.more-import {
		padding: 0 16px 16px;
	}

	/* What is connected: a name and what it gives, per source. Each one
	   rises as it is connected; the column around them does not. */
	.more-reads {
		padding-top: 4px;
	}
	.more-reads-label {
		margin: 0 0 8px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}
	.more-reads-list {
		display: flex;
		flex-direction: column;
		gap: 12px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.more-reads-list li {
		display: flex;
		flex-direction: column;
		animation: more-rise 0.4s var(--ease-premium) backwards;
	}
	.more-reads-name {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
	}
	.more-reads-what {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
		text-wrap: pretty;
	}

	/* Beside the ways on, at their left. When the row has no room it wraps
	   onto a line of its own above them. */
	.more-note {
		flex: 1 1 280px;
		min-width: 0;
		margin: 0;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}

	@keyframes more-rise {
		from {
			opacity: 0;
			transform: translateY(8px);
		}
		to {
			opacity: 1;
			transform: translateY(0);
		}
	}
	@keyframes more-fade {
		from {
			opacity: 0;
		}
		to {
			opacity: 1;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.more-kinds,
		.more-row,
		.more-on,
		.more-reads-list li {
			animation: none;
		}
	}
</style>
