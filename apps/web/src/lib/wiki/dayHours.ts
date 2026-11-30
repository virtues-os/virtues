/**
 * The day from midnight to midnight, as the day page draws it under the
 * story (DayHours): the day's timeline events cut to the day, and the rows
 * the chart kit's `dayline` reads.
 */
import type { DayEvent } from "./types";

/** One stretch of the day: an event, cut to the day's window. */
export interface DayStretch {
	id: string;
	/** Instants, inside `[dayStart, dayEnd]`. */
	start: number;
	end: number;
	label: string;
	/** Spent travelling: the chart draws it as a thin line. */
	travel: boolean;
	/** Nothing was recorded: the list names it and the chart leaves it bare. */
	unknown: boolean;
}

/**
 * The day's events as stretches, oldest first. An event the owner hid is left
 * out, one that began the day before or runs past midnight is cut to the day,
 * and one that falls wholly outside it is dropped.
 */
export function dayStretches(events: DayEvent[], dayStart: number, dayEnd: number): DayStretch[] {
	return events
		.filter((e) => !e.userHidden)
		.map((e) => ({
			id: e.id,
			start: Math.max(e.startTime.getTime(), dayStart),
			end: Math.min(e.endTime.getTime(), dayEnd),
			label: e.userLabel ?? e.autoLabel,
			travel: !!e.isTransit,
			unknown: !!e.isUnknown,
		}))
		.filter((s) => s.end > s.start)
		.sort((a, b) => a.start - b.start);
}

/**
 * An instant on a zone's own clock, `YYYY-MM-DDTHH:MM:SS` with no offset. The
 * chart reads times as written, so the day it draws is the day lived, on a
 * device in any zone.
 */
export function wallClock(t: number, zone: string): string {
	const p = Object.fromEntries(
		new Intl.DateTimeFormat("en-CA", {
			timeZone: zone,
			hourCycle: "h23",
			year: "numeric",
			month: "2-digit",
			day: "2-digit",
			hour: "2-digit",
			minute: "2-digit",
			second: "2-digit",
		})
			.formatToParts(new Date(t))
			.map((x) => [x.type, x.value]),
	);
	return `${p.year}-${p.month}-${p.day}T${p.hour}:${p.minute}:${p.second}`;
}

/** A row of the `dayline` chart: `start`, `end`, `label` and `mode`. */
export type DaylineRow = { start: string; end: string; label: string; mode: string | null };

/**
 * The recorded stretches as the chart's rows. The chart takes its day from
 * the first row and cuts a stretch at midnight, so a stretch that ends at the
 * next midnight is written a second short of it and stays on its own day.
 */
export function daylineRows(stretches: DayStretch[], zone: string, dayEnd: number): DaylineRow[] {
	return stretches
		.filter((s) => !s.unknown)
		.map((s) => ({
			start: wallClock(Math.min(s.start, dayEnd - 1000), zone),
			end: wallClock(Math.min(s.end, dayEnd - 1000), zone),
			label: s.label,
			mode: s.travel ? "Travel" : null,
		}));
}

/** The most rows the `dayline` chart reads (its MAX_ROWS). A day with more is shown as its list. */
export const DAYLINE_MAX_ROWS = 60;

/** A length of time in words: "10m", "4h", "4h 30m". Under a minute is "1m". */
export function lengthWords(ms: number): string {
	const total = Math.max(1, Math.round(ms / 60_000));
	const h = Math.floor(total / 60);
	const m = total % 60;
	if (!h) return `${m}m`;
	return m ? `${h}h ${m}m` : `${h}h`;
}
