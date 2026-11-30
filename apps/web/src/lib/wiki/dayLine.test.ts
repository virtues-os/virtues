import { describe, expect, it } from "vitest";
import type { DayEvent } from "./types";
import { dayWindow, mostUnlikeUsual, usualScore } from "./dayLine";

const CHICAGO = "America/Chicago";
const HOUR = 3_600_000;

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

describe("dayWindow", () => {
	it("runs local midnight to local midnight", () => {
		const w = dayWindow("2026-05-13", CHICAGO);
		expect(new Date(w.startMs).toISOString()).toBe("2026-05-13T05:00:00.000Z");
		expect(w.endMs - w.startMs).toBe(24 * HOUR);
	});

	it("is 23 hours on the spring-forward day and 25 on the fall-back day", () => {
		const spring = dayWindow("2026-03-08", CHICAGO);
		expect(new Date(spring.startMs).toISOString()).toBe("2026-03-08T06:00:00.000Z");
		expect(spring.endMs - spring.startMs).toBe(23 * HOUR);
		const fall = dayWindow("2026-11-01", CHICAGO);
		expect(new Date(fall.startMs).toISOString()).toBe("2026-11-01T05:00:00.000Z");
		expect(fall.endMs - fall.startMs).toBe(25 * HOUR);
	});

});

describe("how unlike your usual", () => {
	it("falls back to the global score when the local one is missing", () => {
		expect(usualScore(ev("a", "2026-05-13T14:30:00Z", "2026-05-13T15:30:00Z", { noveltyZ: 1.4 }))).toBe(1.4);
	});

	it("names the event furthest from usual, and none when nothing is far enough", () => {
		const day = [
			ev("market", "2026-05-13T15:40:00Z", "2026-05-13T16:20:00Z", { localNoveltyZ: 1.6 }),
			ev("concert", "2026-05-14T00:30:00Z", "2026-05-14T02:30:00Z", { noveltyZ: 0.3, localNoveltyZ: 2.7 }),
			ev("gap", "2026-05-13T05:00:00Z", "2026-05-13T12:00:00Z", { isUnknown: true, noveltyZ: 5 }),
		];
		expect(mostUnlikeUsual(day)).toBe("concert");
		expect(mostUnlikeUsual([ev("desk", "2026-05-13T13:10:00Z", "2026-05-13T14:10:00Z", { noveltyZ: 0.9 })])).toBeNull();
	});
});
