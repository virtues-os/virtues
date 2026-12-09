/**
 * The voice setting: the listed voices with the chosen one marked, a choice
 * saved at once, and a failed save putting the previous voice back.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

const api = vi.hoisted(() => ({
  request: vi.fn(),
  getAssistantProfile: vi.fn(),
  updateAssistantProfile: vi.fn(),
}));
vi.mock("$lib/api/client", async (orig) => ({ ...(await orig()), ...api }));
const toast = vi.hoisted(() => ({ error: vi.fn() }));
vi.mock("svelte-sonner", () => ({ toast }));

const { default: VoiceSettings } = await import("./VoiceSettings.svelte");

const VOICES = ["Ara", "Rex", "Eve", "Leo", "Sal", "Una"];

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | undefined;

async function settle() {
  for (let i = 0; i < 4; i++) await tick();
  flushSync();
}

function radios() {
  return [...target.querySelectorAll<HTMLButtonElement>("[role=radio]")].map((b) => ({
    name: b.textContent!.trim(),
    checked: b.getAttribute("aria-checked") === "true",
    button: b,
  }));
}

async function open(voice: string | null) {
  api.request.mockImplementation(async (path: string) => {
    if (path === "/voice/voices") return { voices: VOICES };
    throw new Error(`unexpected ${path}`);
  });
  api.getAssistantProfile.mockResolvedValue({ voice });
  mounted = mount(VoiceSettings, { target });
  await settle();
}

beforeEach(() => {
  vi.clearAllMocks();
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (mounted) unmount(mounted);
  mounted = undefined;
  target.remove();
});

describe("VoiceSettings", () => {
  it("lists the six voices and marks the first when none was chosen", async () => {
    await open(null);
    expect(radios().map((r) => r.name)).toEqual(VOICES);
    expect(radios().filter((r) => r.checked).map((r) => r.name)).toEqual(["Ara"]);
  });

  it("marks the chosen voice", async () => {
    await open("Eve");
    expect(radios().find((r) => r.checked)?.name).toBe("Eve");
  });

  it("saves a choice at once", async () => {
    await open("Ara");
    api.updateAssistantProfile.mockResolvedValue({});
    radios().find((r) => r.name === "Rex")!.button.click();
    await settle();
    expect(api.updateAssistantProfile).toHaveBeenCalledWith({ voice: "Rex" });
    expect(radios().find((r) => r.checked)?.name).toBe("Rex");
  });

  it("puts the previous voice back when the save fails", async () => {
    await open("Ara");
    api.updateAssistantProfile.mockRejectedValue(new Error("down"));
    radios().find((r) => r.name === "Leo")!.button.click();
    await settle();
    expect(radios().find((r) => r.checked)?.name).toBe("Ara");
    expect(target.querySelector("[role=alert]")?.textContent).toContain("kept the voice before");
  });

  it("says so when the voices cannot load", async () => {
    api.request.mockRejectedValue(new Error("down"));
    api.getAssistantProfile.mockResolvedValue({ voice: null });
    mounted = mount(VoiceSettings, { target });
    await settle();
    expect(radios()).toEqual([]);
    expect(target.querySelector("[role=alert]")?.textContent).toContain("couldn't load the voices");
  });
});
