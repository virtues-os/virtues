<script lang="ts">
	/**
	 * A document (`data_content_document`): its summary, then its text, with a
	 * link to the original. A long text shows its start with "Show all".
	 */
	import Facts from "./Facts.svelte";
	import { date, longDate, str, strings } from "./format";
	import type { RecordViewProps } from "./index";
	import Panel from "./Panel.svelte";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	/** Characters of text shown before "Show all". */
	const FIRST_CHARS = 4000;

	const summary = $derived(str(row, "content_summary"));
	const text = $derived(str(row, "content") ?? "");
	let showAll = $state(false);
	const shown = $derived(showAll || text.length <= FIRST_CHARS ? text : `${text.slice(0, FIRST_CHARS).trimEnd()}…`);

	const link = $derived.by(() => {
		const u = str(row, "external_url");
		return u && /^https?:\/\//.test(u) ? u : null;
	});
	const edited = $derived(date(row, "last_modified_time"));
	const kind = $derived.by(() => {
		const k = str(row, "document_type");
		return k ? k.charAt(0).toUpperCase() + k.slice(1).replace(/_/g, " ") : null;
	});
	const tags = $derived(strings(row, "tags"));
</script>

<div class="view">
	{#if summary}<p class="summary">{summary}</p>{/if}

	{#if text}
		<Panel label="Document" foot={text.length > FIRST_CHARS ? foot : undefined}>
			<p class="text">{shown}</p>
		</Panel>
	{/if}

	<Facts
		facts={[
			kind ? { label: "Kind", value: kind } : null,
			row.is_authored === true ? { label: "Written by", value: "You" } : null,
			edited ? { label: "Last edited", value: longDate(edited) } : null,
			tags.length ? { label: "Tags", value: tags.join(", ") } : null,
			link ? { label: "Original", value: "Open the document", href: link } : null,
		]}
	/>
</div>

{#snippet foot()}
	<span>{showAll ? "The whole document" : "The start of the document"}</span>
	<button type="button" onclick={() => (showAll = !showAll)}>{showAll ? "Show less" : "Show all"}</button>
{/snippet}

<style>
	.view {
		display: flex;
		flex-direction: column;
		gap: 2.25rem;
	}
	.summary {
		margin: -1rem 0 0;
		font-size: 1rem;
		line-height: 1.55;
		color: var(--color-foreground-muted);
	}
	.text {
		margin: 0;
		padding: 1.25rem 1.4rem 1.5rem;
		font-family: var(--font-serif);
		font-size: 1.1rem;
		line-height: 1.6;
		color: var(--color-foreground);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
</style>
