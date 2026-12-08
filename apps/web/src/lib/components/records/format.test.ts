import { describe, expect, it } from "vitest";
import { minutesBetween, money, num, plainText, secondsLabel, sleepStages, stageTotals, str, strings, timeRange, weatherCondition, workoutName } from "./format";

describe("reading a row", () => {
	it("returns null for a missing or wrong-shaped column", () => {
		const row = { a: "  ", b: 3, c: "4.5", d: "x", e: ["Nick", 2, " "] };
		expect(str(row, "a")).toBeNull();
		expect(num(row, "b")).toBe(3);
		expect(num(row, "c")).toBe(4.5);
		expect(num(row, "d")).toBeNull();
		expect(strings(row, "e")).toEqual(["Nick"]);
		expect(strings(row, "missing")).toEqual([]);
	});

	it("measures only forward time", () => {
		const a = new Date("2026-12-08T10:00:00Z");
		const b = new Date("2026-12-08T11:30:00Z");
		expect(minutesBetween(a, b)).toBe(90);
		expect(minutesBetween(b, a)).toBeNull();
		expect(timeRange(a, null)).not.toContain("to");
		expect(timeRange(a, b)).toContain(" to ");
	});
});

describe("money", () => {
	it("reads cents, and a negative amount as a refund", () => {
		expect(money(1450).text).toContain("14.50");
		expect(money(1450).refund).toBe(false);
		expect(money(-899).refund).toBe(true);
		expect(money(-899).text).not.toContain("-");
	});
});

describe("workout names", () => {
	it("drops HealthKit's prefix and splits the words", () => {
		expect(workoutName("HKWorkoutActivityTypeRunning")).toBe("Running");
		expect(workoutName("HKWorkoutActivityTypeTraditionalStrengthTraining")).toBe("Traditional strength training");
		expect(workoutName("cycling")).toBe("Cycling");
	});
});

describe("sleep stages", () => {
	it("reads timed entries and length-only entries, and skips the rest", () => {
		const spans = sleepStages([
			{ stage: "HKCategoryValueSleepAnalysisAsleepDeep", start: "2026-12-08T04:00:00Z", end: "2026-12-08T04:40:00Z" },
			{ value: "REM", duration_minutes: 25 },
			{ stage: "AsleepCore", duration_minutes: 90 },
			{ stage: "Awake", duration_minutes: 5 },
			{ stage: "something else", duration_minutes: 10 },
			"not an entry",
		]);
		expect(spans.map((s) => [s.stage, s.minutes])).toEqual([
			["deep", 40],
			["rem", 25],
			["core", 90],
			["awake", 5],
		]);
		expect(spans[0].start).not.toBeNull();
		expect(stageTotals(spans).map((t) => t.stage)).toEqual(["deep", "core", "rem", "awake"]);
		expect(sleepStages(null)).toEqual([]);
	});
});

describe("plain text", () => {
	it("strips a description's markup and keeps its breaks", () => {
		expect(plainText("<p>Bring one passage.</p><p>Chapter four &amp; five<br>Room 2</p>")).toBe("Bring one passage.\nChapter four & five\nRoom 2");
	});
});

describe("weatherCondition", () => {
	it("names the codes the server's home weather names, and nothing else", () => {
		expect(weatherCondition(0)).toBe("Clear");
		expect(weatherCondition(2)).toBe("Mostly clear");
		expect(weatherCondition(63)).toBe("Rain");
		expect(weatherCondition(96)).toBe("Thunderstorm");
		expect(weatherCondition(42)).toBeNull();
		expect(weatherCondition(null)).toBeNull();
	});
});

describe("secondsLabel", () => {
	it("says seconds under a minute and minutes after", () => {
		expect(secondsLabel(45)).toBe("45 sec");
		expect(secondsLabel(0.2)).toBe("1 sec");
		expect(secondsLabel(180)).toBe("3 min");
	});
});
