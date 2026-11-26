/**
 * Where the Inbox's Calendar was left. Picking a task swaps the calendar
 * for the task's page, so the calendar mounts again on the way back. Its
 * range, its day and the sky weeks it fetched live here, outside the
 * component, so it comes back where you were without fetching again.
 */
import type { SkyWeek } from '$lib/api/client';
import type { CalendarRange } from './calendar';

export const calendarState = $state({
	/** The range you picked, or null before you pick one (the width then decides). */
	range: null as CalendarRange | null,
	/** The day the range is drawn around, or null for today. */
	anchor: null as Date | null,
	/** Sky weeks by their Monday, or 'error' when one did not load. */
	weeks: {} as Record<string, SkyWeek | 'error'>,
});
