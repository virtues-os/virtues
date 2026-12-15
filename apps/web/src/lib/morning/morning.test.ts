import { describe, expect, it } from "vitest";
import { entryLines, firstsOf, hoursIn, nextLine, untilLabel, weekdayOf, type MorningEntry } from "./morning";

const entry = (title: string, start_hour: number, end_hour: number, is_all_day = false): MorningEntry => ({
	id: title,
	title,
	start_hour,
	end_hour,
	is_all_day,
	location_name: null,
});

describe("the morning card's clock", () => {
	it("reads the hour on the day's own zone", () => {
		const at = new Date(Date.UTC(2026, 2, 10, 15, 30));
		expect(hoursIn("America/Chicago", at)).toBeCloseTo(10.5);
		expect(hoursIn("UTC", at)).toBeCloseTo(15.5);
	});

	it("says how long until a time", () => {
		expect(untilLabel(9, 9.25)).toBe("in 15 min");
		expect(untilLabel(9, 10)).toBe("in 1 h");
		expect(untilLabel(9, 10.5)).toBe("in 1 h 30 min");
		expect(untilLabel(9, 9)).toBe("in 1 min");
	});

	it("names the weekday of a date", () => {
		expect(weekdayOf("2026-03-09")).toBe("Monday");
	});
});

describe("today's entries", () => {
	const events = [entry("Design review", 10, 11), entry("Standup", 9, 9.25), entry("Holiday", 0, 24, true), entry("Lunch with David Okafor", 12.5, 13.5)];

	it("lists all-day entries first, then by start, and marks only the next", () => {
		const lines = entryLines(events, 9.5);
		expect(lines.map((l) => l.entry.title)).toEqual(["Holiday", "Standup", "Design review", "Lunch with David Okafor"]);
		expect(lines.map((l) => l.past)).toEqual([false, true, false, false]);
		expect(lines.map((l) => l.status)).toEqual(["", "", "in 30 min", ""]);
	});

	it("says an entry under way runs until its end", () => {
		const line = entryLines(events, 10.25).find((l) => l.entry.title === "Design review");
		expect(line?.status.startsWith("now, until ")).toBe(true);
		expect(nextLine(events, 10.25).startsWith("Design review until ")).toBe(true);
	});

	it("says when nothing is left", () => {
		expect(nextLine(events, 14)).toBe("Nothing else on your calendar today");
	});
});

describe("what was new", () => {
	it("puts people before places and keeps three", () => {
		const day = { date: "2026-03-09", route: "/day/day_2026-03-09", cover: null, subject: null, summary: "A quiet day.", new_people: ["Nick"], new_places: ["Larkspur Cafe", "Hollow Street Library", "Pine Hill Market"] };
		expect(firstsOf(day)).toEqual(["First message from Nick", "First visit to Larkspur Cafe", "First visit to Hollow Street Library"]);
	});
});
