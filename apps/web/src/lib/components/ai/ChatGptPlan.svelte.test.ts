/**
 * Use your ChatGPT plan, against a mocked server and a mocked desktop app:
 * the three hops of the sign-in, a second press while the browser is open,
 * errors mapped to sentences written for the person, a callback that carried OpenAI's error, the one-time
 * confirmation, signing out, a sign-in that ended, and the line shown
 * outside the desktop app; and a host that draws the main button itself.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";

const api = vi.hoisted(() => ({
  getChatGptPlan: vi.fn(),
  startChatGptSignIn: vi.fn(),
  finishChatGptSignIn: vi.fn(),
  signOutChatGpt: vi.fn(),
  confirmChatGptPlan: vi.fn(),
}));
vi.mock("$lib/api/chatgptPlan", () => api);

const bridge = vi.hoisted(() => ({
  chatGptSignInSupport: vi.fn(),
  chatGptSignIn: vi.fn(),
}));
vi.mock("$lib/tauri/bridge", () => bridge);

const { ApiError } = await import("$lib/api/client");
const { default: ChatGptPlan } = await import("./ChatGptPlan.svelte");

/** A refusal as this server's ChatGPT routes send it: a sentence in JSON. */
const refusal = (status: number, error: string) =>
  new ApiError(status, error, { error });

const SIGNED_OUT = {
  connected: false,
  sign_in_ended: false,
  email: null,
  plan: null,
  models: [],
  slot_models: {},
};
const SIGNED_IN = {
  connected: true,
  sign_in_ended: false,
  email: "nick@example.com",
  plan: "plus",
  models: ["m"],
  slot_models: { standard: { slug: "m", name: "M" } },
};
const ENDED = { ...SIGNED_OUT, sign_in_ended: true, email: "nick@example.com" };

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? "").replace(/\s+/g, " ");
const button = (label: string) =>
  [...target.querySelectorAll("button")].find(
    (b) => b.textContent?.trim() === label,
  ) ?? null;

async function settle() {
  for (let i = 0; i < 5; i++) await Promise.resolve();
  await new Promise((r) => setTimeout(r, 0));
  flushSync();
}

/** A promise the test resolves or rejects when it chooses. */
function later<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

beforeEach(() => {
  vi.clearAllMocks();
  api.getChatGptPlan.mockResolvedValue(SIGNED_OUT);
  api.startChatGptSignIn.mockResolvedValue({
    auth_url: "https://auth.example.com/authorize?state=s1",
    state: "s1",
  });
  api.finishChatGptSignIn.mockResolvedValue({
    connected: true,
    email: "nick@example.com",
    plan: "plus",
  });
  api.signOutChatGpt.mockResolvedValue({});
  api.confirmChatGptPlan.mockResolvedValue({});
  bridge.chatGptSignInSupport.mockResolvedValue("ready");
  bridge.chatGptSignIn.mockResolvedValue({
    code: "c1",
    state: "s1",
    clientId: "app_1",
  });
  target = document.createElement("div");
  document.body.appendChild(target);
  vi.spyOn(console, "error").mockImplementation(() => {});
  vi.spyOn(console, "warn").mockImplementation(() => {});
});

afterEach(() => {
  if (mounted) unmount(mounted);
  mounted = null;
  target.remove();
  vi.restoreAllMocks();
});

function open(onconnected = vi.fn()) {
  mounted = mount(ChatGptPlan, { target, props: { onconnected } });
  return onconnected;
}

