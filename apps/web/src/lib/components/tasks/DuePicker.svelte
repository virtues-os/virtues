<script lang="ts">
	/**
	 * Choosing a task's due day or its planned time. Type it the way the add
	 * row reads it ("fri", "tomorrow 5pm"), or pick a day on the month below.
	 * A day alone is the due day; a time is the planned time, whichever row
	 * opened the picker (`due.ts` has the rule). The planned row picks a day
	 * on the grid at the time the plan already has, and sets the time under
	 * it. A phrase the reader cannot read can be sent to your server to read
	 * (`TimeAsk`): Return asks, the line under the field says what it read,
	 * and Return again sets it.
	 */
	import { onMount, untrack } from "svelte";
	import { TimeAsk } from "$lib/tasks/askTime.svelte";
	import { fromIsoDay, isoDay, plannedDay, readDue, taskWhen } from "$lib/tasks/due";

	type WhenPatch = { due_on?: string | null; planned_at?: string | null };

	let {
		kind = "due",
		due_on,
		planned_at,
		onPick,
	}: {
		/** Which row opened it: the due day, or the planned time. */
		kind?: "due" | "planned";
		due_on: string | null;
		planned_at: string | null;
		/** The fields to change; a null clears one. */
		onPick: (patch: WhenPatch) => void;
	} = $props();

	/** The plan's start as a local time, `HH:MM`, 9:00 when there is none yet. */
	const clock = $derived.by(() => {
		if (!planned_at) return "09:00";
		const at = new Date(planned_at);
		return `${String(at.getHours()).padStart(2, "0")}:${String(at.getMinutes()).padStart(2, "0")}`;
	});
	/** The day the grid marks: the due day, or the plan's day. */
	const chosen = $derived(kind === "due" ? due_on : planned_at ? plannedDay(planned_at) : null);

	function at(day: string, hhmm: string): string {
		const [h, m] = hhmm.split(":").map(Number);
		const d = fromIsoDay(day);
		d.setHours(h || 0, m || 0);
		return d.toISOString();
	}

	let phrase = $state("");
	let field: HTMLInputElement | undefined = $state();

	// The picker opens in a floating layer, where `autofocus` does not take.
	onMount(() => field?.focus());
	const typed = $derived(readDue(phrase));

	const ask = new TimeAsk();
	const asked = $derived(ask.for(phrase));
	/** The date in play: the reader's, or the one your server read. */
	const read = $derived(typed ?? (asked.is === "read" ? asked.read : null));
	const reading = $derived.by(() => {
		if (typed) return "Press Return to set it";
		if (asked.is === "read") return `Press Return to set it to ${taskWhen(asked.read)}`;
		if (asked.is === "asking") return "Your server is reading it…";
		if (asked.is === "unread") return "Your server couldn't read that as a date";
		if (asked.is === "failed") return `Your server couldn't read that. ${asked.why ?? "Press Return to try again"}`;
		return ask.canAsk ? "Press Return to have your server read it" : "That isn't a date this reads";
	});

	const today = isoDay(new Date());
	// Opens on the due month; the arrows move it from there.
	let month = $state(untrack(() => startOfMonth(chosen ? fromIsoDay(chosen) : new Date())));

	function startOfMonth(d: Date): Date {
		return new Date(d.getFullYear(), d.getMonth(), 1);
	}

	/** The month's days, padded with blanks so the first lands on its weekday. */
	const cells = $derived.by(() => {
		const out: (string | null)[] = Array(month.getDay()).fill(null);
		const days = new Date(month.getFullYear(), month.getMonth() + 1, 0).getDate();
		for (let d = 1; d <= days; d++) out.push(isoDay(new Date(month.getFullYear(), month.getMonth(), d)));
		return out;
	});

	function shift(by: number) {
		month = new Date(month.getFullYear(), month.getMonth() + by, 1);
	}

	/** A day from the grid: the due day, or the plan's day at its time. */
	function pickDay(day: string) {
		if (kind === "due") onPick({ due_on: day });
		else onPick({ planned_at: at(day, clock) });
	}

	function pickTime(e: Event) {
		const hhmm = (e.currentTarget as HTMLInputElement).value;
		if (!hhmm) return;
		onPick({ planned_at: at(chosen ?? isoDay(new Date()), hhmm) });
	}

	/** What a typed phrase changes: a day alone, the due day; a time, the plan. */
	function fromRead(r: { due_on: string | null; planned_at: string | null }): WhenPatch {
		if (r.planned_at) return { planned_at: r.planned_at };
		// A day typed in the planned row keeps the plan's time.
		if (kind === "planned" && r.due_on) return { planned_at: at(r.due_on, clock) };
		return { due_on: r.due_on };
	}

	function submit(e: SubmitEvent) {
		e.preventDefault();
		if (read) onPick(fromRead(read));
		else if (asked.is !== "unread") void ask.ask(phrase);
	}
