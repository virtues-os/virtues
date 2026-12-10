/**
 * The Inbox's Table: the rows of the tab you are on, one to a row, with
 * each one's project, day, duration and how it repeats in columns. Over
 * Done the columns are the item, its project and the day it was finished. A column's
 * heading sorts by it, and a second press turns the order around.
 */
import type { InboxItem } from './items';
import { taskDay } from '$lib/tasks/due';

export const TABLE_COLUMNS = ['task', 'project', 'due', 'duration'] as const;
/** The columns over Done: what you finished, and when. */
export const DONE_COLUMNS = ['task', 'project', 'closed'] as const;
export type TableColumn = (typeof TABLE_COLUMNS)[number] | (typeof DONE_COLUMNS)[number];
export const COLUMN_LABEL: Record<TableColumn, string> = { task: 'Item', project: 'Project', due: 'Due', duration: 'Duration', closed: 'Done' };
export type TableSort = { by: TableColumn; down: boolean };

/** The order a table opens in: by day, soonest first. */
export const DEFAULT_SORT: TableSort = { by: 'due', down: false };
/** The order Done's table opens in: the newest finished first. */
export const DONE_SORT: TableSort = { by: 'closed', down: true };

/** The sort after a press on a column's heading. */
export function pressSort(sort: TableSort, by: TableColumn): TableSort {
	return sort.by === by ? { by, down: !sort.down } : { by, down: false };
}

/**
 * `items`, sorted. A row with no value in the sorted column (a message has
 * no day or duration) comes after the ones that have it, in either
 * direction, so the rows that answer the question lead. Ties keep the
 * Inbox's own order.
 */
export function tableRows(items: InboxItem[], sort: TableSort, projectName: (it: InboxItem) => string | null): InboxItem[] {
	const rows = items;
	const value = (it: InboxItem): string | number | null => {
		if (sort.by === 'task') return (it.waiting?.who ?? it.title).toLowerCase();
		if (sort.by === 'project') return projectName(it)?.toLowerCase() ?? null;
		const t = it.task;
		if (!t) return null;
		// A time with no day of its own still sorts by that time.
		if (sort.by === 'due') return taskDay(t) ? `${taskDay(t)} ${t.planned_at ?? ''}` : null;
		if (sort.by === 'closed') return t.closed_at;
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