describe("ChatGptPlan", () => {
  it("says what the plan does and warns once", async () => {
    open();
    await settle();
    expect(target.querySelector("h2")?.textContent).toBe(
      "Use your ChatGPT plan",
    );
    expect(text()).toContain(
      "Sign in with your ChatGPT account. Your assistant uses the models your plan includes, and its use counts against your plan's limits.",
    );
    expect(text()).toContain(
      "Your server sends your assistant's text requests to OpenAI under your ChatGPT account. They aren't covered by the zero data retention Virtues AI asks for, and OpenAI's docs don't say how long OpenAI keeps them.",
    );
    expect(text().match(/zero data retention/g)).toHaveLength(1);
    expect(button("Continue with ChatGPT")).not.toBeNull();
  });

  it("signs in through the server, the app and the server again", async () => {
    const onconnected = open();
    await settle();
    button("Continue with ChatGPT")!.click();
    await settle();

    expect(api.startChatGptSignIn).toHaveBeenCalledTimes(1);
    expect(bridge.chatGptSignIn).toHaveBeenCalledWith(
      "https://auth.example.com/authorize?state=s1",
    );
    expect(api.finishChatGptSignIn).toHaveBeenCalledWith({
      code: "c1",
      state: "s1",
      client_id: "app_1",
    });
    expect(text()).toContain("Signed in as nick@example.com.");
    expect(onconnected).toHaveBeenCalledTimes(1);
    expect(button("Sign out")).not.toBeNull();
    expect(button("Continue with ChatGPT")).toBeNull();
  });

  it("leaves the client id out when the callback had none", async () => {
    bridge.chatGptSignIn.mockResolvedValue({
      code: "c1",
      state: "s1",
      clientId: null,
    });
    api.finishChatGptSignIn.mockResolvedValue({
      connected: true,
      email: null,
      plan: null,
    });
    open();
    await settle();
    button("Continue with ChatGPT")!.click();
    await settle();
    expect(api.finishChatGptSignIn).toHaveBeenCalledWith({
      code: "c1",
      state: "s1",
    });
    expect(text()).toContain("Signed in to ChatGPT.");
  });

  it("says to finish in the browser, and a second press starts a fresh attempt", async () => {
    const first = later<{
      code: string;
      state: string;
      clientId: string | null;
    }>();
    const second = later<{
      code: string;
      state: string;
      clientId: string | null;
    }>();
    bridge.chatGptSignIn
      .mockReturnValueOnce(first.promise)
      .mockReturnValueOnce(second.promise);
    api.startChatGptSignIn
      .mockResolvedValueOnce({
        auth_url: "https://auth.example.com/authorize?state=s1",
        state: "s1",
      })
      .mockResolvedValueOnce({
        auth_url: "https://auth.example.com/authorize?state=s2",
        state: "s2",
      });
    const onconnected = open();
    await settle();

    button("Continue with ChatGPT")!.click();
    await settle();
    expect(text()).toContain(
      "Finish signing in on ChatGPT's page in your browser.",
    );
    expect(button("Continue with ChatGPT")?.disabled).toBe(false);

    button("Continue with ChatGPT")!.click();
    await settle();
    // The app stops the first wait when the second begins.
    first.reject("A newer sign-in started, so this one stopped.");
    await settle();
    expect(text()).not.toContain("A newer sign-in started");

    second.resolve({ code: "c2", state: "s2", clientId: null });
    await settle();
    expect(api.finishChatGptSignIn).toHaveBeenCalledTimes(1);
    expect(api.finishChatGptSignIn).toHaveBeenCalledWith({
      code: "c2",
      state: "s2",
    });
    expect(onconnected).toHaveBeenCalledTimes(1);
    expect(text()).toContain("Signed in as nick@example.com.");
  });

  it("shows the app's own sentence and offers the button again", async () => {
    bridge.chatGptSignIn.mockRejectedValue(
      new Error(
        "Signing in took longer than 5 minutes, so it stopped. Try again.",
      ),
    );
    const onconnected = open();
    await settle();
    button("Continue with ChatGPT")!.click();
    await settle();
    expect(target.querySelector('[role="alert"]')?.textContent).toBe(
      "Signing in took longer than 5 minutes, so it stopped. Try again.",
    );
    expect(api.finishChatGptSignIn).not.toHaveBeenCalled();
    expect(onconnected).not.toHaveBeenCalled();
    expect(button("Continue with ChatGPT")?.disabled).toBe(false);
  });

  it("shows the server's refusal when finishing fails", async () => {
    api.finishChatGptSignIn.mockRejectedValue(
      refusal(400, "This sign-in expired or was already used. Start again."),
    );
    open();
    await settle();
    button("Continue with ChatGPT")!.click();
    await settle();
    expect(target.querySelector('[role="alert"]')?.textContent).toBe(
      "This sign-in expired or was already used. Start again.",
    );
  });

  it("maps text that repeats OpenAI's or the system's words, and logs it", async () => {
    api.finishChatGptSignIn.mockRejectedValueOnce(
      refusal(
        400,
        "ChatGPT didn't sign you in. OpenAI said: invalid_request: bad scope",
      ),
    );
    open();
    await settle();
    button("Continue with ChatGPT")!.click();
    await settle();
    const alert = () => target.querySelector('[role="alert"]')?.textContent;
    expect(alert()).toBe(
      "ChatGPT didn't sign you in. Choose Continue with ChatGPT to try again.",
    );
    expect(console.error).toHaveBeenCalledWith(
      "[chatgpt plan]",
      expect.any(ApiError),
    );

    bridge.chatGptSignIn.mockRejectedValueOnce(
      new Error(
        "Your browser could not open ChatGPT's sign-in page: os error 2 (No such file or directory)",
      ),
    );
    button("Continue with ChatGPT")!.click();
    await settle();
    expect(alert()).toBe(
      "Your browser couldn't open ChatGPT's sign-in page. Try again.",
    );
  });

  it("shows its own words for a proxy's page, a dropped connection or an unknown app error", async () => {
    const alert = () => target.querySelector('[role="alert"]')?.textContent;
    api.startChatGptSignIn
      .mockRejectedValueOnce(
        new ApiError(
          502,
          "<html>502 Bad Gateway</html>",
          "<html>502 Bad Gateway</html>",
        ),
      )
      .mockRejectedValueOnce(new TypeError("Failed to fetch"));
    bridge.chatGptSignIn.mockRejectedValueOnce(
      new Error("command chatgpt_sign_in not allowed by ACL"),
    );
    open();
    await settle();
    for (let i = 0; i < 3; i++) {
      button("Continue with ChatGPT")!.click();
      await settle();
      expect(alert()).toBe("Signing in with ChatGPT stopped. Try again.");
    }
    expect(console.error).toHaveBeenCalledTimes(3);
  });

  it("signs out", async () => {
    api.getChatGptPlan.mockResolvedValue(SIGNED_IN);
    open();
    await settle();
    expect(text()).toContain("Signed in as nick@example.com.");
    button("Sign out")!.click();
    await settle();
    expect(api.signOutChatGpt).toHaveBeenCalledTimes(1);
    expect(text()).toContain(
      "Signed out. Your assistant no longer uses your ChatGPT plan.",
    );
    expect(button("Continue with ChatGPT")).not.toBeNull();
  });

  it("shows OpenAI's unconfirmed sign-out in words", async () => {
    api.getChatGptPlan.mockResolvedValue(SIGNED_IN);
    api.signOutChatGpt.mockResolvedValue({
      warning:
        "Your server signed out, but OpenAI didn't confirm it. You can also disconnect Virtues in ChatGPT's settings.",
    });
    open();
    await settle();
    button("Sign out")!.click();
    await settle();
    expect(text()).toContain(
      "Your server signed out, but OpenAI didn't confirm it.",
    );
    expect(text()).not.toContain(
      "Your assistant no longer uses your ChatGPT plan.",
    );
  });

  it("offers to sign in again or sign out when the sign-in ended", async () => {
    api.getChatGptPlan.mockResolvedValue(ENDED);
    open();
    await settle();
    expect(text()).toContain(
      "Your ChatGPT sign-in has ended, so your assistant can't answer with your plan.",
    );
    expect(button("Continue with ChatGPT")).not.toBeNull();
    button("Sign out")!.click();
    await settle();
    expect(api.signOutChatGpt).toHaveBeenCalledTimes(1);
    expect(text()).not.toContain("Your ChatGPT sign-in has ended");
    expect(button("Sign out")).toBeNull();
  });

  it("lets an ended sign-in sign out outside the desktop app", async () => {
    api.getChatGptPlan.mockResolvedValue(ENDED);
    bridge.chatGptSignInSupport.mockResolvedValue("elsewhere");
    open();
    await settle();
    expect(text()).toContain("Sign in from the Virtues app on your Mac.");
    expect(button("Continue with ChatGPT")).toBeNull();
    expect(button("Sign out")).not.toBeNull();
  });

  it("says where to sign in outside the desktop app, with no button", async () => {
    bridge.chatGptSignInSupport.mockResolvedValue("elsewhere");
    open();
    await settle();
    expect(text()).toContain("Sign in from the Virtues app on your Mac.");
    expect(target.querySelector("button")).toBeNull();
  });

  it("asks for an app update in a desktop app without the command", async () => {
    bridge.chatGptSignInSupport.mockResolvedValue("update");
    open();
    await settle();
    expect(text()).toContain("Update the Virtues app to sign in with ChatGPT.");
    expect(target.querySelector("button")).toBeNull();
  });

  it("shows the one-time confirmation after the first sign-in, and Got it records it", async () => {
    api.finishChatGptSignIn.mockResolvedValue({
      connected: true,
      email: "nick@example.com",
      plan: "plus",
      confirmation_due: true,
    });
    open();
    await settle();
    button("Continue with ChatGPT")!.click();
    await settle();
    expect(target.querySelector("h3")?.textContent).toBe(
      "You're using your ChatGPT plan",
    );
    expect(text()).toContain("You can manage its usage in ChatGPT's settings.");

    button("Got it")!.click();
    await settle();
    expect(api.confirmChatGptPlan).toHaveBeenCalledTimes(1);
    expect(target.querySelector("h3")).toBeNull();
    expect(text()).toContain("Signed in as nick@example.com.");
  });

  it("shows the confirmation when the server says it is due, and not otherwise", async () => {
    api.getChatGptPlan.mockResolvedValue({
      ...SIGNED_IN,
      confirmation_due: true,
    });
    open();
    await settle();
    expect(button("Got it")).not.toBeNull();
    if (mounted) unmount(mounted);

    api.getChatGptPlan.mockResolvedValue({
      ...SIGNED_IN,
      confirmation_due: false,
    });
    open();
    await settle();
    expect(button("Got it")).toBeNull();
    expect(target.querySelector("h3")).toBeNull();
  });

  it("shows the server's words when Got it could not be saved", async () => {
    api.getChatGptPlan.mockResolvedValue({
      ...SIGNED_IN,
      confirmation_due: true,
    });
    api.confirmChatGptPlan.mockRejectedValue(
      refusal(
        409,
        "Your server isn't signed in to a ChatGPT plan, so there was nothing to confirm.",
      ),
    );
    open();
    await settle();
    button("Got it")!.click();
    await settle();
    expect(button("Got it")).toBeNull();
    expect(target.querySelector('[role="alert"]')?.textContent).toBe(
      "Your server isn't signed in to a ChatGPT plan, so there was nothing to confirm.",
    );
  });

  it("says Got it could not be saved when the save fails without words", async () => {
    api.getChatGptPlan.mockResolvedValue({
      ...SIGNED_IN,
      confirmation_due: true,
    });
    api.confirmChatGptPlan.mockRejectedValue(new TypeError("Failed to fetch"));
    open();
    await settle();
    button("Got it")!.click();
    await settle();
    expect(target.querySelector('[role="alert"]')?.textContent).toBe(
      "Your server couldn't save that, so this message may show again.",
    );
  });

  it("posts a callback's OAuth error to the server and shows its words", async () => {
    bridge.chatGptSignIn.mockResolvedValue({
      code: "",
      state: "s1",
      clientId: null,
      error: "unauthorized_client",
      errorDescription: "Unknown client",
    });
    api.finishChatGptSignIn.mockRejectedValue(
      refusal(
        400,
        "OpenAI no longer accepts the registration your server saved, so your server removed it. Choose Continue with ChatGPT to register again.",
      ),
    );
    const onconnected = open();
    await settle();
    button("Continue with ChatGPT")!.click();
    await settle();
    expect(api.finishChatGptSignIn).toHaveBeenCalledWith({
      state: "s1",
      error: "unauthorized_client",
      error_description: "Unknown client",
    });
    expect(target.querySelector('[role="alert"]')?.textContent).toContain(
      "register again",
    );
    expect(onconnected).not.toHaveBeenCalled();
    expect(button("Continue with ChatGPT")?.disabled).toBe(false);
  });

  it("says when the server is too old for a ChatGPT plan", async () => {
    api.getChatGptPlan.mockRejectedValue(
      new ApiError(404, "Not Found", "Not Found"),
    );
    open();
    await settle();
    expect(target.querySelector('[role="alert"]')?.textContent).toBe(
      "Your server can't use a ChatGPT plan yet. Update your server, then try again.",
    );
    expect(target.querySelector("button")).toBeNull();
  });
});