</script>

<div class="due-picker">
	<form onsubmit={submit}>
		<input
			bind:this={field}
			bind:value={phrase}
			class="phrase"
			placeholder={kind === "due" ? "Fri, in 3 days, tomorrow 5pm" : "Tomorrow 3pm, fri 9am"}
			aria-label={kind === "due" ? "Due date" : "Planned time"}
		/>
	</form>
	{#if phrase.trim()}
		<p class="reading">{reading}</p>
	{/if}

	<div class="month-head">
		<button type="button" class="step" aria-label="Previous month" onclick={() => shift(-1)}>‹</button>
		<span>{month.toLocaleDateString("en-US", { month: "long", year: "numeric" })}</span>
		<button type="button" class="step" aria-label="Next month" onclick={() => shift(1)}>›</button>
	</div>
	<div class="grid" role="grid" aria-label="Days">
		{#each ["S", "M", "T", "W", "T", "F", "S"] as d, i (i)}
			<span class="weekday" aria-hidden="true">{d}</span>
		{/each}
		{#each cells as day, i (i)}
			{#if day}
				<button
					type="button"
					class="day"
					class:today={day === today}
					class:chosen={day === chosen}
					aria-pressed={day === chosen}
					aria-label={fromIsoDay(day).toLocaleDateString("en-US", { weekday: "long", month: "long", day: "numeric" })}
					onclick={() => pickDay(day)}
				>
					{fromIsoDay(day).getDate()}
				</button>
			{:else}
				<span></span>
			{/if}
		{/each}
	</div>
	{#if kind === "planned"}
		<label class="time">
			<span>Time</span>
			<input type="time" value={clock} onchange={pickTime} />
		</label>
	{/if}
	{#if kind === "due" && due_on}
		<button type="button" class="clear" onclick={() => onPick({ due_on: null })}>No due date</button>
	{:else if kind === "planned" && planned_at}
		<button type="button" class="clear" onclick={() => onPick({ planned_at: null })}>Not planned</button>
	{/if}
</div>

<style>
	.due-picker {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		width: 15rem;
		padding: 8px;
		background: var(--color-background);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		font-size: var(--text-small);
	}
	.phrase {
		width: 100%;
		background: transparent;
		border: none;
		border-bottom: 1px solid var(--color-border);
		padding: 0.25rem 0;
		color: var(--color-foreground);
		font: inherit;
		outline: none;
	}
	.phrase::placeholder {
		color: var(--color-foreground-subtle);
	}
	.reading {
		margin: 0;
		color: var(--color-foreground-muted);
	}
	.month-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		color: var(--color-foreground);
	}
	.step {
		background: none;
		border: none;
		padding: 0 4px;
		font-size: var(--text-body);
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(7, 1fr);
		gap: 0;
		text-align: center;
	}
	.weekday {
		color: var(--color-foreground-subtle);
		font-size: var(--text-caption);
	}
	.day {
		aspect-ratio: 1;
		background: none;
		border: none;
		border-radius: var(--radius-md);
		color: var(--color-foreground);
		font: inherit;
		font-variant-numeric: tabular-nums;
		cursor: pointer;
	}
	.day:hover {
		background: color-mix(in srgb, var(--wash-ink) 6%, transparent);
	}
	.day.today {
		color: var(--color-primary);
	}
	.day.chosen {
		background: var(--color-foreground);
		color: var(--color-background);
	}
	.time {
		display: flex;
		align-items: center;
		justify-content: space-between;
		color: var(--color-foreground-muted);
	}
	.time input {
		background: transparent;
		border: none;
		color: var(--color-foreground);
		font: inherit;
		font-variant-numeric: tabular-nums;
	}
	.clear {
		align-self: flex-start;
		background: none;
		border: none;
		padding: 0;
		color: var(--color-foreground-muted);
		font: inherit;
		cursor: pointer;
	}
	.clear:hover {
		color: var(--color-foreground);
	}
</style>
