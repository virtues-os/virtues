<!--
	A query's rows as a table. An arbitrary result has no typed columns, so
	this is the one place a chat draws its own table rather than
	UniversalDataGrid, the same exception the developer console takes. A row
	that came from one record carries its ref, and opens it beside the chat.

	A column's unit is read from its name and written into its cells, so the
	header names the measure alone: "Minutes walking" becomes "Walking" over
	"42 min", "Distance (km)" becomes "Distance" over "8.1 km", and a heart
	rate reads "131 bpm". A column whose unit cannot be told is left as it is.
	Numbers keep one count of decimals down a column (9.0 under 8.1), dates
	carry the weekday ("Tue, Nov 10"), and a last row adds up each column
	whose sum means something (minutes, distance, money, steps), never an
	average, a rate or a heart rate.
-->
<script lang="ts">
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import {
		columnLabel,
		formatCell,
		hasValues,
		isDateColumn,
		isNumericColumn,
		isTimeColumn,
		isTimeValues,
		parseTime,
		rowRef,
		type Row,
	} from "./show";

	interface Props {
		columns: string[];
		rows: Row[];
		/** The query had more rows than the box sent. */
		more: boolean;
		/** Start at ten rows, with a button for the rest. A query's own tab (QueryView) shows them all. */
		folded?: boolean;
	}
	let { columns: all, rows, more, folded = true }: Props = $props();

	/** How one column is written: its header, its cells, and whether its values add up. */
	interface Format {
		header: string;
		cell: (v: unknown) => string;
		additive: boolean;
	}

	type UnitId = "minutes" | "hours" | "dollars" | "km" | "mi" | "m" | "kg" | "lb" | "bpm" | "kcal" | "percent" | "steps";

	/* Units a column names. `word` finds the unit in the name, `paren` in a
	   parenthesis ("Distance (km)"), and `bare` is the header when the unit
	   was the whole name ("Minutes"). Singular "hour" and "minute" are left
	   out: "Hour" is usually the hour of the day, not a length. */
	const NAMED: { id: UnitId; word: RegExp; paren: RegExp; bare: string }[] = [
		{ id: "minutes", word: /\b(?:minutes|mins)\b/i, paren: /^(?:minutes|mins?)$/i, bare: "Time" },
		{ id: "hours", word: /\b(?:hours|hrs)\b/i, paren: /^(?:hours|hrs?|h)$/i, bare: "Time" },
		{ id: "dollars", word: /\$|\b(?:usd|dollars)\b/i, paren: /^(?:\$|usd|dollars)$/i, bare: "Amount" },
		{ id: "km", word: /\b(?:km|kilomet(?:er|re)s)\b/i, paren: /^(?:km|kilomet(?:er|re)s)$/i, bare: "Distance" },
		{ id: "mi", word: /\b(?:mi|miles)\b/i, paren: /^(?:mi|miles)$/i, bare: "Distance" },
		{ id: "m", word: /\b(?:meters|metres)\b/i, paren: /^(?:m|meters|metres)$/i, bare: "Distance" },
		{ id: "kg", word: /\b(?:kg|kilograms)\b/i, paren: /^(?:kg|kilograms)$/i, bare: "Weight" },
		{ id: "lb", word: /\b(?:lbs?|pounds)\b/i, paren: /^(?:lbs?|pounds)$/i, bare: "Weight" },
		{ id: "bpm", word: /\bbpm\b/i, paren: /^bpm$/i, bare: "Heart rate" },
		{ id: "kcal", word: /\b(?:kcal|calories)\b/i, paren: /^(?:kcal|cal|calories)$/i, bare: "Calories" },
		{ id: "percent", word: /%|\bpercent\b/i, paren: /^(?:%|percent)$/i, bare: "Share" },
	];
	/* Units a name implies without naming them: the header keeps its words. */
	const IMPLIED: { id: UnitId; re: RegExp }[] = [
		{ id: "bpm", re: /\b(?:heart rate|pulse)\b/i },
		{ id: "steps", re: /\bsteps?\b/i },
		{ id: "dollars", re: /\b(?:spent|spending|cost|costs|price|paid|amount)\b/i },
	];
	const SUFFIX: Partial<Record<UnitId, string>> = { km: " km", mi: " mi", m: " m", kg: " kg", lb: " lb", kcal: " kcal", percent: "%" };
	const SUMS = new Set<UnitId>(["minutes", "hours", "dollars", "km", "mi", "m", "kcal", "steps"]);
	/* A name that says the values are one of a kind (an average, a peak, a
	   rate, a level) rather than amounts that add up. */
	const NOT_A_SUM =
		/\b(?:average|avg|mean|median|typical|usual|max|maximum|minimum|peak|highest|lowest|longest|shortest|resting|rate|pace|speed|balance|elevation|altitude|height|per|each)\b|\ba (?:day|night|week|month|year)\b/i;

	const PARENS = /\s*[([]([^)\]]*)[)\]]/g;

	/** The unit a column's name gives, and the header with the unit taken out. */
	function unitOf(label: string): { id: UnitId; header: string } | null {
		const inParens = [...label.matchAll(PARENS)].map((m) => m[1].trim());
		for (const u of NAMED) {
			if (!inParens.some((p) => u.paren.test(p)) && !u.word.test(label)) continue;
			const rest = label
				.replace(PARENS, (m, inner: string) => (u.paren.test(inner.trim()) ? " " : m))
				.replace(new RegExp(u.word.source, "gi"), " ")
				.replace(/\s+/g, " ")
				.replace(/^\s*(?:in|of)\s+|\s+(?:in|of)\s*$/gi, "")
				.replace(/^[\s,:-]+|[\s,:-]+$/g, "");
			return { id: u.id, header: rest ? rest.charAt(0).toUpperCase() + rest.slice(1) : u.bare };
		}
		for (const u of IMPLIED) {
			// "Amount (ml)" is not money: a name with its own unit in a parenthesis implies none.
			if (u.id === "dollars" && inParens.length) continue;
			if (u.re.test(label)) return { id: u.id, header: label };
		}
		return null;
	}

	const MINUS = "−";
	// The one length format, as the chart kit writes it (kit.formatDuration):
	// 42 min, 7 h, 6 h 55 min. TODO(2026-12-02): migrate to a formatDuration in show.ts.
	function duration(minutes: number): string {
		const total = Math.round(minutes);
		const a = Math.abs(total),
			h = Math.floor(a / 60),
			m = a % 60;
		const sign = total < 0 ? MINUS : "";
		if (!h) return `${sign}${m} min`;
		return m ? `${sign}${h} h ${m} min` : `${sign}${h} h`;
	}
	function fixed(digits: number, grouped: boolean): Intl.NumberFormat {
		return new Intl.NumberFormat(undefined, {
			minimumFractionDigits: digits,
			maximumFractionDigits: digits,
			// A plain number groups from five digits, so a year reads 2026.
			useGrouping: grouped ? true : "min2",
		});
	}
	/** The decimals a column keeps: the most any of its values has, up to two. */
	function decimals(values: number[]): number {
		let d = 0;
		for (const v of values) {
			const c = Math.round(Math.abs(v) * 100);
			d = Math.max(d, c % 100 === 0 ? 0 : c % 10 === 0 ? 1 : 2);
		}
		return d;
	}

	const dayFormat = new Intl.DateTimeFormat(undefined, { weekday: "short", month: "short", day: "numeric" });
	const dayYearFormat = new Intl.DateTimeFormat(undefined, { weekday: "short", month: "short", day: "numeric", year: "numeric" });
	const clockFormat = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });

	function columnFormat(column: string): Format {
		const label = columnLabel(column);
		const values = rows.map((r) => r[column]);
		if (isNumericColumn(rows, column)) {
			const nums = values.filter((v): v is number => typeof v === "number");
			const num = (f: (n: number) => string) => (v: unknown) => (typeof v === "number" ? f(v) : formatCell(v));
			const unit = unitOf(label);
			if (!unit) {
				const f = fixed(decimals(nums), false);
				return { header: label, additive: false, cell: num((n) => f.format(n)) };
			}
			const header = unit.header;
			const additive = SUMS.has(unit.id) && !NOT_A_SUM.test(label);
			switch (unit.id) {
				case "minutes":
					return { header, additive, cell: num(duration) };
				case "hours":
					return { header, additive, cell: num((n) => duration(n * 60)) };
				case "dollars": {
					// Money as the chart kit writes it (kit.formatMoney), with cents for
					// the whole column or for none of it. TODO(2026-12-02): migrate to a
					// formatMoney in show.ts.
					const f = fixed(nums.some((n) => Math.round(Math.abs(n) * 100) % 100 !== 0) ? 2 : 0, true);
					return { header, additive, cell: num((n) => `${n < 0 ? MINUS : ""}$${f.format(Math.abs(n))}`) };
				}
				case "bpm": {
					const f = fixed(0, true);
					return { header, additive, cell: num((n) => `${f.format(Math.round(n))} bpm`) };
				}
				case "steps": {
					const f = fixed(0, true);
					return { header, additive, cell: num((n) => f.format(Math.round(n))) };
				}
				default: {
					const f = fixed(decimals(nums), true);
					const suffix = SUFFIX[unit.id] ?? "";
					return { header, additive, cell: num((n) => `${f.format(n)}${suffix}`) };
				}
			}
		}
		const times = values.map((v) => parseTime(v)).filter((t): t is Date => t !== null);
		const day = new Set(times.map((t) => t.getFullYear())).size > 1 ? dayYearFormat : dayFormat;
		if (isDateColumn(values)) {
			return {
				header: label,
				additive: false,
				cell: (v) => {
					const t = parseTime(v);
					return t ? day.format(t) : formatCell(v);
				},
			};
		}
		if (isTimeColumn(values)) {
			return {
				header: label,
				additive: false,
				cell: (v) => {
					const t = parseTime(v);
					if (!t) return formatCell(v);
					const midnight = t.getHours() === 0 && t.getMinutes() === 0;
					return midnight ? day.format(t) : `${day.format(t)}, ${clockFormat.format(t)}`;
				},
			};
		}
		return { header: label, additive: false, cell: formatCell };
	}

	// A column with nothing in it says nothing; it only narrows the others.
	const columns = $derived(all.filter((c) => hasValues(rows, c)));
	const times = $derived(new Set(columns.filter((c) => isTimeValues(rows, c))));
	const formats = $derived(new Map(columns.map((c) => [c, columnFormat(c)])));
	const fmt = (c: string) => formats.get(c)!;

	const FOLDED = 10;
	let open = $state(false);
	const shown = $derived(open || !folded ? rows : rows.slice(0, FOLDED));
	const numeric = $derived(new Set(columns.filter((c) => isNumericColumn(rows, c))));

	// The sums, over every row the box sent. A result cut short has no true
	// sum, so it gets none.
	const totals = $derived.by(() => {
		if (more || rows.length < 2) return null;
		const sums = new Map<string, string>();
		for (const c of columns) {
			if (!fmt(c).additive) continue;
			let sum = 0;
			for (const r of rows) if (typeof r[c] === "number") sum += r[c] as number;
			sums.set(c, fmt(c).cell(sum));
		}
		return sums.size ? sums : null;
	});

	// A long text cell (a page's body, an email's) shows its start, and More
	// shows the rest in place.
	const LONG = 240;
	let expanded = $state<Record<string, boolean>>({});

	function openRow(row: Row) {
		const ref = rowRef(row);
		if (ref) windowShellStore.openBeside(ref, { label: fmt(columns[0]).cell(row[columns[0]]) });
	}
