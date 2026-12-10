<script lang="ts">
	import { usePageWidth } from "$lib/stores/pageWidth.svelte";
	import { copyText } from "$lib/utils/clipboard";
	import type { Tab } from "$lib/tabs/types";
	import Icon from "$lib/components/Icon.svelte";
	import { getRecord, type TypedRecord } from "$lib/api/client";
	import { formatRecordDate, HIDDEN_FIELD, recordTitle } from "$lib/utils/recordFields";
	import { CONVERSATION_MEMBERS, conversationRoute, getConversationOf } from "$lib/conversations/api";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import Segmented from "$lib/components/Segmented.svelte";
	import { recordView, viewTitle } from "$lib/components/records";

	let { tab }: { tab: Tab } = $props();

	// Record shows the record as a person reads it (lib/components/records), and
	// Data shows its raw columns. The choice is the person's, kept across
	// records and visits.
	type Mode = "record" | "data";
	const MODE_KEY = "virtues:record-view";
	const MODES = [
		{ value: "record", label: "Record" },
		{ value: "data", label: "Data" },
	] as const;
	let mode = $state<Mode>(readMode());
	function readMode(): Mode {
		try {
			return localStorage.getItem(MODE_KEY) === "data" ? "data" : "record";
		} catch {
			return "record";
		}
	}
	function pickMode(m: Mode) {
		mode = m;
		try {
			localStorage.setItem(MODE_KEY, m);
		} catch {
			// Private windows refuse storage; the choice lasts for this page.
		}
	}

	const width = usePageWidth(() => "reading");

	// Route: /record/<record_type>/<record_id>. The id may itself contain slashes in
	// theory; record type is the first segment, the rest is the id.
	const parsed = $derived.by(() => {
		const m = tab.route.match(/^\/record\/([a-z0-9_]+)\/(.+)$/);
		return { ontology: m?.[1] ?? "", recordId: m?.[2] ?? "" };
	});

	let record = $state<TypedRecord | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);

	$effect(() => {
		const { ontology, recordId } = parsed;
		if (!ontology || !recordId) {
			error = "Malformed record link.";
			loading = false;
			return;
		}
		loading = true;
		error = null;
		record = null;
		getRecord(ontology, recordId)
			.then((r) => {
				record = r;
			})
			.catch((e) => {
				error = e instanceof Error ? e.message : "Failed to load record";
			})
			.finally(() => {
				loading = false;
			});
	});

	const row = $derived(record?.row ?? {});

	const table = $derived(record ? record.table_name || record.ontology : "");
	const title = $derived(viewTitle(table, row) ?? recordTitle(row, record?.display_name ?? "Record"));

	// The lead timestamp (from the record type's declared timestamp column).
	const timestamp = $derived.by(() => {
		const v = record ? row[record.timestamp_column] : undefined;
		return typeof v === "string" || typeof v === "number" ? formatRecordDate(v) : null;
	});

	const View = $derived(recordView(table));

	// The tab opens named after the table, from the route alone; once the row is
	// here it takes the record's own title, as a conversation's tab does.
	$effect(() => {
		if (record) windowShellStore.updateTab(tab.id, { label: title });
	});

	// Every column as stored, but the search plumbing: an embedding is a wall of
	// numbers nobody reads.
	const columns = $derived(Object.entries(row).filter(([k]) => !HIDDEN_FIELD.test(k)));
	function raw(v: unknown): string {
		return typeof v === "string" ? v : JSON.stringify(v, null, 2);
	}

	let copied = $state(false);
	async function copyJson() {
		try {
			await copyText(JSON.stringify(Object.fromEntries(columns), null, 2));
			copied = true;
			setTimeout(() => (copied = false), 1500);
		} catch {
			copied = false;
		}
	}

	// A message, an email or an AI chat turn names the conversation it is part
	// of. The records API takes a table name in place of a record type name, so
	// either may be in the route.
	let partOf = $state<{ id: string; label: string } | null>(null);
	$effect(() => {
		const { ontology, recordId } = parsed;
		partOf = null;
		if (!CONVERSATION_MEMBERS.has(ontology)) return;
		getConversationOf(recordId)
			.then((c) => (partOf = c))
			.catch(() => (partOf = null));
	});

	function openConversation(e: MouseEvent, route: string, label: string) {
		if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return;
		e.preventDefault();
		windowShellStore.openTabFromRoute(route, { label });
	}
</script>

