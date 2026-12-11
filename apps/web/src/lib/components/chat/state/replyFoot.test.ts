import { describe, expect, it } from "vitest";
import toolIds from "$lib/ai/fixtures/tool-ids.json";
import { REPEATABLE_TOOLS, canTryAgain, nextSteps, replyMarkdown } from "./replyFoot";

const choices = (output: Record<string, unknown>, state = "output-available") => ({
	type: "tool-show",
	state,
	output: { kind: "choices", ...output },
});

describe("nextSteps", () => {
	it("reads the labels of the reply's choices call", () => {
		const parts = [{ type: "text", text: "Done." }, choices({ options: ["Text Nick", "Research more"] })];
		expect(nextSteps(parts)).toEqual({ options: ["Text Nick", "Research more"], question: null });
	});
	it("keeps the question an older server sends with them", () => {
		const parts = [choices({ title: " Check all three? ", options: ["Yes", "Not now"] })];
		expect(nextSteps(parts)).toEqual({ options: ["Yes", "Not now"], question: "Check all three?" });
	});
	it("is null for a reply with no choices, a chart, or a call that did not finish", () => {
		expect(nextSteps([{ type: "text", text: "Hello." }])).toBeNull();
		expect(nextSteps([{ type: "tool-show", state: "output-available", output: { kind: "chart", rows: [] } }])).toBeNull();
		expect(nextSteps([choices({ options: ["Yes"] }, "input-available")])).toBeNull();
		expect(nextSteps([choices({ options: [] })])).toBeNull();
	});
});

describe("replyMarkdown", () => {
	it("joins the reply's text and leaves tool calls out", () => {
		const parts = [
			{ type: "text", text: "First." },
			{ type: "tool-sql_query", state: "output-available", output: {} },
			{ type: "text", text: "Second.\n" },
		];
		expect(replyMarkdown(parts)).toBe("First.\n\nSecond.");
	});
});

describe("canTryAgain", () => {
	it("allows a reply that only read", () => {
		expect(canTryAgain([{ type: "text", text: "Hi" }])).toBe(true);
		expect(canTryAgain([{ type: "tool-sql_query" }, { type: "tool-show" }, { type: "text", text: "Hi" }])).toBe(true);
	});
	it("refuses a reply that wrote, sent or drove something", () => {
		expect(canTryAgain([{ type: "tool-send_imessage" }])).toBe(false);
		expect(canTryAgain([{ type: "tool-sql_query" }, { type: "tool-create_task" }])).toBe(false);
		expect(canTryAgain([{ type: "dynamic-tool", toolName: "edit_page" }])).toBe(false);
	});
	it("refuses a tool it has never heard of", () => {
		expect(canTryAgain([{ type: "tool-brand_new_tool" }])).toBe(false);
	});
	it("names only tools the server has", () => {
		for (const name of REPEATABLE_TOOLS) expect(toolIds).toContain(name);
	});
});
