import { describe, expect, it } from "vitest";
import { isUnnamed, speakerTurns, taggedTurns, wordShares } from "./transcript";

describe("a transcript's turns", () => {
	it("splits at every speaker tag, on its own line or inline, and drops the tags", () => {
		expect(speakerTurns("[Speaker 1]: Is the kettle on?\n[Speaker 2]: Just boiled.")).toEqual(["Is the kettle on?", "Just boiled."]);
		expect(speakerTurns("[Speaker]: Two sugars. [Speaker 2]: None for me.")).toEqual(["Two sugars.", "None for me."]);
	});

	it("reads untagged words as one turn, and nothing as none", () => {
		expect(speakerTurns("The tea went cold.")).toEqual(["The tea went cold."]);
		expect(speakerTurns(null)).toEqual([]);
	});

	it("keeps the tag a meeting source wrote, a name included", () => {
		expect(taggedTurns("[David Okafor]: Running late.\n[Mei Lin]: Start without him.")).toEqual([
			{ speaker: "David Okafor", text: "Running late." },
			{ speaker: "Mei Lin", text: "Start without him." },
		]);
	});

	it("keeps words before the first tag, with no speaker", () => {
		expect(taggedTurns("Hello? [Speaker 2]: Hi.")).toEqual([
			{ speaker: null, text: "Hello?" },
			{ speaker: "Speaker 2", text: "Hi." },
		]);
	});
});

describe("speakers", () => {
	it("tells the recorder's numbered voices from names", () => {
		expect(isUnnamed("Speaker 1")).toBe(true);
		expect(isUnnamed("Speaker 3")).toBe(true);
		expect(isUnnamed("Nick")).toBe(false);
	});

	it("reads the recorder's two spellings of its first voice as one speaker", () => {
		const turns = taggedTurns("[Speaker]: Hi. [Speaker 1]: Again. [Speaker 2]: Hello.");
		expect(turns.map((t) => t.speaker)).toEqual(["Speaker 1", "Speaker 1", "Speaker 2"]);
		expect(wordShares(turns).map((s) => s.speaker)).toEqual(["Speaker 1", "Speaker 2"]);
	});

	it("counts each speaker's share of the words, in the order they first spoke", () => {
		const shares = wordShares(taggedTurns("[Nick]: one two three [David Okafor]: four [Nick]: five six seven eight"));
		expect(shares.map((s) => [s.speaker, s.words])).toEqual([
			["Nick", 7],
			["David Okafor", 1],
		]);
		expect(shares[0].share).toBeCloseTo(7 / 8);
	});
});
