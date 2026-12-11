import { describe, expect, it } from "vitest";
import { dayStartIn } from "./dayArticle";
import { dayStretches, daylineRows, lengthWords, wallClock } from "./dayHours";
import type { DayEvent } from "./types";

const CHICAGO = "America/Chicago";

function ev(id: string, start: string, end: string, over: Partial<DayEvent> = {}): DayEvent {
	const s = new Date(start);
	const e = new Date(end);
	return {
		id,
		startTime: s,
		endTime: e,
		durationMinutes: Math.round((e.getTime() - s.getTime()) / 60_000),
		autoLabel: id,
		sourceIds: [],
		noveltyZ: null,
		localNoveltyZ: null,
		autonomicZ: null,
		avgHr: null,
		hrZ: null,
		topics: [],
		eventSummary: null,
		agentAction: null,
		isSleep: false,
		userHidden: false,
		entities: [],
		entityNames: {},
		topicNovelty: null,
		entityNovelty: null,
		entityTimestamps: null,
		isUserAdded: false,
		isUserEdited: false,
		...over,
	};
}

// Wednesday, May 13, 2026 in Chicago: 05:00Z to 05:00Z the next day.
const start = dayStartIn("2026-05-13", CHICAGO);
const end = dayStartIn("2026-05-14", CHICAGO);

describe("dayStretches", () => {
	it("cuts an event that began the day before, and one that runs past midnight, to the day", () => {
		const s = dayStretches(
			[
				ev("night", "2026-05-13T03:00:00Z", "2026-05-13T11:30:00Z"),
				ev("late", "2026-05-14T03:00:00Z", "2026-05-14T08:00:00Z"),
			],
			start,
			end,
		);
		expect(s.map((x) => [x.id, x.start, x.end])).toEqual([
			["night", start, Date.parse("2026-05-13T11:30:00Z")],
			["late", Date.parse("2026-05-14T03:00:00Z"), end],
		]);
	});

	it("drops a hidden event and one outside the day, and puts the rest in order", () => {
		const s = dayStretches(
			[
				ev("dinner", "2026-05-14T00:00:00Z", "2026-05-14T01:00:00Z"),
				ev("hidden", "2026-05-13T15:00:00Z", "2026-05-13T16:00:00Z", { userHidden: true }),
				ev("yesterday", "2026-05-13T01:00:00Z", "2026-05-13T04:00:00Z"),
				ev("desk", "2026-05-13T14:00:00Z", "2026-05-13T17:00:00Z"),
			],
			start,
			end,
		);
		expect(s.map((x) => x.id)).toEqual(["desk", "dinner"]);
	});

	it("uses your name for an event over the server's, and marks travel and silence", () => {
		const s = dayStretches(
			[
				ev("a", "2026-05-13T14:00:00Z", "2026-05-13T15:00:00Z", { userLabel: "Coffee with Nick" }),
				ev("b", "2026-05-13T15:00:00Z", "2026-05-13T16:00:00Z", { isTransit: true }),
				ev("c", "2026-05-13T16:00:00Z", "2026-05-13T17:00:00Z", { isUnknown: true }),
			],
			start,
			end,
		);
		expect(s.map((x) => [x.label, x.travel, x.unknown])).toEqual([
			["Coffee with Nick", false, false],
			["b", true, false],
			["c", false, true],
		]);
	});
});

describe("wallClock", () => {
	it("writes an instant on the zone's clock with no offset", () => {
		expect(wallClock(Date.parse("2026-05-13T13:36:00Z"), CHICAGO)).toBe("2026-05-13T08:36:00");
		expect(wallClock(Date.parse("2026-05-13T13:36:00Z"), "Europe/Rome")).toBe("2026-05-13T15:36:00");
	});

	it("writes midnight as 00, never 24", () => {
		expect(wallClock(start, CHICAGO)).toBe("2026-05-13T00:00:00");
	});
});

describe("daylineRows", () => {
	it("leaves unrecorded stretches out and names travel", () => {
		const rows = daylineRows(
			dayStretches(
				[
					ev("desk", "2026-05-13T14:00:00Z", "2026-05-13T17:00:00Z"),
					ev("gap", "2026-05-13T17:00:00Z", "2026-05-13T18:00:00Z", { isUnknown: true }),
					ev("drive", "2026-05-13T18:00:00Z", "2026-05-13T18:30:00Z", { isTransit: true }),
				],
				start,
				end,
			),
			CHICAGO,
			end,
		);
		expect(rows).toEqual([
			{ start: "2026-05-13T09:00:00", end: "2026-05-13T12:00:00", label: "desk", mode: null },
			{ start: "2026-05-13T13:00:00", end: "2026-05-13T13:30:00", label: "drive", mode: "Travel" },
		]);
	});

	it("keeps a stretch that ends at the next midnight on its own day", () => {
		const [row] = daylineRows(dayStretches([ev("late", "2026-05-14T03:00:00Z", "2026-05-14T05:00:00Z")], start, end), CHICAGO, end);
		expect(row).toMatchObject({ start: "2026-05-13T22:00:00", end: "2026-05-13T23:59:59" });
	});

	it("never writes a stretch in the day's last second as ending before it starts", () => {
		const [row] = daylineRows(dayStretches([ev("last", "2026-05-14T04:59:59.500Z", "2026-05-14T05:00:00Z")], start, end), CHICAGO, end);
		expect(row.start).toBe("2026-05-13T23:59:59");
		expect(row.end).toBe("2026-05-13T23:59:59");
	});
});

describe("lengthWords", () => {
	it("says minutes, hours, or both", () => {
		expect(lengthWords(10 * 60_000)).toBe("10m");
		expect(lengthWords(4 * 3_600_000)).toBe("4h");
		expect(lengthWords(4.5 * 3_600_000)).toBe("4h 30m");
		expect(lengthWords(20_000)).toBe("1m");
	});
});
