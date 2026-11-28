/**
 * Where the Inbox's Calendar was left. Picking a task swaps the calendar
 * for the task's page, so the calendar mounts again on the way back. Its
 * range, its day and the weeks it fetched live here, outside the
 * component, so it comes back where you were without fetching again.
 * The Graph reads the sky weeks from here too.
 */
import type { CalendarWeek, SkyWeek } from '$lib/api/client';
import type { CalendarRange } from './calendar';

/** Where one Inbox tab left its calendar. */
export interface CalendarView {
	/** The range you picked, or null before you pick one (the width then decides). */
	range: CalendarRange | null;
	/** The day the range is drawn around, or null for today. */
	anchor: Date | null;
}

export const calendarState = $state({
	/**
	 * Each Inbox tab's range and day, by the tab's key, so two tabs open side
	 * by side keep their own. What was read from your server is shared.
	 */
	views: {} as Record<string, CalendarView>,
	/** Sky weeks by their Monday, or 'error' when one did not load. */
	weeks: {} as Record<string, SkyWeek | 'error'>,
	/** When each week was last read, in ms, so a stale one is read again on return. */
	readAt: {} as Record<string, number>,
	/** Calendar weeks, every entry still on, by their Monday, or 'error' when one did not load. */
	calendarWeeks: {} as Record<string, CalendarWeek | 'error'>,
	/** When each calendar week was last read, in ms. */
	calendarReadAt: {} as Record<string, number>,
});
