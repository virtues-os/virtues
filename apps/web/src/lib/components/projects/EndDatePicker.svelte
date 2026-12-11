<script lang="ts">
	/**
	 * A project's end date picker (`ProjectHeader`): Day, Week of or Month
	 * of across the top, then a calendar for that choice.
	 *
	 * - **Day** is a month of days; pressing one picks it.
	 * - **Week of** is the same month, with each week a row that lights up as
	 *   one under the pointer; pressing any day in it picks its week, which
	 *   starts on Monday as the server counts it.
	 * - **Month of** is the twelve months of a year.
	 *
	 * Each pick is saved at once (`onPick`), and the line under the calendar
	 * says what was picked and the days it covers. Changing the choice at the
	 * top keeps the date you have and saves the span it now falls in. A
	 * season set by an older app opens as its first month.
	 */
	import IconButton from '$lib/components/IconButton.svelte';
	import Segmented from '$lib/components/Segmented.svelte';
	import { Button } from '$lib';
	import { spanEnd, spanStart, targetLabel, type PickedSpan, type ProjectTarget } from '$lib/projects/target';
	import { getLocalDateSlug, parseDateSlug } from '$lib/utils/dateUtils';
	import { untrack } from 'svelte';

	let {
		target,
		onPick,
		onRemove,
	}: {
		/** The end date the project has now, or null. */
		target: ProjectTarget | null;
		onPick: (target: ProjectTarget) => void;
		/** Takes the end date off; offered only while there is one. */
		onRemove?: () => void;
	} = $props();

	const KINDS: { value: PickedSpan; label: string }[] = [
		{ value: 'day', label: 'Day' },
		{ value: 'week', label: 'Week of' },
		{ value: 'month', label: 'Month of' },
	];
	const WEEKDAYS = ['Mo', 'Tu', 'We', 'Th', 'Fr', 'Sa', 'Su'];
	const MONTHS = Array.from({ length: 12 }, (_, m) => new Date(2000, m, 1).toLocaleDateString('en-US', { month: 'short' }));

	const todaySlug = getLocalDateSlug();

	// The picker starts from the saved end date and is yours from then on: a
	// project read again while it is open must not move what you are looking at.
	const start = untrack(() => target);
	let kind = $state<PickedSpan>(start?.span === 'week' || start?.span === 'month' ? start.span : start?.span === 'season' ? 'month' : 'day');
	const startDay = start ? parseDateSlug(start.on) : new Date();
	let year = $state(startDay.getFullYear());
	let month = $state(startDay.getMonth());

	/** The saved end date as this picker shows it: a season as its first month. */
	const shown = $derived<ProjectTarget | null>(target ? (target.span === 'season' ? { on: target.on, span: 'month' } : target) : null);

	/** The weeks the month's calendar draws, Monday first, padded with the days of the months around it. */
	const weeks = $derived.by(() => {
		const last = new Date(year, month + 1, 0);
		const out: Date[][] = [];
		for (let d = spanStart(new Date(year, month, 1), 'week'); d <= last; d = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 7)) {
			out.push(Array.from({ length: 7 }, (_, i) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + i)));
		}
		return out;
	});

	const heading = $derived(
		kind === 'month' ? String(year) : new Date(year, month, 1).toLocaleDateString('en-US', { month: 'long', year: 'numeric' }),
	);

	function shift(by: number) {
		if (kind === 'month') {
			year += by;
			return;
		}
		const d = new Date(year, month + by, 1);
		year = d.getFullYear();
		month = d.getMonth();
	}

	function pick(day: Date, span: PickedSpan = kind) {
		const next: ProjectTarget = { on: getLocalDateSlug(spanStart(day, span)), span };
		if (target && target.on === next.on && target.span === next.span) return;
		onPick(next);
	}

	/** A new choice at the top keeps the date you have, and saves the span it falls in. */
	function chooseKind(next: PickedSpan) {
		kind = next;
		if (shown) pick(parseDateSlug(shown.on), next);
	}

	const isPicked = (slug: string, span: PickedSpan) => !!shown && shown.span === span && shown.on === slug;

	/** What the picked end date covers, in words: "Week of Apr 12, Apr 12 to Apr 18". */
	const says = $derived.by(() => {
		if (!target) return kind === 'month' ? 'Choose a month.' : kind === 'week' ? 'Choose a week.' : 'Choose a day.';
		const short = (d: Date) => d.toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
		const name = targetLabel(target);
		if (target.span === 'day') return parseDateSlug(target.on).toLocaleDateString('en-US', { weekday: 'long', month: 'long', day: 'numeric', year: 'numeric' });
		return `${name}, ${short(parseDateSlug(target.on))} to ${short(spanEnd(target))}`;
	});
</script>

