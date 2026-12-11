<script lang="ts">
	/**
	 * An email (`data_communication_email`) as a letter: who it was from and to,
	 * then the body. A long body shows its start with "Show all". Gmail's labels
	 * arrive as codes (CATEGORY_PERSONAL), so they are turned into words.
	 */
	import Facts from "./Facts.svelte";
	import { str, strings } from "./format";
	import type { RecordViewProps } from "./index";
	import Panel from "./Panel.svelte";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	/** Characters of body shown before "Show all". */
	const FIRST_CHARS = 3000;

	const from = $derived.by(() => {
		const name = str(row, "from_name");
		const email = str(row, "from_email");
		return name && email && name !== email ? `${name} <${email}>` : (name ?? email);
	});

	function people(names: string[], emails: string[]): string {
		return emails
			.map((e, i) => (names[i] && names[i] !== e ? `${names[i]} <${e}>` : e))
			.concat(names.slice(emails.length))
			.join(", ");
	}
	const to = $derived(people(strings(row, "to_names"), strings(row, "to_emails")));
	const cc = $derived(people([], strings(row, "cc_emails")));

	const body = $derived(str(row, "body") ?? str(row, "body_preview") ?? "");
	let showAll = $state(false);
	const shown = $derived(showAll || body.length <= FIRST_CHARS ? body : `${body.slice(0, FIRST_CHARS).trimEnd()}…`);

	const direction = $derived.by(() => {
		const d = str(row, "direction")?.toLowerCase();
		if (!d) return null;
		return d.startsWith("out") || d === "sent" ? "You sent it" : "You received it";
	});

	/** Gmail codes as words. UNREAD and the like are state, already shown elsewhere. */
	const SKIP_LABELS = new Set(["UNREAD", "STARRED", "SENT", "DRAFT"]);
	const labels = $derived(
		strings(row, "labels")
			.filter((l) => !SKIP_LABELS.has(l))
			.map((l) => {
				const w = l.replace(/^CATEGORY_/, "").replace(/_/g, " ");
				return w === w.toUpperCase() ? w.charAt(0) + w.slice(1).toLowerCase() : w;
			}),
	);
</script>

<div class="view">
	<Panel label="Email" foot={body.length > FIRST_CHARS ? foot : undefined}>
		<dl class="envelope">
			{#if from}<div><dt>From</dt><dd>{from}</dd></div>{/if}
			{#if to}<div><dt>To</dt><dd>{to}</dd></div>{/if}
			{#if cc}<div><dt>Cc</dt><dd>{cc}</dd></div>{/if}
		</dl>
		{#if shown}
			<p class="body">{shown}</p>
		{:else}
			<p class="body empty">This email has no text.</p>
		{/if}
	</Panel>

	<Facts
		facts={[
			direction ? { label: "Direction", value: direction } : null,
			labels.length ? { label: "Labels", value: labels.join(", ") } : null,
			row.has_attachments === true ? { label: "Attachments", value: "Yes" } : null,
			row.is_starred === true ? { label: "Starred", value: "Yes" } : null,
		]}
	/>
</div>

{#snippet foot()}
	<span>{showAll ? "The whole email" : "The start of the email"}</span>
	<button type="button" onclick={() => (showAll = !showAll)}>{showAll ? "Show less" : "Show all"}</button>
{/snippet}

<style>
	.view {
		display: flex;
		flex-direction: column;
		gap: 2.25rem;
	}
	.envelope {
		margin: 0;
		padding: 0.9rem 1.4rem;
		border-bottom: 1px solid var(--color-border);
		display: flex;
		flex-direction: column;
		gap: 0.35rem;
	}
	.envelope div {
		display: grid;
		grid-template-columns: 3rem 1fr;
		gap: 0.75rem;
		font-size: 0.88rem;
	}
	dt {
		color: var(--color-foreground-subtle);
	}
	dd {
		margin: 0;
		color: var(--color-foreground);
		overflow-wrap: anywhere;
	}
	.body {
		margin: 0;
		padding: 1.25rem 1.4rem 1.5rem;
		font-size: 0.95rem;
		line-height: 1.65;
		color: var(--color-foreground);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.body.empty {
		color: var(--color-foreground-subtle);
	}
</style>
