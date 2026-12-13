/**
 * The row under the newest reply: the next steps as pills with the first
 * one filled, and the reply's own actions only where they can be taken.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount, tick } from "svelte";

const copyText = vi.fn(async (_text: string) => {});
vi.mock("$lib/utils/clipboard", () => ({ copyText }));

const { default: ReplyFoot } = await import("./ReplyFoot.svelte");

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;

function show(props: Record<string, unknown>) {
	mounted = mount(ReplyFoot, { target, props: { text: "You settled it on Tuesday.", ...props } as never });
	flushSync();
}

const pills = () => [...target.querySelectorAll<HTMLButtonElement>(".steps button")];
const action = (label: string) => target.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`);

beforeEach(() => {
	target = document.createElement("div");
	document.body.appendChild(target);
	copyText.mockClear();
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

describe("ReplyFoot", () => {
	it("draws the steps as pills, the first one filled", () => {
		show({ steps: ["Ask Nick", "Add to calendar", "Move the dentist"] });
		expect(pills().map((p) => p.textContent?.trim())).toEqual(["Ask Nick", "Add to calendar", "Move the dentist"]);
		expect(pills().map((p) => p.dataset.variant)).toEqual(["primary", "secondary", "secondary"]);
	});

	it("sends a pill's words once, and lets go when the chat could not take them", async () => {
		const onStep = vi.fn(async () => false);
		show({ steps: ["Ask Nick", "Research more"], onStep });
		pills()[1].click();
		flushSync();
		expect(onStep).toHaveBeenCalledWith("Research more");
		expect(pills().every((p) => p.disabled)).toBe(true);
		await tick();
		await tick();
		flushSync();
		expect(pills().every((p) => !p.disabled)).toBe(true);
	});

	it("shows the question only when a server sent one with the steps", () => {
		show({ steps: ["Yes", "Not now"], question: "Check all three?" });
		expect(target.querySelector(".question")?.textContent).toBe("Check all three?");
		unmount(mounted!);
		show({ steps: ["Ask Nick"] });
		expect(target.querySelector(".question")).toBeNull();
	});

	it("copies the reply's markdown", async () => {
		show({});
		action("Copy")!.click();
		await tick();
		expect(copyText).toHaveBeenCalledWith("You settled it on Tuesday.");
	});

	it("offers Save as page and Try again only when the chat passes them", () => {
		show({});
		expect(target.querySelector(".steps")).toBeNull();
		expect(action("Copy")).not.toBeNull();
		expect(action("Save as page")).toBeNull();
		expect(action("Try again")).toBeNull();
		unmount(mounted!);
		const onSavePage = vi.fn(async () => {});
		const onTryAgain = vi.fn();
		show({ onSavePage, onTryAgain });
		action("Save as page")!.click();
		action("Try again")!.click();
		expect(onSavePage).toHaveBeenCalledTimes(1);
		expect(onTryAgain).toHaveBeenCalledTimes(1);
	});

	it("shows the key on the main pill only while it takes the step", () => {
		show({ steps: ["Ask Nick", "Research more"], keyed: true });
		expect(pills().map((p) => p.querySelector(".key") !== null)).toEqual([true, false]);
		unmount(mounted!);
		show({ steps: ["Ask Nick", "Research more"] });
		expect(target.querySelector(".key")).toBeNull();
	});

	it("takes the main step once from the key, and says when there is none", () => {
		const onStep = vi.fn(async () => true);
		show({ steps: ["Ask Nick", "Research more"], onStep });
		const foot = mounted as unknown as { takeFirst: () => boolean };
		expect(foot.takeFirst()).toBe(true);
		expect(foot.takeFirst()).toBe(false);
		expect(onStep).toHaveBeenCalledTimes(1);
		expect(onStep).toHaveBeenCalledWith("Ask Nick");
		unmount(mounted!);
		show({ onStep });
		expect((mounted as unknown as { takeFirst: () => boolean }).takeFirst()).toBe(false);
	});
});
