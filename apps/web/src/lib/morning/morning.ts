/**
 * The morning card: yesterday's day page and today's calendar, in the corner
 * of the Mac's screen once a morning. The server assembles it
 * (`server/api/morning.rs`), the Mac app opens its window
 * (`src-tauri/src/morning_card.rs`), and `MorningCard.svelte` draws it.
 */

export interface MorningEntry {
	id: string;
	title: string;
	/** Hours on the day's wall clock, cut to the day. An all-day entry is 0 to 24. */
	start_hour: number;
	end_hour: number;
	is_all_day: boolean;
	location_name: string | null;
}

export interface MorningYesterday {
	date: string;
	/** The day page, as the app routes to it. */
	route: string;
	cover: string | null;
	/** What the cover shows. */
	subject: string | null;
	/** The page's Abstract, as plain words. */
	summary: string;
	new_places: string[];
	new_people: string[];
}

export interface Morning {
	enabled: boolean;
	/** Null until yesterday's page is written, and for a day that has none. */
	yesterday: MorningYesterday | null;
	today: {
		date: string;
		/** The zone the entries' hours are on. */
		zone: string;
		events: MorningEntry[];
		/** Open tasks due or planned today. */
		tasks: number;
	};
}

/** The hour on `zone`'s wall clock at `at`, with minutes as a fraction. */
export function hoursIn(zone: string, at: Date = new Date()): number {
	let parts: Intl.DateTimeFormatPart[];
	try {
		parts = new Intl.DateTimeFormat("en-US", { timeZone: zone, hour: "numeric", minute: "numeric", second: "numeric", hourCycle: "h23" }).formatToParts(at);
	} catch {
		// A zone this browser does not know: the Mac's own clock.
		return at.getHours() + at.getMinutes() / 60 + at.getSeconds() / 3600;
	}
	const part = (type: string) => Number(parts.find((p) => p.type === type)?.value ?? 0);
	return part("hour") + part("minute") / 60 + part("second") / 3600;
}

/** "9:30 AM" for an hour on the day's wall clock. */
export function clockLabel(hour: number): string {
	const minutes = Math.round((((hour % 24) + 24) % 24) * 60);
	const at = new Date(Date.UTC(2000, 0, 1, Math.floor(minutes / 60), minutes % 60));
	return new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit", timeZone: "UTC" }).format(at);
}

/** "in 5 min" or "in 1 h 20 min", from `now` to `hour`. */
export function untilLabel(now: number, hour: number): string {
	const mins = Math.max(1, Math.round((hour - now) * 60));
	if (mins < 60) return `in ${mins} min`;
	const rest = mins % 60;
	return `in ${Math.floor(mins / 60)} h${rest ? ` ${rest} min` : ""}`;
}

/** The weekday a `YYYY-MM-DD` date falls on: "Monday". */
export function weekdayOf(date: string): string {
	const [y, m, d] = date.split("-").map(Number);
	return new Intl.DateTimeFormat("en-US", { weekday: "long", timeZone: "UTC" }).format(new Date(Date.UTC(y, m - 1, d)));
}

export interface EntryLine {
	entry: MorningEntry;
	/** "9:30 AM", or "All day". */
	at: string;
	/** For the next entry only: "now, until 11 AM" or "in 20 min". */
	status: string;
	past: boolean;
}

/**
 * Today's entries as the card lists them at `now`: all-day ones first, then
 * the rest by start. The first one not yet over is the next, and says when.
 */
export function entryLines(events: MorningEntry[], now: number): EntryLine[] {
	const allDay = events.filter((e) => e.is_all_day);
	const timed = events.filter((e) => !e.is_all_day).sort((a, b) => a.start_hour - b.start_hour || a.end_hour - b.end_hour);
	const next = timed.findIndex((e) => e.end_hour > now);
	return [
		...allDay.map((entry) => ({ entry, at: "All day", status: "", past: false })),
		...timed.map((entry, i) => ({
			entry,
			at: clockLabel(entry.start_hour),
			status: i !== next ? "" : entry.start_hour <= now ? `now, until ${clockLabel(entry.end_hour)}` : untilLabel(now, entry.start_hour),
			past: entry.end_hour <= now,
		})),
	];
}

/** The line under the cover at rest: what is next today. */
export function nextLine(events: MorningEntry[], now: number): string {
	const next = events.filter((e) => !e.is_all_day && e.end_hour > now).sort((a, b) => a.start_hour - b.start_hour)[0];
	if (!next) return "Nothing else on your calendar today";
	return next.start_hour <= now
		? `${next.title} until ${clockLabel(next.end_hour)}`
		: `${next.title} at ${clockLabel(next.start_hour)} · ${untilLabel(now, next.start_hour)}`;
}

/** What was new yesterday, people first, at most `max` lines. */
export function firstsOf(day: MorningYesterday, max = 3): string[] {
	return [...day.new_people.map((name) => `First message from ${name}`), ...day.new_places.map((name) => `First visit to ${name}`)].slice(0, max);
}
