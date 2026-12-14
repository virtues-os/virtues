<!--
	Your accounts, the step after the devices and before Your AI chats:
	every other account the server can connect to, from the source catalog, less the two
	devices (their own steps), past chats (the Chats step) and Outlook,
	whose sign-in fails today. Pill tabs split them by kind: Accounts,
	Meetings, Bookmarks and Data downloads (the sources brought in from a
	file). A tab with no source behind it is not shown. Each tab lists its
	sources in catalog order, in two columns where there is room.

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

	A source signed in by logging in to its site (Instagram) says "Set this
	one up later in Virtues" where its Connect button would be
	(`connectsLaterInSetup`): that login needs the app's Browser pane, which
	Setup does not have.

	A failed connect is said in the step's own words, and the error itself
	goes to the console.

	Continue moves on. It acknowledges the server's `connect_world` step,
	which the server counts done once something is also sending, and records
	on this device whether anything was connected (`setup.pass`). Meet
	yourself comes after, so what is connected here is in the week it
	reads.
-->
<script lang="ts">
	import { onMount } from "svelte";
	import Button from "$lib/components/Button.svelte";
	import PillTabs from "$lib/components/PillTabs.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import ApiKeyConnectModal from "$lib/components/sources/ApiKeyConnectModal.svelte";
	import ImportCard from "$lib/components/sources/ImportCard.svelte";
	import { connectIntent, connectsLaterInSetup, reloadOnReturn } from "$lib/components/sources/connectDispatch";
	import {
		listCredentials,
		listSourceCatalog,
		type Credential,
		type SourceCatalogItem,
	} from "$lib/api/client";
	import { isImportSource } from "$lib/imports";
	import { sourceMark } from "$lib/sources/brands";
	import MarkTile from "$lib/components/sources/MarkTile.svelte";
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

	type Kind = "accounts" | "meetings" | "bookmarks" | "downloads";
	const KINDS: { value: Kind; label: string }[] = [
		{ value: "accounts", label: "Accounts" },
		{ value: "meetings", label: "Meetings" },
		{ value: "bookmarks", label: "Bookmarks" },
		{ value: "downloads", label: "Data downloads" },
	];
	/** The catalog names no kind, so the tabs group by source. A source
	 *  not named here is an account, or a data download when it comes from
	 *  a file. */
	const MEETINGS = new Set(["fathom", "fireflies", "granola"]);
	const BOOKMARKS = new Set(["github", "x", "youtube", "instagram"]);
	function kindOf(s: SourceCatalogItem): Kind {
		if (isImportSource(s.id)) return "downloads";
		if (MEETINGS.has(s.id)) return "meetings";
		if (BOOKMARKS.has(s.id)) return "bookmarks";
		return "accounts";
	}

	let catalog = $state<SourceCatalogItem[]>([]);
	let picked = $state<Kind>("accounts");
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

	/** The tabs that have a source behind them, and the one showing: the
	 *  one picked, else the first. */
	const tabs = $derived(KINDS.filter((k) => catalog.some((s) => kindOf(s) === k.value)));
	const kind = $derived(tabs.some((t) => t.value === picked) ? picked : (tabs[0]?.value ?? "accounts"));
	const shown = $derived(catalog.filter((s) => kindOf(s) === kind));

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
	/** Rows rise in turn, but the whole list is in within about a third of
	 *  a second however long it is. */
	const stagger = $derived(Math.min(0.04, 0.32 / Math.max(1, shown.length)));
</script>

<StepFrame
	title="Add your accounts"
	subtitle="Each one fills in more of your week before {setup.assistantName} reads it."
>
	{#if loading}
		<p>Reading what your server can connect to…</p>
	{:else}
		<div class="more-room">
			{#if tabs.length > 1}
				<div class="more-tabs">
					<PillTabs label="Kind of account" value={kind} options={tabs} onchange={(k) => (picked = k)} scroll />
				</div>
			{/if}
			{#if shown.length}
					<ul class="more-list" aria-label={tabs.find((t) => t.value === kind)?.label ?? "Accounts"}>
						{#each shown as s, i (s.id)}
							{@const on = s.credential_count > 0}
							{@const names = on ? accountNames(s) : []}
							{@const mark = sourceMark(s.id, s.icon)}
							<li class="more-row" class:more-row-wide={!on && importing === s.id} style="--more-d: {0.04 + i * stagger}s">
								<div class="more-head">
									<MarkTile {mark} class="more-tile" />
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
			{/if}
		</div>
	{/if}

	{#if error}<p role="alert">{error}</p>{/if}

	{#snippet actions()}
		<Button disabled={moving} loading={moving} onclick={() => moveOn(anyConnected ? "continued" : "skipped")}>Continue</Button>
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
	/* The list is as wide as the design's, and narrower on a phone. A
	   width, because setup.css caps a step's children at 760px and that
	   rule outranks a max-width here. */
	.more-room {
		container-type: inline-size;
		width: min(100%, 640px);
	}
	.more-tabs {
		margin-bottom: 20px;
	}

	/* The rows, two columns between hairlines, one column where two would
	   crowd. They rise in turn; the list itself does not fade. */
	.more-list {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		column-gap: 32px;
		margin: 0;
		padding: 0;
		list-style: none;
		border-top: 1px solid var(--color-border-subtle);
	}
	.more-row {
		border-bottom: 1px solid var(--color-border-subtle);
		animation: more-rise 0.4s var(--ease-premium) var(--more-d) backwards;
	}
	/* A row with its import form open takes the whole width. */
	.more-row-wide {
		grid-column: 1 / -1;
	}
	@container (max-width: 560px) {
		.more-list {
			grid-template-columns: minmax(0, 1fr);
		}
	}
	.more-head {
		display: flex;
		align-items: center;
		gap: 12px;
		box-sizing: border-box;
		min-height: 64px;
		padding: 16px 4px;
	}
	/* The source's mark, in the tile Sources draws it in, at the top of a
	   row whose accounts run to several lines. */
	.more-head :global(.more-tile) {
		align-self: flex-start;
	}
	.more-words {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.more-name {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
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
		max-width: 140px;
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
		animation: more-fade var(--motion-layout) var(--ease-premium) backwards;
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
	/* It takes two lines, leaving the description its room in a column. */
	.more-later {
		max-width: 120px;
	}
	.more-import {
		padding: 0 4px 16px;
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
		.more-row,
		.more-on {
			animation: none;
		}
	}
</style>
