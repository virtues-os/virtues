/**
 * Plans the Calendar proposes, worked out in the browser: no model is asked.
 * A plan only proposes. Nothing changes until you keep it, and keeping it
 * gives each task the time shown (`zonedAt`).
 *
 *   week      fits this week's tasks that have a day but no time around your
 *             calendar, each on its own day, from today on
 *   today     the same for today only, starting from now
 *   evenings  moves tasks with a time after 6 PM into the day, the same day
 *             first, then a later day in the range
 *
 * A task is placed between 9 AM and 6 PM, on the quarter hour, where nothing
 * else is. "Try again" (`alt`) places from the end of the day instead.
 */
import { DEFAULT_MINUTES, wallClock, type Block } from './calendar';
import type { InboxItem } from './items';

export type PlanKind = 'week' | 'today' | 'evenings';

/** The day's hours a plan uses. */
export const DAY_START = 9;
export const DAY_END = 18;
const STEP = 0.25;

export interface PlanMove {
	key: string;
	item: InboxItem;
	title: string;
	day: string;
	start: number;
	end: number;
	/** Where it was on the calendar, for a task that had a time. */
	from: { day: string; start: number } | null;
}

export interface Plan {
	kind: PlanKind;
	alt: boolean;
	title: string;
	note: string;
	moves: PlanMove[];
	/** Tasks the plan found no room for. */
	left: InboxItem[];
}

export interface PlanInput {
	/** The days shown, oldest first. */
	days: string[];
	today: string;
	/** The hour now, in the same clock as the blocks. */
	nowHour: number;
	/** What is on the calendar each day: events and tasks with a time. */
	timed: (day: string) => Block[];
	/** Tasks with a day and no time, by day. */
	allDay: (day: string) => InboxItem[];
	alt?: boolean;
}

const minutesOf = (it: InboxItem) => {
	const m = it.task?.duration_minutes;
	return (m && m > 0 ? m : DEFAULT_MINUTES) / 60;
};
const ceilStep = (h: number) => Math.ceil(h / STEP - 1e-9) * STEP;

/** The first free stretch of `hours` between `from` and DAY_END, or the last one when `late`. */
export function freeSlot(busy: { start: number; end: number }[], hours: number, from: number, late = false): number | null {
	const open = (s: number) => busy.every((b) => b.end <= s + 1e-9 || b.start >= s + hours - 1e-9);
	const first = ceilStep(Math.max(DAY_START, from));
	const last = DAY_END - hours;
	if (last < first - 1e-9) return null;
	if (late) {
		for (let s = Math.floor(last / STEP + 1e-9) * STEP; s >= first - 1e-9; s -= STEP) if (open(s)) return s;
	} else {
		for (let s = first; s <= last + 1e-9; s += STEP) if (open(s)) return s;
	}
	return null;
}

const names = (list: string[]) => (list.length <= 1 ? (list[0] ?? '') : `${list.slice(0, -1).join(', ')} and ${list[list.length - 1]}`);

export function proposePlan(kind: PlanKind, input: PlanInput): Plan {
	const { days, today, nowHour, timed, allDay, alt = false } = input;
	const ahead = days.filter((d) => d >= today);
	const busy = new Map(ahead.map((d) => [d, timed(d).map((b) => ({ start: b.start, end: b.end }))]));
	const fromOn = (d: string) => (d === today ? nowHour : DAY_START);
	const moves: PlanMove[] = [];
	const left: InboxItem[] = [];
	const put = (it: InboxItem, day: string, from: PlanMove['from']): boolean => {
		const hours = minutesOf(it);
		const list = busy.get(day);
		if (!list) return false;
		const s = freeSlot(list, hours, fromOn(day), alt);
		if (s === null) return false;
		list.push({ start: s, end: s + hours });
		moves.push({ key: it.key, item: it, title: it.title, day, start: s, end: s + hours, from });
		return true;
	};

	if (kind === 'week' || kind === 'today') {
		for (const d of kind === 'today' ? ahead.filter((d) => d === today) : ahead) {
			for (const it of allDay(d)) if (it.task && !put(it, d, null)) left.push(it);
		}
	} else {
		for (const d of ahead) {
			const late = timed(d).filter((b) => b.item?.task && b.end > DAY_END + 1e-9 && !(d === today && b.end <= nowHour));
			for (const b of late) {
				const it = b.item!;
				// It leaves its evening slot, so that hour no longer counts as busy.
				const list = busy.get(d)!;
				const at = list.findIndex((x) => x.start === b.start && x.end === b.end);
				if (at >= 0) list.splice(at, 1);
				const from = { day: d, start: b.start };
				if (!ahead.filter((x) => x >= d).some((x) => put(it, x, from))) {
					left.push(it);
					if (at >= 0) list.push({ start: b.start, end: b.end });
				}
			}
		}
	}

	const leftNote = left.length ? ` There was no open time for ${names(left.map((it) => it.title))}.` : '';
	const titles: Record<PlanKind, [string, string]> = {
		week: ['Places this week’s tasks', 'Tasks with a day and no time, fit around your calendar.'],
		today: ['Plans the rest of today', 'Today’s tasks with no time, from now on.'],
		evenings: ['Keeps your evenings free', 'Tasks after 6:00 PM move into the day.'],
	};
	const none: Record<PlanKind, string> = {
		week: 'Every task this week already has a time.',
		today: 'Every task today already has a time.',
		evenings: 'Nothing is planned after 6:00 PM.',
	};
	const [title, note] = titles[kind];
	return { kind, alt, title, note: moves.length || left.length ? note + leftNote : none[kind], moves, left };
}

/**
 * The instant that reads as `hour` on `day` in `zone` (your server's zone),
 * or in this browser's zone when there is none.
 */
export function zonedAt(day: string, hour: number, zone?: string | null): Date {
	const [y, m, d] = day.split('-').map(Number);
	const h = Math.floor(hour);
	const min = Math.round((hour - h) * 60);
	if (!zone) return new Date(y, m - 1, d, h, min);
	let guess = Date.UTC(y, m - 1, d, h, min);
	for (let i = 0; i < 3; i++) {
		const w = wallClock(new Date(guess), zone);
		const [wy, wm, wd] = w.day.split('-').map(Number);
		const off = (Date.UTC(wy, wm - 1, wd) - Date.UTC(y, m - 1, d)) / 3_600_000 + w.hour - hour;
		if (Math.abs(off) < 1e-6) break;
		guess -= off * 3_600_000;
	}
	return new Date(guess);
}

/** The patch that plans a task for the time a move shows. Its due day stays as it is. */
export function movePatch(mv: Pick<PlanMove, 'day' | 'start'>, zone?: string | null): { planned_at: string } {
	return { planned_at: zonedAt(mv.day, mv.start, zone).toISOString() };
}

/** What a task's due day and planned time were, to put back on Undo. */
export const dueBefore = (it: InboxItem) => ({ due_on: it.task?.due_on ?? null, planned_at: it.task?.planned_at ?? null });
