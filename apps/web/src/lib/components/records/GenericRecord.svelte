<script lang="ts">
	/**
	 * Any record type without a view of its own: its fields as a plain list of
	 * labels and values. The bookkeeping columns your server writes for itself
	 * (where a row came from, when it was written) and nested objects are left
	 * to the Data view. A list of words, such as tags, reads as one line.
	 */
	import Icon from "$lib/components/Icon.svelte";
	import { recordFields, recordTitle, renderValue } from "$lib/utils/recordFields";
	import type { RecordViewProps } from "./index";

	let { record }: RecordViewProps = $props();

	/** Columns about the row rather than the thing it records. */
	const BOOKKEEPING = /^(source_|created_at$|updated_at$|is_archived$|deleted_at_source$|metadata$|entities$|record_id$)/;

	/** "is_active" as "Active", "account_name" as "Account name": sentence case, like the other views. */
	function label(key: string): string {
		const words = key.replace(/^(is|has)_/, "").replace(/_/g, " ");
		return words.charAt(0).toUpperCase() + words.slice(1);
	}

	const fields = $derived(
		recordFields(record, recordTitle(record.row, record.display_name))
			// The page heading already shows the lead time.
			.filter((f) => !BOOKKEEPING.test(f.key) && f.key !== record.timestamp_column)
			.flatMap((f) => {
				if (Array.isArray(f.value)) {
					const words = f.value.filter((v): v is string | number => typeof v === "string" || typeof v === "number");
					return words.length === f.value.length ? [{ ...f, value: words.join(", ") }] : [];
				}
				return f.value && typeof f.value === "object" ? [] : [f];
			}),
	);
</script>

{#if fields.length}
	<dl class="fields">
		{#each fields as f (f.key)}
			{@const r = renderValue(f.value)}
			<div class="field">
				<dt>{label(f.key)}</dt>
				<dd>
					{#if r.kind === "link"}
						<a href={r.text} target="_blank" rel="noopener noreferrer">{r.text}<Icon icon="mynaui:external-link" width="12" /></a>
					{:else}
						{r.text}
					{/if}
				</dd>
			</div>
		{/each}
	</dl>
{:else}
	<p class="empty">This record has nothing more to show here. Switch to Data to see every column.</p>
{/if}

<style>
	.fields {
		margin: 0;
		border-top: 1px solid var(--color-border);
	}
	.field {
		display: grid;
		grid-template-columns: 180px 1fr;
		gap: 1.5rem;
		padding: 0.85rem 0;
		border-bottom: 1px solid var(--color-border);
	}
	dt {
		font-size: 0.8rem;
		color: var(--color-foreground-subtle);
		padding-top: 0.1rem;
	}
	dd {
		margin: 0;
		font-size: 0.95rem;
		line-height: 1.55;
		color: var(--color-foreground);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	a {
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
		color: var(--color-primary);
		text-decoration: none;
		word-break: break-all;
	}
	a:hover {
		text-decoration: underline;
	}
	.empty {
		margin: 0;
		font-size: 0.9rem;
		color: var(--color-foreground-subtle);
	}
	@media (max-width: 640px) {
		.field {
			grid-template-columns: 1fr;
			gap: 0.25rem;
		}
	}
</style>