describe("ChatGptPlan with a host that draws the button (onbutton)", () => {
  function host(onbutton = vi.fn()) {
    mounted = mount(ChatGptPlan, {
      target,
      props: { onconnected: vi.fn(), onbutton },
    });
    return onbutton;
  }
  const last = (fn: ReturnType<typeof vi.fn>) =>
    fn.mock.calls.at(-1)?.[0] ?? null;

  it("hands over Continue with ChatGPT while signed out in the desktop app, and draws none itself", async () => {
    const onbutton = host();
    await settle();
    expect(last(onbutton)).toMatchObject({
      label: "Continue with ChatGPT",
      disabled: false,
    });
    expect(button("Continue with ChatGPT")).toBeNull();

    last(onbutton).press();
    await settle();
    expect(api.startChatGptSignIn).toHaveBeenCalledTimes(1);
    expect(text()).toContain("Signed in as nick@example.com.");
    // Connected: no button to draw.
    expect(last(onbutton)).toBeNull();
  });

  it("turns the button off while the sign-in starts", async () => {
    const started = later<{ auth_url: string; state: string }>();
    api.startChatGptSignIn.mockReturnValueOnce(started.promise);
    const onbutton = host();
    await settle();
    last(onbutton).press();
    await settle();
    expect(last(onbutton)).toMatchObject({
      label: "Continue with ChatGPT",
      disabled: true,
    });
  });

  it("hands over no button when already signed in", async () => {
    api.getChatGptPlan.mockResolvedValue(SIGNED_IN);
    const onbutton = host();
    await settle();
    expect(last(onbutton)).toBeNull();
    expect(onbutton).not.toHaveBeenCalledWith(
      expect.objectContaining({ label: expect.any(String) }),
    );
  });

  it("hands over no button outside the desktop app", async () => {
    bridge.chatGptSignInSupport.mockResolvedValue("elsewhere");
    const onbutton = host();
    await settle();
    expect(onbutton).not.toHaveBeenCalledWith(
      expect.objectContaining({ label: expect.any(String) }),
    );
    expect(last(onbutton)).toBeNull();
    expect(text()).toContain("Sign in from the Virtues app on your Mac.");
  });

  it("takes the button back on unmount", async () => {
    const onbutton = host();
    await settle();
    expect(last(onbutton)).not.toBeNull();
    unmount(mounted!);
    mounted = null;
    expect(last(onbutton)).toBeNull();
  });
});
