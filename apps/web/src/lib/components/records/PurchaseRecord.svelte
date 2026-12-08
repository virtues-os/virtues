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
	import FigurePanel from "./FigurePanel.svelte";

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
			description ? { label: "On your statement", value: description } : null,
			category ? { label: "Category", value: category } : null,
			account ? { label: "Account", value: account } : null,
			channel ? { label: "Paid", value: channel } : null,
			{ label: "Status", value: row.is_pending === true ? "Pending" : "Posted" },
		],
	);
</script>

<FigurePanel label="Receipt" figure={amount?.text ?? null} note={amount?.refund ? "Refund" : null} {lines} />
