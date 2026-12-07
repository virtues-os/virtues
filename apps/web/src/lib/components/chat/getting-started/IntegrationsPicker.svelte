<!--
	The integrations step, inline in the chat. A short table of the sources
	that pay off first, each with one line of what it holds and one button.
	Connecting happens in a modal over the room or, for OAuth, in the
	browser — never on a page beside it: the whole setup is this one
	conversation (Adam, 2026-09-14).

	The rows and their whys come from the same catalog and editorial layer
	the Sources room uses (sources-copy.ts), so the two cannot drift. Three
	rows lead; the rest of the catalog unfolds here, in place, on request.
-->
<script lang="ts">
	import Icon from "$lib/components/Icon.svelte";
	import type DevicePairModalType from "$lib/components/sources/DevicePairModal.svelte";
	import type ApiKeyConnectModalType from "$lib/components/sources/ApiKeyConnectModal.svelte";
	import { connectIntent, reloadOnReturn } from "$lib/components/sources/connectDispatch";
	import { copyFor } from "$lib/components/onboarding/document/sources-copy";
	import { isImportSource } from "$lib/imports";
	import { listSourceCatalog, listCredentials, type SourceCatalogItem, type Credential } from "$lib/api/client";
	import { gettingStarted } from "$lib/stores/gettingStarted.svelte";
	import { GETTING_STARTED_CHAT_ID } from "./getting-started";
	import Button from "$lib/components/Button.svelte";

	/** The three that lead, in order. Everything else waits behind "Show all". */
	const LEAD = ["mac", "ios", "google"];

	let catalog = $state<SourceCatalogItem[]>([]);
	let credentials = $state<Credential[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let showAll = $state(false);
	let busy = $state<string | null>(null);

	// Modal state — one at a time, over the room.
	let pair = $state<{ deviceType: "ios" | "mac"; displayName: string } | null>(null);
	let apiKey = $state<SourceCatalogItem | null>(null);

	// This picker sits in the chat home, which every launch draws first, so
	// its two modals load the first time one is asked for and stay mounted,
	// keeping their open and close animations. The pairing modal brings the
	// whole pairing flow with it.
	let DevicePairModal = $state<typeof DevicePairModalType | null>(null);
	let ApiKeyConnectModal = $state<typeof ApiKeyConnectModalType | null>(null);
	$effect(() => {
		if (pair && !DevicePairModal) {
			void import("$lib/components/sources/DevicePairModal.svelte").then((m) => (DevicePairModal = m.default));
		}
	});
	$effect(() => {
		if (apiKey && !ApiKeyConnectModal) {
			void import("$lib/components/sources/ApiKeyConnectModal.svelte").then((m) => (ApiKeyConnectModal = m.default));
		}
	});

	async function load() {
		try {
			const [src, creds] = await Promise.all([listSourceCatalog(), listCredentials()]);
			catalog = src;
			credentials = creds;
			error = null;
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			loading = false;
		}
	}
	void load();

	/** Lead rows first, in LEAD order; then the rest by the catalog's own. */
	const rows = $derived.by(() => {
		const byId = new Map(catalog.map((s) => [s.id, s]));
		const lead = LEAD.map((id) => byId.get(id)).filter((s): s is SourceCatalogItem => !!s);
		if (!showAll) return lead;
		// Imports take a file the person downloads, so they live in Sources.
		const rest = catalog.filter((s) => !LEAD.includes(s.id) && !isImportSource(s.id));
		return [...lead, ...rest];
	});

	function connected(s: SourceCatalogItem): boolean {
		return s.credential_count > 0;
	}

	/* The nudge. Naming the best thing NOT yet connected is worth more than
	   "connect more": it is specific, it changes as they go, and it stops the
	   moment there is nothing useful left to say. In LEAD order, which is
	   value order — the Mac needs no account and holds the most, the phone
	   holds where a life actually happened, Google holds the correspondence. */
	const NUDGE: Record<string, string> = {
		mac: "Your Mac holds the most, and it needs no account.",
		ios: "Your phone holds where you went and who you called.",
		google: "Google adds your mail and calendar.",
	};
	const count = $derived(rows.filter(connected).length);
	const nextWorth = $derived(
		LEAD.map((id) => catalog.find((s) => s.id === id))
			.filter((s): s is SourceCatalogItem => !!s && !connected(s))
			.map((s) => NUDGE[s.id])
			.find(Boolean) ?? null,
	);
	function detailFor(s: SourceCatalogItem): string | null {
		const names = [...new Set(credentials.filter((c) => c.provider === s.id && c.is_active).map((c) => c.name))];
		if (names.length === 0) return null;
		return names.length > 1 ? `${names.length} accounts` : names[0];
	}

	async function connect(s: SourceCatalogItem) {
		if (busy) return;
		busy = s.id;
		error = null;
		try {
			const intent = await connectIntent(s, { next: `/chat/${GETTING_STARTED_CHAT_ID}` });
			if (intent.kind === "pair") pair = { deviceType: intent.deviceType, displayName: intent.displayName };
			else if (intent.kind === "api_key") apiKey = intent.source;
			else if (intent.kind === "oauth" && intent.external) reloadOnReturn(refresh);
			else if (intent.kind === "import")
				error = "This takes a file you download yourself, so it is done in Sources rather than here. Everything else on this list is one button.";
			else if (intent.kind === "error") error = intent.message;
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			busy = null;
		}
	}

	async function refresh() {
		await Promise.all([load(), gettingStarted.refresh()]);
	}
</script>

<div class="picker">
	{#if loading}
		<p class="quiet-line">Looking at what your server can connect to…</p>
	{:else}
		<ul class="rows">
			{#each rows as s (s.id)}
				{@const copy = copyFor(s.id, s.description ?? "")}
				{@const on = connected(s)}
				<li class="row" class:on>
					<span class="mark" aria-hidden="true">
						{#if on}<Icon icon="mynaui:check" width="14" />{:else if s.icon}<Icon icon={s.icon} width="16" />{/if}
					</span>
					<span class="what">
						<span class="name">{s.name}</span>
						<span class="why">{on ? (detailFor(s) ?? "Connected") : copy.why}</span>
					</span>
					{#if on}
						<span class="state">Connected</span>
					{:else}
						<Button variant="secondary" onclick={() => connect(s)} disabled={busy === s.id}>
							{busy === s.id ? "…" : "Connect"}
						</Button>
					{/if}
				</li>
			{/each}
		</ul>
		{#if nextWorth}
			<p class="nudge">
				{count === 0 ? "Nothing connected yet." : count === 1 ? "1 connected." : `${count} connected.`}
				{nextWorth}
			</p>
		{/if}
		{#if !showAll}
			<Button variant="ghost" onclick={() => (showAll = true)}>Show the rest</Button>
		{/if}
		{#if error}<p class="error">{error}</p>{/if}
	{/if}
</div>

{#if DevicePairModal}
	<DevicePairModal
		deviceType={pair?.deviceType ?? "ios"}
		displayName={pair?.displayName ?? ""}
		open={pair !== null}
		onClose={() => (pair = null)}
		onSuccess={() => {
			pair = null;
			void refresh();
		}}
	/>
{/if}
{#if ApiKeyConnectModal}
	<ApiKeyConnectModal
		source={apiKey}
		open={apiKey !== null}
		onClose={() => (apiKey = null)}
		onSuccess={() => {
			apiKey = null;
			void refresh();
		}}
	/>
{/if}

<style>
	.picker {
		margin: 0.625rem 0 0.25rem;
		max-width: 34rem;
	}
	.rows {
		list-style: none;
		margin: 0;
		padding: 0;
		border-top: 1px solid var(--color-border);
	}
	.row {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		padding: 0.6rem 0;
		border-bottom: 1px solid var(--color-border);
	}
	.mark {
		width: 1.25rem;
		display: inline-flex;
		justify-content: center;
		color: var(--color-foreground-subtle);
		flex: none;
	}
	.row.on .mark {
		color: var(--color-foreground);
	}
	.what {
		display: flex;
		flex-direction: column;
		gap: 0.1rem;
		min-width: 0;
		flex: 1;
	}
	.name {
		font-size: 1rem;
		color: var(--color-foreground);
	}
	.why {
		font-size: 0.875rem;
		color: var(--color-foreground-muted);
	}
	.state {
		flex: none;
		font-size: 0.875rem;
		color: var(--color-foreground-subtle);
	}
	.quiet-line,
	.nudge {
		margin: 0.875rem 0 0;
		font-size: 0.875rem;
		color: var(--color-foreground-muted);
	}
	.error {
		margin: 0.25rem 0 0;
		font-size: 0.875rem;
		color: var(--color-foreground-muted);
	}
	.nudge {
		margin: 0.875rem 0 0;
		font-size: 0.875rem;
		color: var(--color-foreground-muted);
	}
	.error {
		color: var(--color-error, #9a2b2e);
	}
</style>
