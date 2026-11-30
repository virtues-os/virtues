/**
 * Your own AI provider: a save the endpoint answered with an error says so,
 * and removing the key claims nothing about where calls go next.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

const api = vi.hoisted(() => ({
  getByoKey: vi.fn(),
  setByoKey: vi.fn(),
  deleteByoKey: vi.fn(),
}));
vi.mock("$lib/api/client", async (orig) => ({ ...(await orig()), ...api }));
const toast = vi.hoisted(() => ({
  success: vi.fn(),
  warning: vi.fn(),
  error: vi.fn(),
}));
vi.mock("svelte-sonner", () => ({ toast }));
const dialog = vi.hoisted(() => ({ confirmAction: vi.fn() }));
vi.mock("$lib/stores/dialog.svelte", () => dialog);
// The page's back link opens a tab through the window shell, which loads
// the whole app; nothing here presses it.
vi.mock("$lib/settings/focus", () => ({ openSettingsPage: vi.fn() }));
// The `$lib` barrel loads every store; the page needs only these two.
vi.mock("$lib", async () => ({
  Button: (await import("$lib/components/Button.svelte")).default,
  Input: (await import("$lib/components/Input.svelte")).default,
}));

// Where the ChatGPT plan stands. The sign-in itself belongs to ChatGptPlan;
// here it only has to be mounted or not.
const plan = vi.hoisted(() => ({ getChatGptPlan: vi.fn() }));
vi.mock("$lib/api/chatgptPlan", async (orig) => ({ ...(await orig()), ...plan }));
const chatGptPlan = vi.hoisted(() => vi.fn());
vi.mock("$lib/components/ai/ChatGptPlan.svelte", () => ({ default: chatGptPlan }));

const { default: ByoPage } = await import("./ByoPage.svelte");

const NONE = {
  configured: false,
  provider: null,
  models: {},
  default_model: null,
  endpoint_url: null,
  context_window: null,
  created_at: null,
};
const SET = {
  ...NONE,
  configured: true,
  endpoint_url: "https://gateway.example.com/v1/chat/completions",
};

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
async function settle() {
  for (let i = 0; i < 6; i++) await tick();
  flushSync();
}
function type(id: string, value: string) {
  const input = target.querySelector<HTMLInputElement>(`#${id}`)!;
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}
function button(label: string) {
  const b = [...target.querySelectorAll("button")].find(
    (b) => b.textContent?.trim() === label,
  );
  if (!b) throw new Error(`no button named ${label}`);
  return b;
}
async function open() {
  mounted = mount(ByoPage, { target });
  await settle();
}

beforeEach(() => {
  vi.clearAllMocks();
  plan.getChatGptPlan.mockResolvedValue({ connected: false, sign_in_ended: false });
  target = document.createElement("div");
  document.body.appendChild(target);
});
afterEach(() => {
  if (mounted) unmount(mounted);
  mounted = null;
  target.remove();
});

describe("Saving a key", () => {
  it("says the test call failed when the server saved with a warning", async () => {
    api.getByoKey.mockResolvedValue(NONE);
    const warning =
      "Your server saved the key, but gateway.example.com answered a test call for the model example/model with error 404. If replies fail, check the address and the model names.";
    api.setByoKey.mockResolvedValueOnce({ ok: true, warning });
    await open();

    type("byo-url-input", "https://gateway.example.com/v1/chat/completions");
    type("byo-key-input", "sk-test-0000");
    button("Check and use it").click();
    await settle();

    expect(toast.warning).toHaveBeenCalledWith(
      "Key saved, but the test call failed",
      { description: warning },
    );
    expect(toast.success).not.toHaveBeenCalled();
  });

  it("says calls go to the endpoint when the test call worked", async () => {
    api.getByoKey.mockResolvedValue(NONE);
    api.setByoKey.mockResolvedValueOnce({ ok: true });
    await open();

    type("byo-url-input", "https://gateway.example.com/v1/chat/completions");
    type("byo-key-input", "sk-test-0000");
    button("Check and use it").click();
    await settle();

    expect(toast.success).toHaveBeenCalledWith(
      "Key saved. AI calls now go to your endpoint.",
    );
    expect(toast.warning).not.toHaveBeenCalled();
  });
});

describe("Removing the key", () => {
  it("does not promise the calls go back to a subscription", async () => {
    api.getByoKey.mockResolvedValueOnce(SET).mockResolvedValueOnce(NONE);
    api.deleteByoKey.mockResolvedValueOnce({ ok: true });
    dialog.confirmAction.mockResolvedValueOnce(true);
    await open();

    button("Stop using it").click();
    await settle();

    const asked = dialog.confirmAction.mock.calls[0][0] as { body: string };
    expect(asked.body).not.toMatch(/go back through your Virtues subscription/);
    expect(asked.body).toContain("stops sending AI calls to your endpoint");
    expect(api.deleteByoKey).toHaveBeenCalledTimes(1);
    const [said] = toast.success.mock.calls[0] as [string];
    expect(said).toBe(
      "Key removed. Your server no longer sends AI calls to your endpoint.",
    );
    expect(said).not.toMatch(/subscription/);
  });
});

describe("The ChatGPT plan", () => {
  it("offers no sign-in while the plan is hidden and the server has none", async () => {
    api.getByoKey.mockResolvedValue(NONE);
    await open();
    expect(chatGptPlan).not.toHaveBeenCalled();
  });

  it("still shows a plan the server is signed in to, so it can sign out", async () => {
    api.getByoKey.mockResolvedValue(NONE);
    plan.getChatGptPlan.mockResolvedValue({ connected: true, sign_in_ended: false, slot_models: {} });
    await open();
    expect(chatGptPlan).toHaveBeenCalledTimes(1);
  });
});
