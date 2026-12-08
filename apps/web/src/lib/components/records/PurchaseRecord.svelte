<script lang="ts">
	/**
	 * A bank transaction (`data_financial_transaction`) as a receipt: the amount
	 * in whole figures, where it was spent, and which account paid. The amount
	 * is stored in cents with Plaid's sign, so a negative one is money that came
	 * back and reads as a refund.
	 */
	import { getRecord } from "$lib/api/client";
	import { money, num, str } from "./format";
	import type { RecordViewProps } from "./index";
	import Panel from "./Panel.svelte";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	const amount = $derived.by(() => {
		const cents = num(row, "amount");
		return cents === null ? null : money(cents, str(row, "currency") ?? "USD");
	});

	const merchant = $derived(str(row, "merchant_name"));
	const description = $derived.by(() => {
		const d = str(row, "description");
		return d && d !== merchant ? d : null;
	});

	/** Plaid sends a category as a list ("Food and Drink", "Restaurants") or as primary and detailed codes. */
	const category = $derived.by(() => {
		const c = row.category;
		const words = (s: string) => {
			const w = s.replace(/_/g, " ").trim();
			return w === w.toUpperCase() ? w.charAt(0) + w.slice(1).toLowerCase() : w;
		};
		if (Array.isArray(c)) return c.filter((x): x is string => typeof x === "string").map(words).join(", ") || null;
		if (c && typeof c === "object") {
			const o = c as Record<string, unknown>;
			const p = typeof o.primary === "string" ? words(o.primary) : null;
			return p ?? null;
		}
		if (typeof c === "string") return words(c);
		return str(row, "merchant_category");
	});

	const CHANNEL: Record<string, string> = { "in store": "In person", online: "Online", other: "Other" };
	const channel = $derived.by(() => {
		const c = str(row, "payment_channel")?.toLowerCase();
		return c ? (CHANNEL[c] ?? c) : null;
	});

	let account = $state<string | null>(null);
	$effect(() => {
		const id = str(row, "account_id");
		account = null;
		if (!id) return;
		getRecord("data_financial_account", id)
			.then((a) => {
				const r = a.row;
				const name = [str(r, "institution_name"), str(r, "account_name")].filter(Boolean).join(" ");
				const mask = str(r, "mask");
				account = [name, mask ? `ending ${mask}` : null].filter(Boolean).join(", ") || null;
			})
			// The receipt reads fine without its account line.
			.catch(() => (account = null));
	});

	const lines = $derived(
		[
			description ? { label: "Description", value: description } : null,
			category ? { label: "Category", value: category } : null,
			account ? { label: "Account", value: account } : null,
			channel ? { label: "Paid", value: channel } : null,
			{ label: "Status", value: row.is_pending === true ? "Pending" : "Posted" },
		].filter((l): l is { label: string; value: string } => l !== null),
	);
</script>

<Panel label="Receipt">
	<div class="total">
		{#if amount}
			<span class="amount">{amount.text}</span>
			{#if amount.refund}<span class="refund">Refund</span>{/if}
		{/if}
		{#if merchant}<span class="merchant">{merchant}</span>{/if}
	</div>
	<dl class="lines">
		{#each lines as l (l.label)}
			<div><dt>{l.label}</dt><dd>{l.value}</dd></div>
		{/each}
	</dl>
</Panel>

<style>
	.total {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.35rem;
		padding: 2rem 1.4rem 1.6rem;
		border-bottom: 1px dashed var(--color-border);
	}
	.amount {
		font-family: var(--font-serif);
		font-size: 2.75rem;
		line-height: 1;
		color: var(--color-foreground);
		font-variant-numeric: lining-nums;
	}
	.refund {
		font-size: 0.8rem;
		color: var(--color-primary);
	}
	.merchant {
		font-size: 0.95rem;
		color: var(--color-foreground-muted);
	}
	.lines {
		margin: 0;
		padding: 0.6rem 1.4rem 1rem;
	}
	.lines div {
		display: flex;
		justify-content: space-between;
		gap: 1.5rem;
		padding: 0.55rem 0;
		font-size: 0.9rem;
	}
	.lines div + div {
		border-top: 1px solid var(--color-border);
	}
	dt {
		color: var(--color-foreground-subtle);
	}
	dd {
		margin: 0;
		color: var(--color-foreground);
		text-align: right;
		overflow-wrap: anywhere;
	}
</style>