<div class="data-view">
	<div style:max-width={width.css} class="inner">
		{#if loading}
			<div class="state">Loading record…</div>
		{:else if error}
			<div class="state error">
				<Icon icon="mynaui:danger-circle" width="16" />
				<span>{error}</span>
			</div>
		{:else if record}
			<header class="head">
				<div class="eyebrow-row">
					<div class="eyebrow">
						<Icon icon="mynaui:database" width="12" />
						<span>{record.display_name}</span>
					</div>
					<Segmented label="Show this record as" value={mode} options={MODES} onchange={pickMode} />
				</div>
				<h1 class="title" data-page-heading>{title}</h1>
				{#if timestamp}
					<div class="meta">{timestamp}</div>
				{/if}
				{#if partOf}
					{@const to = conversationRoute(partOf.id, parsed.recordId)}
					<div class="meta">
						Part of <a href={to} onclick={(e) => partOf && openConversation(e, to, partOf.label)}>{partOf.label}</a>
					</div>
				{/if}
			</header>

			{#if mode === "record"}
				<View {record} />
			{:else}
				<dl class="columns">
					{#each columns as [key, value] (key)}
						<div class="column">
							<dt>{key}</dt>
							<dd class:null={value === null}>{raw(value)}</dd>
						</div>
					{/each}
				</dl>
			{/if}

			<footer class="foot">
				<span class="id-chip">{record.ontology} · {record.record_id}</span>
				{#if mode === "data"}
					<button type="button" class="copy" onclick={copyJson}>{copied ? "Copied" : "Copy JSON"}</button>
				{/if}
			</footer>
		{/if}
	</div>
</div>

<style>
	.data-view {
		width: 100%;
		height: 100%;
		overflow-y: auto;
	}
	.inner {
		margin: 0 auto;
		padding: 3.5rem 2rem 6rem;
	}

	.state {
		color: var(--color-foreground-subtle);
		font-size: 0.9rem;
		padding: 2rem 0;
	}
	.state.error {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		color: var(--color-error);
	}

	.head {
		margin-bottom: 2.5rem;
	}
	.eyebrow-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 1rem;
		margin-bottom: 0.75rem;
	}
	.eyebrow-row .eyebrow {
		margin-bottom: 0;
	}
	.eyebrow {
		display: inline-flex;
		align-items: center;
		gap: 0.35rem;
		font-family: var(--font-mono);
		font-size: 0.7rem;
		color: var(--color-foreground-subtle);
		margin-bottom: 0.75rem;
	}
	/* 400, not 500: the serif ships one cut, so a weight request stays inside the
	   family and returns the regular with no warning (agents/build/design.md, "Type").
	   Nothing is lost — the rank here is already carried by size and ink, 28px in
	   full foreground over an 11px mono eyebrow and a subtle dateline. */
	.title {
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 1.75rem;
		line-height: 1.2;
		margin: 0;
		color: var(--color-foreground);
	}
	.meta {
		margin-top: 0.5rem;
		font-size: 0.85rem;
		color: var(--color-foreground-subtle);
	}

	.meta a {
		color: var(--color-foreground);
		text-decoration: none;
	}

	.meta a:hover {
		color: var(--color-primary);
	}

	.columns {
		margin: 0;
		border-top: 1px solid var(--color-border);
	}
	.column {
		display: grid;
		grid-template-columns: 180px 1fr;
		gap: 1.5rem;
		padding: 0.7rem 0;
		border-bottom: 1px solid var(--color-border);
	}
	.column dt {
		font-family: var(--font-mono);
		font-size: 0.75rem;
		color: var(--color-foreground-subtle);
		padding-top: 0.1rem;
		overflow-wrap: anywhere;
	}
	/* Values wrap rather than scroll sideways, keeping a JSON value's own
	   indentation; a URL is one unbreakable token, so it breaks anywhere. */
	.column dd {
		margin: 0;
		font-family: var(--font-mono);
		font-size: 0.78rem;
		line-height: 1.55;
		color: var(--color-foreground);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.column dd.null {
		color: var(--color-foreground-subtle);
	}

	.foot {
		margin-top: 2.5rem;
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 1rem;
	}
	.copy {
		background: none;
		border: 0;
		padding: 0.3rem 0;
		font: inherit;
		font-size: 0.8rem;
		color: var(--color-primary);
		cursor: pointer;
	}
	.copy:hover {
		text-decoration: underline;
	}
	.id-chip {
		font-family: var(--font-mono);
		font-size: 0.7rem;
		color: var(--color-foreground-subtle);
		opacity: 0.7;
	}

	@media (max-width: 640px) {
		.inner {
			padding: 2rem 1.25rem 4rem;
		}
		.column {
			grid-template-columns: 1fr;
			gap: 0.25rem;
		}
	}
</style>
