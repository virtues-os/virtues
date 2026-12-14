/**
 * Home's picture when it moves: a picture with a loop plays it over its
 * still, fades it in once it plays, pauses it while the window is hidden,
 * and shows the still alone under Reduce motion.
 */

import { afterEach, beforeEach, describe, expect, it, vi, type Mock } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import type { Shown } from "$lib/stores/background.svelte";

const motion = $state({ reduced: false });
const background = $state({ shown: { kind: "none" } as Shown, appearance: "light", arrived: null as Shown | null, start() {} });
vi.mock("$lib/stores/motion.svelte", () => ({ motion, reducedMotion: () => motion.reduced }));
vi.mock("$lib/stores/background.svelte", () => ({
	background,
	isStrip: (s: Shown) => s.kind === "picture" && s.strip,
}));

const { default: Background } = await import("./Background.svelte");

function picture(moves: boolean): Shown {
	return {
		kind: "picture",
		key: "moving/drift/tide:light",
		avif: "/f/tide-896.avif 896w, /f/tide-1792.avif 1792w",
		src: "/f/tide-1792.avif",
		title: "Tide",
		dim: false,
		strip: true,
		focus: [0.5, 0.5],
		ink: "dark",
		sample: "/f/tide-896.avif",
		loop: moves ? [{ src: "/f/tide.mp4", type: "video/mp4" }] : [],
	};
}

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
let play: Mock<() => Promise<void>>;
let pause: Mock<() => void>;

function show(shown: Shown) {
	background.shown = shown;
	mounted = mount(Background, { target });
	flushSync();
}

beforeEach(() => {
	play = vi.fn(() => Promise.resolve());
	pause = vi.fn();
	vi.spyOn(HTMLMediaElement.prototype, "play").mockImplementation(play);
	vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(pause);
	motion.reduced = false;
	target = document.createElement("div");
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
	vi.restoreAllMocks();
});

describe("Background", () => {
	it("plays a picture's loop over its still, muted, looping and inline", () => {
		show(picture(true));
		expect(target.querySelector("img")?.getAttribute("src")).toBe("/f/tide-1792.avif");
		const video = target.querySelector("video");
		expect(video).not.toBeNull();
		expect(video!.muted).toBe(true);
		expect(video!.loop).toBe(true);
		expect(video!.hasAttribute("playsinline")).toBe(true);
		const sources = [...video!.querySelectorAll("source")].map((s) => [s.getAttribute("src"), s.getAttribute("type")]);
		expect(sources).toEqual([["/f/tide.mp4", "video/mp4"]]);
		expect(play).toHaveBeenCalled();

		expect(video!.classList.contains("playing")).toBe(false);
		video!.dispatchEvent(new Event("playing"));
		flushSync();
		expect(video!.classList.contains("playing")).toBe(true);
	});

	it("shows the still alone under Reduce motion", () => {
		motion.reduced = true;
		show(picture(true));
		expect(target.querySelector("img")).not.toBeNull();
		expect(target.querySelector("video")).toBeNull();
		expect(play).not.toHaveBeenCalled();
	});

	it("makes no video for a still", () => {
		show(picture(false));
		expect(target.querySelector("img")).not.toBeNull();
		expect(target.querySelector("video")).toBeNull();
	});

	it("pauses the loop while the window is hidden, and plays it when it shows again", () => {
		show(picture(true));
		play.mockClear();
		const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
		document.dispatchEvent(new Event("visibilitychange"));
		expect(pause).toHaveBeenCalledTimes(1);
		expect(play).not.toHaveBeenCalled();

		hidden.mockReturnValue(false);
		document.dispatchEvent(new Event("visibilitychange"));
		expect(play).toHaveBeenCalledTimes(1);
	});
});
