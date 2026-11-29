/**
 * The Inbox as a calendar: which day and hour each task falls on, the days
 * a Day, Week or Month shows, your calendar's entries, and how blocks that
 * overlap share a column. Weeks start on Monday, as your server's calendar
 * week does.
 */
import type { CalendarWeek, Task } from '$lib/api/client';
import { durationLabel } from '$lib/tasks/duration';
import { weekMonday } from '$lib/components/chat/sky';
import { dueLabel, fromIsoDay, isoDay, plannedDay } from '$lib/tasks/due';
import type { InboxItem } from './items';

export type CalendarRange = 'day' | 'week' | 'month';
export const RANGES: readonly { value: CalendarRange; label: string }[] = [
	{ value: 'day', label: 'Day' },
	{ value: 'week', label: 'Week' },
	{ value: 'month', label: 'Month' },
];

/** How long a task with a time and no duration takes on the grid, in minutes. */
export const DEFAULT_MINUTES = 30;

const addDays = (d: Date, n: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);

const formats = new Map<string, Intl.DateTimeFormat>();

/**
 * An instant as a wall clock in `zone` (IANA): its day, YYYY-MM-DD, and its
 * hours since that day's midnight. The calendar week gives your server's
 * home zone, and its events are in that zone's hours, so tasks and the now line
 * are read in the same zone. With no zone, or one this browser does not
 * know, the browser's own zone is used.
 */