<div class="picker" role="dialog" aria-label="End date">
	<Segmented value={kind} options={KINDS} label="The project ends on a" onchange={chooseKind} />

	<div class="head">
		<IconButton icon="mynaui:chevron-left" label={kind === 'month' ? 'Previous year' : 'Previous month'} size="nested" onclick={() => shift(-1)} />
		<span class="heading" aria-live="polite">{heading}</span>
		<IconButton icon="mynaui:chevron-right" label={kind === 'month' ? 'Next year' : 'Next month'} size="nested" onclick={() => shift(1)} />
	</div>

	{#if kind === 'month'}
		<div class="months" role="grid" aria-label={heading}>
			{#each MONTHS as name, m (m)}
				{@const slug = getLocalDateSlug(new Date(year, m, 1))}
				<button
					type="button"
					class="cell month"
					class:picked={isPicked(slug, 'month')}
					class:now={todaySlug.slice(0, 7) === slug.slice(0, 7)}
					aria-pressed={isPicked(slug, 'month')}
					onclick={() => pick(new Date(year, m, 1))}>{name}</button
				>
			{/each}
		</div>
	{:else}
		<div class="days" class:weekly={kind === 'week'} role="grid" aria-label={heading}>
			<div class="week names" aria-hidden="true">
				{#each WEEKDAYS as d (d)}<span>{d}</span>{/each}
			</div>
			{#each weeks as week (getLocalDateSlug(week[0]))}
				{@const weekSlug = getLocalDateSlug(week[0])}
				<div class="week" class:picked={kind === 'week' && isPicked(weekSlug, 'week')} role="row">
					{#each week as day (day.getTime())}
						{@const slug = getLocalDateSlug(day)}
						<button
							type="button"
							class="cell day"
							class:outside={day.getMonth() !== month}
							class:picked={kind === 'day' && isPicked(slug, 'day')}
							class:now={slug === todaySlug}
							aria-label={kind === 'week'
								? `Week of ${week[0].toLocaleDateString('en-US', { month: 'long', day: 'numeric' })}`
								: day.toLocaleDateString('en-US', { weekday: 'long', month: 'long', day: 'numeric' })}
							aria-pressed={kind === 'week' ? isPicked(weekSlug, 'week') : isPicked(slug, 'day')}
							onclick={() => pick(day)}>{day.getDate()}</button
						>
					{/each}
				</div>
			{/each}
		</div>
	{/if}

	<p class="says" aria-live="polite">{says}</p>
	{#if target && onRemove}
		<div class="foot">
			<Button variant="ghost" onclick={onRemove}>Remove end date</Button>
		</div>
	{/if}
</div>

<style>
	.picker {
		display: flex;
		flex-direction: column;
		gap: 12px;
		width: 296px;
		padding: 12px;
	}
	.picker :global(.segmented) {
		display: flex;
		width: 100%;
	}
	.picker :global(.segmented button) {
		flex: 1 1 0;
	}
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin: 0 -4px -4px;
	}
	.heading {
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground);
		font-variant-numeric: tabular-nums;
	}

	.days {
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.week {
		display: grid;
		grid-template-columns: repeat(7, 1fr);
		gap: 2px;
		border-radius: var(--radius-md);
	}
	.names span {
		padding: 2px 0;
		text-align: center;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}
	.cell {
		display: grid;
		place-items: center;
		height: 32px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		font: inherit;
		font-size: var(--text-small);
		font-variant-numeric: tabular-nums;
		color: var(--color-foreground);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.cell.outside {
		color: var(--color-foreground-subtle);
	}
	.cell.now {
		color: var(--color-primary);
	}

	/* Day: one day lights up under the pointer. */
	.days:not(.weekly) .cell:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.cell.day.picked {
		background: var(--color-primary);
		color: var(--color-background);
	}

	/* Week of: the whole row lights up as one, and a picked week is one band. */
	.weekly .week {
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.weekly .week:not(.names):hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.weekly .week.picked {
		background: var(--color-primary);
	}
	.weekly .week.picked .cell {
		color: var(--color-background);
	}
	.weekly .week.picked .cell.outside {
		color: color-mix(in srgb, var(--color-background) 70%, transparent);
	}

	/* Month of: the year's twelve months, three to a row. */
	.months {
		display: grid;
		grid-template-columns: repeat(3, 1fr);
		gap: 4px;
	}
	.cell.month {
		height: 40px;
	}
	.cell.month:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.cell.month.picked {
		background: var(--color-primary);
		color: var(--color-background);
	}

	.says {
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.foot {
		display: flex;
		justify-content: flex-end;
		margin: -4px -4px -4px;
	}
	@media (prefers-reduced-motion: reduce) {
		.cell,
		.weekly .week {
			transition: none;
		}
	}
</style>
