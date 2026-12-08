<script lang="ts">
	/**
	 * One item of an online order (`data_financial_purchase`) as a receipt. The
	 * item is the page title, so the total leads, with the shop under it, then
	 * how many at what price and the order's status.
	 */
	import FigurePanel from "./FigurePanel.svelte";
	import { money, num, str } from "./format";
	import type { RecordViewProps } from "./index";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	const currency = $derived(str(row, "currency") ?? "USD");
	const quantity = $derived(num(row, "quantity"));
	const unit = $derived(num(row, "unit_price_cents"));
	const total = $derived(num(row, "total_cents") ?? (unit !== null ? unit * (quantity ?? 1) : null));
	const status = $derived.by(() => {
		const s = str(row, "status");
		return s ? s.charAt(0).toUpperCase() + s.slice(1).toLowerCase().replace(/_/g, " ") : null;
	});
</script>

<FigurePanel
	label="Order"
	figure={total !== null ? money(total, currency).text : null}
	note={str(row, "merchant_name")}
	lines={[
		quantity && quantity > 1 && unit !== null
			? { label: "Quantity", value: `${quantity} at ${money(unit, currency).text} each` }
			: quantity
				? { label: "Quantity", value: String(quantity) }
				: null,
		status ? { label: "Status", value: status } : null,
		str(row, "order_id") ? { label: "Order number", value: str(row, "order_id") ?? "" } : null,
	]}
/>
