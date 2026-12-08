/**
 * Reading a raw record row for the record views (lib/components/records).
 *
 * A row comes from `GET /records/<type>/<id>` as plain JSON, so every column
 * arrives as `unknown`. These helpers read a column as the type a view needs
 * and return null when it is missing or the wrong shape, so a view shows
 * nothing for a column it cannot read rather than "undefined" or "NaN".
 */

import { durationLabel } from "$lib/tasks/duration";

export type Row = Record<string, unknown>;

/** One part of a whole in a bar list (Bars.svelte); share runs from 0 to 1. */
export type BarItem = { label: string; share: number; value: string };

/** One figure in a view's fact grid (Facts.svelte). A link opens in a new tab. */
export type Fact = { label: string; value: string; href?: string };

export function str(row: Row, key: string): string | null {
	const v = row[key];
	return typeof v === "string" && v.trim() ? v.trim() : null;
}

export function num(row: Row, key: string): number | null {
	const v = row[key];
	if (typeof v === "number" && Number.isFinite(v)) return v;
	if (typeof v === "string" && v.trim() && Number.isFinite(Number(v))) return Number(v);
	return null;
}

export function date(row: Row, key: string): Date | null {
	const v = row[key];
	if (typeof v !== "string" && typeof v !== "number") return null;
	const d = new Date(v);
	return Number.isNaN(d.getTime()) ? null : d;
}

/** A column holding a list of strings, such as attendees or labels. */
export function strings(row: Row, key: string): string[] {
	const v = row[key];
	return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string" && !!x.trim()).map((x) => x.trim()) : [];
}

/** Minutes between two times, or null when either is missing or they run backwards. */
export function minutesBetween(a: Date | null, b: Date | null): number | null {
	if (!a || !b) return null;
	const m = (b.getTime() - a.getTime()) / 60000;
	return m > 0 ? m : null;
}

/** A length in minutes as people say it, "1 hr 30 min", from the app's one duration wording. */
export function minutesLabel(minutes: number): string {
	return durationLabel(Math.max(1, Math.round(minutes)));
}

export function timeOfDay(d: Date): string {
	return d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

export function longDate(d: Date): string {
	return d.toLocaleDateString(undefined, { weekday: "long", month: "long", day: "numeric", year: "numeric" });
}

/** "9:12 to 10:40 AM", or one time when there is no end. */
export function timeRange(start: Date | null, end: Date | null): string | null {
	if (!start) return null;
	if (!end || end <= start) return timeOfDay(start);
	return `${timeOfDay(start)} to ${timeOfDay(end)}`;
}

/**
 * An amount stored in cents, as the reader's currency format writes it.
 * Plaid's sign is kept: a positive amount left the account, a negative one
 * came back, so a negative amount reads as a refund.
 */
export function money(cents: number, currency = "USD"): { text: string; refund: boolean } {
	const value = Math.abs(cents) / 100;
	let text: string;
	try {
		text = new Intl.NumberFormat(undefined, { style: "currency", currency }).format(value);
	} catch {
		text = value.toFixed(2);
	}
	return { text, refund: cents < 0 };
}

/** HealthKit's "HKWorkoutActivityTypeTraditionalStrengthTraining" as "Traditional strength training". */
export function workoutName(type: string): string {
	const words = type
		.replace(/^HKWorkoutActivityType/, "")
		.replace(/[_-]+/g, " ")
		.replace(/([a-z])([A-Z])/g, "$1 $2")
		.trim()
		.toLowerCase();
	return words ? words.charAt(0).toUpperCase() + words.slice(1) : type;
}

export type Stage = "awake" | "rem" | "core" | "deep" | "asleep" | "in bed";
export type StageSpan = { stage: Stage; minutes: number; start: Date | null };

/**
 * A sleep record's `sleep_stages`. HealthKit sends a list whose entries name a
 * stage and either a start and end or a length in minutes. Entries in another
 * shape are skipped. A stage with a name this list does not know is skipped too,
 * since a chart of it would have no row to draw on.
 */
export function sleepStages(value: unknown): StageSpan[] {
	if (!Array.isArray(value)) return [];
	const out: StageSpan[] = [];
	for (const e of value) {
		if (!e || typeof e !== "object") continue;
		const r = e as Row;
		const stage = stageName(str(r, "stage") ?? str(r, "value") ?? str(r, "type") ?? "");
		if (!stage) continue;
		const start = date(r, "start") ?? date(r, "start_date") ?? date(r, "startDate");
		const end = date(r, "end") ?? date(r, "end_date") ?? date(r, "endDate");
		const minutes = num(r, "duration_minutes") ?? minutesBetween(start, end);
		if (minutes && minutes > 0) out.push({ stage, minutes, start });
	}
	return out;
}

function stageName(raw: string): Stage | null {
	const s = raw.toLowerCase().replace(/^hkcategoryvaluesleepanalysis/, "").replace(/[_\s]+/g, "");
	if (s.includes("rem")) return "rem";
	if (s.includes("deep")) return "deep";
	if (s.includes("core") || s.includes("light")) return "core";
	if (s.includes("awake")) return "awake";
	if (s.includes("inbed")) return "in bed";
	if (s.includes("asleep")) return "asleep";
	return null;
}

/** Each stage's minutes, in the order the chart draws them. */
export function stageTotals(spans: StageSpan[]): { stage: Stage; minutes: number }[] {
	const order: Stage[] = ["deep", "core", "rem", "asleep", "awake", "in bed"];
	return order
		.map((stage) => ({ stage, minutes: spans.filter((s) => s.stage === stage).reduce((a, s) => a + s.minutes, 0) }))
		.filter((t) => t.minutes > 0);
}

/** Text with markup stripped, for a calendar description that arrives as HTML. */
export function plainText(html: string): string {
	return html
		.replace(/<br\s*\/?>/gi, "\n")
		.replace(/<\/(p|div|li)>/gi, "\n")
		.replace(/<[^>]+>/g, "")
		.replace(/&nbsp;/g, " ")
		.replace(/&amp;/g, "&")
		.replace(/&lt;/g, "<")
		.replace(/&gt;/g, ">")
		.replace(/&quot;/g, '"')
		.replace(/&#39;/g, "'")
		.replace(/\n{3,}/g, "\n\n")
		.trim();
}

/**
 * A WMO weather code as a word, the same table the server's home weather
 * uses (`wmo_condition` in virtues-core/src/api/home.rs). Null for a code it
 * does not know.
 */
export function weatherCondition(code: number | null): string | null {
	if (code === null) return null;
	if (code === 0) return "Clear";
	if (code === 1 || code === 2) return "Mostly clear";
	if (code === 3) return "Overcast";
	if ([45, 48].includes(code)) return "Fog";
	if ([51, 53, 55, 56, 57].includes(code)) return "Drizzle";
	if ([61, 63, 65, 66, 67, 80, 81, 82].includes(code)) return "Rain";
	if ([71, 73, 75, 77, 85, 86].includes(code)) return "Snow";
	if ([95, 96, 99].includes(code)) return "Thunderstorm";
	return null;
}

/** A short length in seconds as people say it: "45 sec" under a minute, else "3 min" or "1 hr 5 min". */
export function secondsLabel(seconds: number): string {
	return seconds < 60 ? `${Math.max(1, Math.round(seconds))} sec` : minutesLabel(seconds / 60);
}