export function wallClock(at: Date, zone?: string | null): { day: string; hour: number } {
	const local = { day: isoDay(at), hour: at.getHours() + at.getMinutes() / 60 };
	if (!zone) return local;
	let fmt = formats.get(zone);
	if (!fmt) {
		try {
			fmt = new Intl.DateTimeFormat('en-CA', { timeZone: zone, year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' });
		} catch {
			return local;
		}
		formats.set(zone, fmt);
	}
	const part = Object.fromEntries(fmt.formatToParts(at).map((p) => [p.type, p.value]));
	return { day: `${part.year}-${part.month}-${part.day}`, hour: (Number(part.hour) % 24) + Number(part.minute) / 60 };
}

/** The day a task falls on, YYYY-MM-DD: the day it is planned for, its due day, or for a request with neither, the day it runs, in `zone`. */
export function itemDay(it: Pick<InboxItem, 'task'>, zone?: string | null): string | null {
	if (it.task?.planned_at) return wallClock(new Date(it.task.planned_at), zone).day;
	if (it.task?.due_on) return it.task.due_on;
	if (it.task?.next_run_at) return wallClock(new Date(it.task.next_run_at), zone).day;
	return null;
}

/** The seven days of the week holding `d`, Monday first, as the sky week counts them. */
export function weekDays(d: Date): string[] {
	const start = fromIsoDay(weekMonday(isoDay(d)));
	return Array.from({ length: 7 }, (_, i) => isoDay(addDays(start, i)));
}

/** The 42 days a month's grid shows, Monday first: the weeks that hold the month, padded to six. */
export function monthDays(month: Date): string[] {
	const start = fromIsoDay(weekMonday(isoDay(new Date(month.getFullYear(), month.getMonth(), 1))));
	return Array.from({ length: 42 }, (_, i) => isoDay(addDays(start, i)));
}

/** The days a range shows around `anchor`. Day view draws the anchor's week and narrows it to the one day. */
export function rangeDays(range: CalendarRange, anchor: Date): string[] {
	return range === 'month' ? monthDays(anchor) : weekDays(anchor);
}

/** The day to show after moving one range earlier (`by` -1) or later (1). A month lands on its first. */
export function shiftAnchor(range: CalendarRange, anchor: Date, by: number, now: Date): Date {
	if (range === 'day') return addDays(anchor, by);
	if (range === 'week') return addDays(anchor, 7 * by);
	const first = new Date(anchor.getFullYear(), anchor.getMonth() + by, 1);
	const thisMonth = first.getFullYear() === now.getFullYear() && first.getMonth() === now.getMonth();
	return thisMonth ? new Date(now.getFullYear(), now.getMonth(), now.getDate()) : first;
}

/**
 * The range's heading: "Tuesday, Nov 24", "Nov 23 – 29", "November 2026".
 * A Day or a Week adds its year when its last day is in another year than
 * `now`. A Month always names its year.
 */
export function rangeLabel(range: CalendarRange, anchor: Date, now: Date): string {
	const year = (d: Date) => (d.getFullYear() === now.getFullYear() ? '' : `, ${d.getFullYear()}`);
	const short = (d: Date) => d.toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
	if (range === 'month') return anchor.toLocaleDateString('en-US', { month: 'long', year: 'numeric' });
	if (range === 'day') return `${anchor.toLocaleDateString('en-US', { weekday: 'long', month: 'short', day: 'numeric' })}${year(anchor)}`;
	const days = weekDays(anchor);
	const a = fromIsoDay(days[0]);
	const b = fromIsoDay(days[6]);
	const end = a.getMonth() === b.getMonth() ? String(b.getDate()) : short(b);
	return `${short(a)} – ${end}${year(b)}`;
}

/** The label beside an hour line: "9 AM". Midnight has none. */
export function hourLabel(h: number): string {
	if (h === 0) return '';
	return `${((h + 11) % 12) + 1} ${h < 12 ? 'AM' : 'PM'}`;
}

/** Something drawn at its hours on a day: a task with a time, or an event from your calendar. */
export interface Block {
	key: string;
	day: string;
	/** Hours since local midnight. */
	start: number;
	end: number;
	title: string;
	/** Set on a task; it opens beside the calendar. */
	item?: InboxItem;
	/** Set on an event; the record it opens. */
	url?: string;
	/** The active thread it belongs to. */
	threadId: string | null;
}

/**
 * Where your tasks sit, read in `zone`: the ones with a time as blocks at their hours, and
 * the ones with only a day in that day's all-day strip, both by day.
 * A request with no due day runs at its next run. Only tasks have a day
 * here; what your server noticed and what it needs stay in the List.
 */
export function placeTasks(items: InboxItem[], zone?: string | null): { timed: Map<string, Block[]>; allDay: Map<string, InboxItem[]> } {
	const timed = new Map<string, Block[]>();
	const allDay = new Map<string, InboxItem[]>();
	const push = <T>(m: Map<string, T[]>, day: string, v: T) => {
		const list = m.get(day);
		if (list) list.push(v);
		else m.set(day, [v]);
	};
	for (const it of items) {
		const t = it.task;
		if (!t) continue;
		const at = t.planned_at ?? (t.due_on ? null : t.next_run_at);
		const startAt = at ? new Date(at) : null;
		if (startAt && !Number.isNaN(startAt.getTime())) {
			const { day, hour: start } = wallClock(startAt, zone);
			const minutes = t.duration_minutes && t.duration_minutes > 0 ? t.duration_minutes : DEFAULT_MINUTES;
			push(timed, day, { key: it.key, day, start, end: Math.min(24, start + minutes / 60), title: it.title, item: it, threadId: it.threadId });
			continue;
		}
		const day = itemDay(it, zone);
		if (day) push(allDay, day, it);
	}
	return { timed, allDay };
}

/**
 * Your calendar's entries in a week, by day: the ones with hours as blocks,
 * and the all-day ones for the all-day strip (their `start` and `end` are
 * -1, as an all-day task's are). An entry filed in an active thread carries
 * that thread (`active`).
 */
export function weekEvents(week: CalendarWeek, active: ReadonlySet<string>): { timed: Map<string, Block[]>; allDay: Map<string, Block[]> } {
	const timed = new Map<string, Block[]>();
	const allDay = new Map<string, Block[]>();
	for (const d of week.days) {
		const hours: Block[] = [];
		const whole: Block[] = [];
		for (const e of d.events) {
			const threadId = e.thread_id && active.has(e.thread_id) ? e.thread_id : null;
			const base = { key: `${d.date}|event:${e.id}`, day: d.date, title: e.title, url: e.url, threadId };
			if (e.is_all_day) {
				whole.push({ ...base, start: -1, end: -1 });
				continue;
			}
			const start = Math.max(0, e.start_hour);
			const end = Math.min(24, e.end_hour);
			if (end < start) continue;
			hours.push({ ...base, start, end });
		}
		timed.set(d.date, hours);
		allDay.set(d.date, whole);
	}
	return { timed, allDay };
}

/** A block with its place across its day's column: lane `lane` of `lanes`. */
export type LaidBlock = Block & { lane: number; lanes: number };

/**
 * Blocks that overlap share their day's column side by side. Each run of
 * blocks that overlap one another is split into as few lanes as fit, and
 * every block in the run takes that lane count. `minHours` is the shortest
 * a block is drawn, so two short blocks that would touch on screen also
 * count as overlapping.
 */
export function layoutDay(blocks: Block[], minHours = 0): LaidBlock[] {
	const sorted = [...blocks].sort((a, b) => a.start - b.start || b.end - a.end || a.title.localeCompare(b.title));
	const drawnEnd = (b: Block) => Math.max(b.end, b.start + minHours);
	const out: LaidBlock[] = [];
	let run: LaidBlock[] = [];
	let laneEnds: number[] = [];
	let runEnd = -1;
	const close = () => {
		for (const b of run) b.lanes = laneEnds.length;
		out.push(...run);
		run = [];
		laneEnds = [];
	};
	for (const b of sorted) {
		if (run.length && b.start >= runEnd - 1e-9) close();
		let lane = laneEnds.findIndex((end) => end <= b.start + 1e-9);
		if (lane < 0) lane = laneEnds.push(0) - 1;
		laneEnds[lane] = drawnEnd(b);
		run.push({ ...b, lane, lanes: 1 });
		runEnd = Math.max(run.length > 1 ? runEnd : 0, drawnEnd(b));
	}
	if (run.length) close();
	return out;
}

/** How long a task takes, as a sentence says it: "30 minutes", "an hour", "2 hours", "1 hr 15 min". */
export function lengthWords(minutes: number): string {
	if (minutes < 60) return `${minutes} minutes`;
	if (minutes === 60) return 'an hour';
	if (minutes % 60 === 0) return `${minutes / 60} hours`;
	return durationLabel(minutes);
}

/**
 * When a task is planned and when it is due, in a sentence or two:
 * "Planned Tuesday at 3:00 PM, for an hour. Due Friday." A plan after the
 * deadline is said plainly ("Planned after it's due Friday."), never as a
 * warning. A day gone by reads as its date, as `dueLabel` has it.
 */
export function whenSentence(task: Pick<Task, 'due_on' | 'planned_at' | 'duration_minutes'>, now: Date = new Date()): string {
	const length = task.duration_minutes && task.duration_minutes > 0 ? lengthWords(task.duration_minutes) : null;
	// Mid-sentence, Today and Tomorrow take a small letter; weekdays and dates keep theirs.
	const inSentence = (day: string) => dueLabel(day, null, now).replace(/^(Today|Tomorrow)$/, (w) => w.toLowerCase());
	const due = task.due_on ? inSentence(task.due_on) : null;
	if (task.planned_at) {
		const day = plannedDay(task.planned_at);
		const time = new Date(task.planned_at).toLocaleTimeString('en-US', { hour: 'numeric', minute: '2-digit' });
		const planned = `Planned ${inSentence(day)} at ${time}${length ? `, for ${length}` : ''}.`;
		if (!task.due_on) return planned;
		if (task.due_on === day) return `${planned} Due that day.`;
		return task.due_on < day ? `${planned} Planned after it's due ${due}.` : `${planned} Due ${due}.`;
	}
	if (due) return `Due ${due}, no time planned.${length ? ` It takes ${length}.` : ''}`;
	return length ? `No day yet. It takes ${length}.` : 'No day yet.';
}

/** How finely a block lands when you drag it, in hours: a quarter hour. */
export const SNAP_HOURS = 0.25;

/** An hour rounded to the nearest quarter, so a dragged block lands on the grid's marks. */
export function snapHour(h: number, step = SNAP_HOURS): number {
	return Math.round(h / step) * step;
}

/** The hour the time grid opens at: 8 AM, or the hour of the earliest block shown if that is sooner. */
export function firstHour(blocks: Iterable<Block>): number {
	let first = 8;
	for (const b of blocks) first = Math.min(first, Math.floor(b.start));
	return Math.max(0, first);
}

/**
 * How much time each thread has on the calendar, in minutes rounded to 5:
 * its timed tasks and its events. An all-day task has no hours and adds
 * nothing.
 */
export function threadMinutes(blocks: Iterable<Block>): Map<string, number> {
	const hours = new Map<string, number>();
	for (const b of blocks) {
		if (!b.threadId || b.start < 0 || b.end <= b.start) continue;
		hours.set(b.threadId, (hours.get(b.threadId) ?? 0) + (b.end - b.start));
	}
	const out = new Map<string, number>();
	for (const [id, h] of hours) {
		const m = Math.round((h * 60) / 5) * 5;
		if (m > 0) out.set(id, m);
	}
	return out;
}