</script>

<div class="scroll">
	<table class:summed={!!totals}>
		<thead>
			<tr>
				{#each columns as c}
					<th class:num={numeric.has(c)} scope="col">{fmt(c).header}</th>
				{/each}
			</tr>
		</thead>
		<tbody>
			{#each shown as row, ri}
				{@const ref = rowRef(row)}
				<tr class:linked={!!ref} onclick={ref ? () => openRow(row) : undefined}>
					{#each columns as c, ci}
						{@const text = fmt(c).cell(row[c])}
						<td class:num={numeric.has(c)} class:time={times.has(c)}>
							{#if ci === 0 && ref}
								<button type="button" class="open" onclick={(e) => { e.stopPropagation(); openRow(row); }}>{text}</button>
							{:else if text.length > LONG && !expanded[`${ri}:${c}`]}
								{text.slice(0, LONG).trimEnd()}… <button type="button" class="more" onclick={(e) => { e.stopPropagation(); expanded[`${ri}:${c}`] = true; }}>More</button>
							{:else}
								{text}
							{/if}
						</td>
					{/each}
				</tr>
			{/each}
		</tbody>
		{#if totals}
			<tfoot>
				<tr>
					{#each columns as c, ci}
						{#if ci === 0 && !totals.has(c)}
							<th scope="row">In all</th>
						{:else if totals.has(c)}
							<td class="num">{totals.get(c)}</td>
						{:else if numeric.has(c)}
							<td class="num none"><span aria-hidden="true">·</span></td>
						{:else}
							<td></td>
						{/if}
					{/each}
				</tr>
			</tfoot>
		{/if}
	</table>
</div>
{#if (folded && rows.length > FOLDED) || more}
	<div class="foot">
		{#if folded && rows.length > FOLDED}
			<button type="button" class="toggle" onclick={() => (open = !open)}>
				{open ? "Show fewer" : `Show all ${rows.length} rows`}
			</button>
		{/if}
		{#if more && (open || !folded || rows.length <= FOLDED)}
			<span>The first {rows.length} rows</span>
		{/if}
	</div>
{/if}

<style>
	.scroll {
		overflow-x: auto;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-family: var(--font-sans);
		font-size: 0.875rem;
		font-variant-numeric: tabular-nums;
	}
	thead th {
		text-align: left;
		font-weight: 400;
		font-size: 0.75rem;
		color: var(--color-foreground-muted);
		padding: 0.375rem 0.75rem 0.375rem 0;
		border-bottom: 1px solid var(--color-border-strong);
		white-space: nowrap;
	}
	td {
		padding: 0.5625rem 0.75rem 0.5625rem 0;
		border-bottom: 1px solid var(--color-border-subtle);
		color: var(--color-foreground);
		vertical-align: top;
	}
	/* The sums sit under a firmer rule, in the muted ink, so they read as a
	   line about the rows rather than one more row. */
	.summed tbody tr:last-child td {
		border-bottom-color: var(--color-border-strong);
	}
	tfoot th,
	tfoot td {
		text-align: left;
		font-weight: 400;
		padding: 0.5625rem 0.75rem 0.5625rem 0;
		border-bottom: none;
		color: var(--color-foreground-muted);
	}
	tfoot .none {
		color: var(--color-foreground-subtle);
	}
	/* A figure and its unit stay on one line; a table too wide for the column scrolls. */
	.num,
	tfoot .num {
		text-align: right;
		white-space: nowrap;
	}
	.time {
		white-space: nowrap;
	}
	th:last-child,
	td:last-child {
		padding-right: 0;
	}
	tr.linked {
		cursor: pointer;
	}
	tr.linked:hover td {
		background: var(--color-background-hover);
	}
	.open {
		all: unset;
		cursor: pointer;
		color: var(--color-primary);
	}
	.more {
		all: unset;
		cursor: pointer;
		color: var(--color-primary);
	}
	.foot {
		display: flex;
		gap: 1rem;
		align-items: baseline;
		margin-top: 0.5rem;
		font-family: var(--font-sans);
		font-size: 0.8125rem;
		color: var(--color-foreground-muted);
	}
	.toggle {
		all: unset;
		cursor: pointer;
		font-size: 0.875rem;
		color: var(--color-primary);
	}
</style>
