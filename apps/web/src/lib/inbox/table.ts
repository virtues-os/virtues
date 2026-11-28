/**
 * The Inbox's Table: every task whose next move is yours, one to a row,
 * with its thread, day, duration and how it repeats in columns. A column's
 * heading sorts by it, and a second press turns the order around.
 */
import type { InboxItem } from './items';
import { isoDay } from '$lib/tasks/due';

export const TABLE_COLUMNS = ['task', 'thread', 'due', 'duration'] as const;
export type TableColumn = (typeof TABLE_COLUMNS)[number];
export const COLUMN_LABEL: Record<TableColumn, string> = { task: 'Task', thread: 'Thread', due: 'Due', duration: 'Duration' };
export type TableSort = { by: TableColumn; down: boolean };

/** The order a table opens in: by day, soonest first. */
export const DEFAULT_SORT: TableSort = { by: 'due', down: false };

/** The sort after a press on a column's heading. */
export function pressSort(sort: TableSort, by: TableColumn): TableSort {
	return sort.by === by ? { by, down: !sort.down } : { by, down: false };
}

/**
 * The tasks among `items`, sorted. A task with no value in the sorted
 * column comes after the ones that have it, in either direction, so the
 * rows that answer the question lead. Ties keep the Inbox's own order.
 */
export function tableRows(items: InboxItem[], sort: TableSort, threadName: (it: InboxItem) => string | null): InboxItem[] {
	const rows = items.filter((it) => it.task);
	const value = (it: InboxItem): string | number | null => {
		const t = it.task!;
		if (sort.by === 'task') return t.title.toLowerCase();
		if (sort.by === 'thread') return threadName(it)?.toLowerCase() ?? null;
		// A time with no day of its own still sorts by that time.
		if (sort.by === 'due') return t.due_on ? `${t.due_on} ${t.due_at ?? ''}` : t.due_at ? `${isoDay(new Date(t.due_at))} ${t.due_at}` : null;
		return t.duration_minutes ?? null;
	};
	const keyed = rows.map((it, i) => ({ it, i, v: value(it) }));
	keyed.sort((a, b) => {
		if (a.v === null || b.v === null) return a.v === b.v ? a.i - b.i : a.v === null ? 1 : -1;
		const order = typeof a.v === 'number' && typeof b.v === 'number' ? a.v - b.v : String(a.v).localeCompare(String(b.v));
		return (sort.down ? -order : order) || a.i - b.i;
	});
	return keyed.map((k) => k.it);
}
