/**
 * Connect your AI: three choices in order, the way on for each one, the
 * emailed sign-in and its poll, your own AI's key, the ChatGPT plan's sign-in
 * mounted when it is chosen with its button among the ways on, and the done
 * state read back from the server.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

const api = vi.hoisted(() => ({
  setupLinkPoll: vi.fn(),
  setupLoginStart: vi.fn(),
  setByoKey: vi.fn(),
}));
vi.mock("$lib/api/client", async (orig) => ({ ...(await orig()), ...api }));
const checkout = vi.hoisted(() => ({ startCheckout: vi.fn() }));
vi.mock("$lib/api/checkout", () => checkout);
const bridge = vi.hoisted(() => ({ openExternal: vi.fn(async () => {}) }));
vi.mock("$lib/tauri/bridge", async (orig) => ({
  ...(await orig()),
  ...bridge,
}));

const gettingStarted = vi.hoisted(() => ({
  loaded: true,
  aiConnected: false,
  step: (() => null) as (
    id: string,
  ) => { via?: string; status?: string; detail?: string } | null,
  refresh: vi.fn(async () => {}),
}));
vi.mock("$lib/stores/gettingStarted.svelte", () => ({ gettingStarted }));
const fakeSetup = vi.hoisted(() => ({ assistantName: "Sol", aiSavedHere: false }));
vi.mock("../setup.svelte", async (orig) => ({
  ...(await orig()),
  setup: fakeSetup,
}));

// The sign-in itself belongs to ChatGptPlan; here it only has to be mounted.
const chatGptPlan = vi.hoisted(() => vi.fn());
vi.mock("$lib/components/ai/ChatGptPlan.svelte", () => ({
  default: chatGptPlan,
}));

const { ApiError } = await import("$lib/api/client");
const { default: StepAi } = await import("./StepAi.svelte");
const { chatgptPlanOffer } = await import("$lib/api/chatgptPlan");

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? "").replace(/\s+/g, " ");
const ways = () => [
  ...target.querySelectorAll<HTMLButtonElement>(".setup-ways button"),
];
const way = (label: string) =>
  ways().find((b) => b.textContent?.trim() === label);
const alert = () =>
  target.querySelector('[role="alert"]')?.textContent?.trim() ?? null;
async function settle() {
  for (let i = 0; i < 5; i++) await tick();
  flushSync();
}
function open() {
  mounted = mount(StepAi, { target, props: { onnext: vi.fn() } });
  flushSync();
}
function choose(value: "sub" | "chatgpt" | "byo") {
  const r = target.querySelector<HTMLInputElement>(`input[value="${value}"]`)!;
  r.checked = true;
  r.dispatchEvent(new Event("change", { bubbles: true }));
  flushSync();
}
function type(input: HTMLInputElement, value: string) {
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}
async function press(label: string) {
  const b = way(label);
  if (!b)
    throw new Error(
      `no way on named ${label}: ${ways().map((w) => w.textContent?.trim())}`,
    );
  b.click();
  await settle();
}
async function submit(id: string) {
  target.querySelector<HTMLFormElement>(`form#${id}`)!.requestSubmit();
  await settle();
}
/** A promise the test settles when it chooses. */
function later<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((res) => (resolve = res));
  return { promise, resolve };
}
/** The choice the page acts on, read from what it shows for it: your own
 *  AI's form, the ChatGPT plan's panel, else the subscription. A test that
 *  ticks a radio on a locked page changes the box, not the page. */
const picked = () =>
  target.querySelector("form#ai-byo")
    ? "byo"
    : target.querySelector(".ai-plan")
      ? "chatgpt"
      : "sub";
/** Your own AI's form, filled in. */
function fillByo() {
  choose("byo");
  const [address, key] = [
    ...target.querySelectorAll<HTMLInputElement>("form#ai-byo input"),
  ];
  type(address, "https://gateway.example.com/v1/chat/completions");
  type(key, "sk-test-0000");
}
/** Into the email form, and a sent link. */
async function mailLink() {
  [...target.querySelectorAll("button")]
    .find((b) => b.textContent?.trim() === "I already have an account")!
    .click();
  flushSync();
  type(
    target.querySelector<HTMLInputElement>("#setup-email")!,
    "nick@example.com",
  );
  api.setupLoginStart.mockResolvedValueOnce({ status: "sent" });
  await submit("ai-signin");
}

beforeEach(() => {
  vi.clearAllMocks();
  gettingStarted.aiConnected = false;
  gettingStarted.step = () => null;
  target = document.createElement("div");
  document.body.appendChild(target);
  vi.spyOn(console, "error").mockImplementation(() => {});
  vi.spyOn(console, "warn").mockImplementation(() => {});
});

afterEach(() => {
  chatgptPlanOffer.shown = false;
  if (mounted) unmount(mounted);
  mounted = null;
  target.remove();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("Connect your AI", () => {
  it("offers a subscription and your own AI while the ChatGPT plan is hidden", () => {
    open();
    const radios = [
      ...target.querySelectorAll<HTMLInputElement>('input[type="radio"]'),
    ];
    expect(radios.map((r) => r.value)).toEqual(["sub", "byo"]);
    expect(text()).not.toContain("ChatGPT");
  });

  it("offers a subscription, a ChatGPT plan and your own AI, in that order", () => {
    chatgptPlanOffer.shown = true;
    open();

    expect(target.querySelector("h1")?.textContent).toBe("How should Sol think?");
    // One line under the title says what the choice is for.
    expect(target.querySelector(".setup-lead")?.textContent).toBe("Sol writes your days and answers you. Pick the AI it runs on.");
    const radios = [
      ...target.querySelectorAll<HTMLInputElement>('input[type="radio"]'),
    ];
    expect(radios.map((r) => r.value)).toEqual(["sub", "chatgpt", "byo"]);
    expect(radios[0].checked).toBe(true);
    const labels = radios.map(
      (r) => r.closest("label")?.textContent?.trim() ?? "",
    );
    expect(labels[0]).toMatch(/^A Virtues subscription/);
    expect(labels[1]).toMatch(/^Your ChatGPT plan/);
    expect(labels[2]).toMatch(/^Your own AI/);
    expect(chatGptPlan).not.toHaveBeenCalled();
  });

  it("says each choice in one line, and what the picked one includes beside them", () => {
    chatgptPlanOffer.shown = true;
    open();
    expect(text()).toContain("$30 a month.");
    expect(text()).not.toContain("$20");
    expect(text()).toContain("Includes AI on models we tune and test, or any model you choose.");
    expect(text()).not.toContain("Web search, bank data and Outlook need a subscription.");
    expect(text()).not.toMatch(/retention|training|providers that agree|How was my day/);
  });
});

describe("A subscription", () => {
  it("opens checkout from Continue to checkout, and waits for it", async () => {
    checkout.startCheckout.mockResolvedValueOnce({
      kind: "opened",
      url: "https://checkout.example.com/s",
    });
    open();
    expect(ways().map((b) => b.textContent?.trim())).toEqual([
      "Continue to checkout",
    ]);

    await press("Continue to checkout");
    expect(checkout.startCheckout).toHaveBeenCalledTimes(1);
    expect(bridge.openExternal).toHaveBeenCalledWith(
      "https://checkout.example.com/s",
    );
    expect(text()).toContain("Finish in the window that opened.");
    expect(ways().map((b) => b.textContent?.trim())).toEqual([
      "Open checkout again",
      "Back",
    ]);
  });

  it("says what happened when checkout will not open, without the server text", async () => {
    checkout.startCheckout.mockResolvedValueOnce({
      kind: "error",
      message: "stripe: 502 upstream",
    });
    open();

    await press("Continue to checkout");
    expect(alert()).toBe("Virtues couldn't open checkout. Try again in a minute.");

    checkout.startCheckout.mockResolvedValueOnce({
      kind: "error",
      message: "Couldn't reach the Virtues billing service.",
      code: "atlas_unreachable",
    });
    await press("Continue to checkout");
    expect(alert()).toBe(
      "Virtues couldn't open checkout. Check your server's internet connection and try again.",
    );
  });

  it("says the server couldn't check the account, in the server's words, and offers no second sign-in", () => {
    gettingStarted.step = (id) =>
      id === "connect_ai"
        ? {
            via: "unchecked",
            status: "open",
            detail: "Your server couldn't check your subscription with Virtues.",
          }
        : null;
    open();

    expect(target.querySelector("h1")?.textContent).toBe("How should Sol think?");
    expect(text()).toContain("Your server couldn't check your subscription with Virtues.");
    expect(text()).not.toContain("I already have an account");
  });

  it("says a finished sign-in that didn't link the server needs a new link", async () => {
    vi.useFakeTimers();
    open();
    await mailLink();

    api.setupLinkPoll.mockResolvedValueOnce({ status: "ready" });
    checkout.startCheckout.mockResolvedValueOnce({ kind: "needs_signin" });
    await vi.advanceTimersByTimeAsync(3000);
    await settle();
    expect(alert()).toBe(
      "Your sign-in finished, but your server didn't get linked to the account. Ask for a new link and open it again.",
    );
    expect(alert()).not.toMatch(/internet connection/);
    expect(target.querySelector("#setup-email")).not.toBeNull();
  });

  it("stops checking the link after repeated failures, and says why", async () => {
    vi.useFakeTimers();
    open();
    await mailLink();

    api.setupLinkPoll.mockRejectedValue(new ApiError(502, "poll_failed"));
    await vi.advanceTimersByTimeAsync(4 * 3000);
    await settle();
    expect(alert()).toBeNull();
    await vi.advanceTimersByTimeAsync(3000);
    await settle();
    expect(alert()).toBe(
      "Your server couldn't reach Virtues to check the sign-in link. Check your server's internet connection, then ask for a new link.",
    );
    expect(target.querySelector("#setup-email")).not.toBeNull();
    api.setupLinkPoll.mockClear();
    await vi.advanceTimersByTimeAsync(9000);
    expect(api.setupLinkPoll).not.toHaveBeenCalled();
  });

  it("asks for an email first when the server has no account, and Back leaves the form", async () => {
    checkout.startCheckout.mockResolvedValueOnce({ kind: "needs_signin" });
    open();

    await press("Continue to checkout");
    expect(target.querySelector("#setup-email")).not.toBeNull();
    expect(text()).toContain("First, your email.");
    expect(ways().map((b) => b.textContent?.trim())).toEqual([
      "Back",
      "Email me a link",
    ]);

    await press("Back");
    expect(target.querySelector("#setup-email")).toBeNull();
    expect(ways().map((b) => b.textContent?.trim())).toEqual([
      "Continue to checkout",
    ]);
  });

  it("mails a sign-in link, then opens checkout once the link is ready", async () => {
    vi.useFakeTimers();
    open();
    await mailLink();

    expect(api.setupLoginStart).toHaveBeenCalledWith("nick@example.com");
    expect(text()).toContain(
      "A sign-in link is on its way to nick@example.com. Open it and confirm on the page it opens, and this page picks up on its own.",
    );
    expect(text()).not.toMatch(/\bbox\b/);
    expect(ways().map((b) => b.textContent?.trim())).toEqual(["Back"]);

    api.setupLinkPoll
      .mockResolvedValueOnce({ status: "pending" })
      .mockResolvedValueOnce({ status: "ready" });
    checkout.startCheckout.mockResolvedValueOnce({
      kind: "opened",
      url: "https://checkout.example.com/s",
    });
    await vi.advanceTimersByTimeAsync(3000);
    expect(checkout.startCheckout).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(3000);
    await settle();
    expect(checkout.startCheckout).toHaveBeenCalledTimes(1);
    // The attach page already shows a checkout link, so this one waits for a click.
    expect(bridge.openExternal).not.toHaveBeenCalled();
    expect(text()).toContain("Finish in the window that opened.");
  });

  it("says a link expired and goes back to the choices", async () => {
    vi.useFakeTimers();
    open();
    await mailLink();

    api.setupLinkPoll.mockResolvedValueOnce({ status: "expired" });
    await vi.advanceTimersByTimeAsync(3000);
    await settle();
    expect(alert()).toBe(
      "That sign-in link expired. Ask for a new one to go on.",
    );
    expect(ways().map((b) => b.textContent?.trim())).toEqual([
      "Continue to checkout",
    ]);
  });

  it("says what happened when the link was not sent", async () => {
    open();
    [...target.querySelectorAll("button")]
      .find((b) => b.textContent?.trim() === "I already have an account")!
      .click();
    flushSync();
    type(
      target.querySelector<HTMLInputElement>("#setup-email")!,
      "nick@example.com",
    );

    api.setupLoginStart.mockResolvedValueOnce({ status: "refused" });
    await submit("ai-signin");
    expect(alert()).toBe(
      "Virtues couldn't send a link to that email. Check the address and try again.",
    );

    api.setupLoginStart.mockRejectedValueOnce(
      new ApiError(502, "atlas_unreachable"),
    );
    await submit("ai-signin");
    expect(alert()).toBe(
      "Your server couldn't reach Virtues to send the link. Check your server's internet connection, then try again.",
    );

    api.setupLoginStart.mockRejectedValueOnce(new ApiError(400, "invalid_email"));
    await submit("ai-signin");
    expect(alert()).toBe(
      "That isn't an email address Virtues can send to. Check it and try again.",
    );

    api.setupLoginStart.mockRejectedValueOnce(new ApiError(502, "login_failed"));
    await submit("ai-signin");
    expect(alert()).toBe(
      "Virtues couldn't send a link to that email. Wait a minute, then try again.",
    );

    api.setupLoginStart.mockRejectedValueOnce(new TypeError("Failed to fetch"));
    await submit("ai-signin");
    expect(alert()).toBe(
      "This page couldn't reach your server. Check that it's on, then try again.",
    );
  });

  it("keeps the choice while checkout is starting, and a double press opens it once", async () => {
    const pending = later<{ kind: "opened"; url: string }>();
    checkout.startCheckout.mockReturnValueOnce(pending.promise);
    open();

    const go = way("Continue to checkout")!;
    go.click();
    go.click();
    flushSync();
    expect(checkout.startCheckout).toHaveBeenCalledTimes(1);
    expect(way("Continue to checkout")?.disabled).toBe(true);
    expect(
      target.querySelector<HTMLFieldSetElement>("fieldset")?.disabled,
    ).toBe(true);

    choose("byo");
    expect(picked()).toBe("sub");
    expect(target.querySelector("form#ai-byo")).toBeNull();

    pending.resolve({ kind: "opened", url: "https://checkout.example.com/s" });
    await settle();
    expect(bridge.openExternal).toHaveBeenCalledTimes(1);
    expect(picked()).toBe("sub");
    expect(text()).toContain("Finish in the window that opened.");
  });

  it("keeps the choice while the sign-in email is sending", async () => {
    const pending = later<{ status: string }>();
    open();
    [...target.querySelectorAll("button")]
      .find((b) => b.textContent?.trim() === "I already have an account")!
      .click();
    flushSync();
    type(
      target.querySelector<HTMLInputElement>("#setup-email")!,
      "nick@example.com",
    );
    api.setupLoginStart.mockReturnValueOnce(pending.promise);
    await submit("ai-signin");
    expect(
      target.querySelector<HTMLFieldSetElement>("fieldset")?.disabled,
    ).toBe(true);

    choose("byo");
    expect(picked()).toBe("sub");

    pending.resolve({ status: "sent" });
    await settle();
    expect(picked()).toBe("sub");
    expect(target.querySelector("form#ai-byo")).toBeNull();
    expect(text()).toContain(
      "A sign-in link is on its way to nick@example.com.",
    );
  });

  it("stops waiting for a link when another choice is picked", async () => {
    vi.useFakeTimers();
    open();
    await mailLink();

    choose("byo");
    await vi.advanceTimersByTimeAsync(9000);
    expect(api.setupLinkPoll).not.toHaveBeenCalled();
  });
});

describe("Your ChatGPT plan", () => {
  beforeEach(() => {
    chatgptPlanOffer.shown = true;
  });
  it("mounts the sign-in when chosen, puts its button with the ways on, and reads the server again once it connects", () => {
    open();
    choose("chatgpt");

    expect(chatGptPlan).toHaveBeenCalledTimes(1);
    expect(text()).not.toContain("Continue to checkout");
    const props = chatGptPlan.mock.calls[0][1] as {
      onconnected?: () => void;
      onbutton?: (
        b: { label: string; disabled: boolean; press: () => void } | null,
      ) => void;
    };

    const press = vi.fn();
    props.onbutton?.({
      label: "Continue with ChatGPT",
      disabled: false,
      press,
    });
    flushSync();
    const button = way("Continue with ChatGPT")!;
    expect(button.disabled).toBe(false);
    button.click();
    expect(press).toHaveBeenCalledTimes(1);

    props.onbutton?.({ label: "Continue with ChatGPT", disabled: true, press });
    flushSync();
    expect(way("Continue with ChatGPT")?.disabled).toBe(true);

    // The step reads the server once as it opens; this is the second read.
    gettingStarted.refresh.mockClear();
    props.onconnected?.();
    expect(gettingStarted.refresh).toHaveBeenCalledTimes(1);
  });
});

describe("Your own AI", () => {
  it("says what needs a subscription and what needs only an account", () => {
    open();
    choose("byo");
    expect(text()).toContain("Web search, bank data and Outlook need a subscription.");
    expect(text()).toContain("Google, Notion, Strava and X need only a Virtues account, which you can add in Settings.");
  });

  it("turns Connect my AI on once there is an address and a key, and sends the chat model", async () => {
    api.setByoKey.mockResolvedValueOnce({ ok: true });
    open();
    choose("byo");

    const connect = target.querySelector<HTMLButtonElement>(
      '.setup-ways button[type="submit"]',
    )!;
    expect(connect.textContent?.trim()).toBe("Connect my AI");
    expect(connect.getAttribute("form")).toBe("ai-byo");
    expect(connect.disabled).toBe(true);

    const [address, key] = [
      ...target.querySelectorAll<HTMLInputElement>("form#ai-byo input"),
    ];
    type(address, "https://gateway.example.com/v1/chat/completions");
    expect(connect.disabled).toBe(true);
    type(key, "sk-test-0000");
    expect(connect.disabled).toBe(false);

    [...target.querySelectorAll("button")]
      .find((b) => b.textContent?.trim() === "More options")!
      .click();
    flushSync();
    type(
      target.querySelectorAll<HTMLInputElement>("form#ai-byo input")[2],
      " my-model ",
    );

    await submit("ai-byo");
    expect(api.setByoKey).toHaveBeenCalledWith({
      endpoint_url: "https://gateway.example.com/v1/chat/completions",
      api_key: "sk-test-0000",
      models: { chat: "my-model" },
    });
  });

  it("shows the step done once the server takes the key, even before the next read says so", async () => {
    api.setByoKey.mockResolvedValueOnce({ ok: true });
    open();
    choose("byo");
    const [address, key] = [
      ...target.querySelectorAll<HTMLInputElement>("form#ai-byo input"),
    ];
    type(address, "https://gateway.example.com/v1/chat/completions");
    type(key, "sk-test-0000");

    await submit("ai-byo");
    expect(api.setByoKey).toHaveBeenCalledWith(
      expect.objectContaining({ models: {} }),
    );
    expect(target.querySelector("h1")?.textContent).toBe(
      "Your server is using your own AI",
    );
    expect(ways().map((b) => b.textContent?.trim())).toEqual(["Continue"]);
  });

  it("reads the server again on Continue until it says the key is saved, then goes on", async () => {
    vi.useFakeTimers();
    api.setByoKey.mockResolvedValueOnce({ ok: true });
    const onnext = vi.fn();
    mounted = mount(StepAi, { target, props: { onnext } });
    flushSync();
    fillByo();
    await submit("ai-byo");

    let reads = 0;
    gettingStarted.refresh.mockImplementation(async () => {
      reads += 1;
      if (reads === 2)
        gettingStarted.step = (id) =>
          id === "connect_ai" ? { via: "byo", status: "done" } : null;
    });
    way("Continue")!.click();
    await settle();
    expect(onnext).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1000);
    await settle();
    expect(reads).toBe(2);
    expect(onnext).toHaveBeenCalledTimes(1);
  });

  it("says so when the server never confirms the key, and stays", async () => {
    vi.useFakeTimers();
    api.setByoKey.mockResolvedValueOnce({ ok: true });
    const onnext = vi.fn();
    mounted = mount(StepAi, { target, props: { onnext } });
    flushSync();
    fillByo();
    await submit("ai-byo");

    gettingStarted.refresh.mockClear();
    way("Continue")!.click();
    await vi.advanceTimersByTimeAsync(5000);
    await settle();
    expect(gettingStarted.refresh).toHaveBeenCalledTimes(5);
    expect(onnext).not.toHaveBeenCalled();
    expect(text()).toContain(
      "Your server saved the key but hasn't confirmed it yet. Wait a moment, then choose Continue again.",
    );
  });

  it("says when the address refused the test call, naming the model sent", async () => {
    api.setByoKey.mockResolvedValueOnce({ ok: true, warning: "answered 400" });
    open();
    fillByo();
    await submit("ai-byo");
    expect(text()).toContain(
      "Your server saved the key, but the address refused a test call with Virtues' model name.",
    );
  });

  it("maps the server's refusal of the key to this page's words, and keeps the form", async () => {
    open();
    choose("byo");
    const [address, key] = [
      ...target.querySelectorAll<HTMLInputElement>("form#ai-byo input"),
    ];
    type(address, "https://gateway.example.com/v1/chat/completions");
    type(key, "sk-test-0000");

    api.setByoKey.mockRejectedValueOnce(
      new ApiError(
        400,
        "gateway.example.com answered, but wouldn't take that key. Nothing was saved.",
      ),
    );
    await submit("ai-byo");
    expect(alert()).toBe(
      "That address answered, but it wouldn't take the key. Check the key and try again.",
    );
    expect(target.querySelector("form#ai-byo")).not.toBeNull();
    expect(way("Connect my AI")?.disabled).toBe(false);

    api.setByoKey.mockRejectedValueOnce(new TypeError("Failed to fetch"));
    await submit("ai-byo");
    expect(alert()).toBe(
      "Your server couldn't save your AI. Check your connection and try again.",
    );
  });

  it("tells a refused model apart from a refused key, and shows the model field", async () => {
    open();
    choose("byo");
    const [address, key] = [
      ...target.querySelectorAll<HTMLInputElement>("form#ai-byo input"),
    ];
    type(address, "https://gateway.example.com/v1/chat/completions");
    type(key, "sk-test-0000");

    api.setByoKey.mockRejectedValueOnce(
      new ApiError(
        400,
        "gateway.example.com refused the model example/model-x for this key. Enter a model your account can use, then try again. Nothing was saved. gateway.example.com said: Model not available on this plan.",
      ),
    );
    await submit("ai-byo");
    expect(alert()).toBe(
      "That address refused Virtues' default model for this account, so your key may be fine. Enter a model your account can use under Chat model, then try again. Your provider said: \"Model not available on this plan.\"",
    );
    expect(alert()).not.toContain("Check the key");
    expect(text()).toContain("Chat model");

    api.setByoKey.mockRejectedValueOnce(
      new ApiError(
        400,
        "gateway.example.com refused a test call for the model m with error 403. Either the key or the model isn't allowed for this account. Nothing was saved.",
      ),
    );
    await submit("ai-byo");
    expect(alert()).toBe(
      "That address refused a test call with Virtues' default model. Either the key or the model isn't allowed for this account. Check the key, or enter a model your account can use under Chat model.",
    );
  });
});

describe("Done", () => {
  it.each([
    ["byo", "Your server is using your own AI"],
    ["subscription", "You've set up your subscription"],
    ["chatgpt_plan", "Your server is using your ChatGPT plan"],
    [undefined, "Your AI is connected"],
  ])("titles a connection made by %s, and offers the way on", (via, title) => {
    gettingStarted.aiConnected = true;
    gettingStarted.step = (id) => (id === "connect_ai" ? { via } : null);
    const onnext = vi.fn();
    mounted = mount(StepAi, { target, props: { onnext } });
    flushSync();

    expect(target.querySelector("h1")?.textContent).toBe(title);
    expect(text()).toContain("Sol can answer now.");
    expect(target.querySelector('input[type="radio"]')).toBeNull();
    way("Continue")?.click();
    expect(onnext).toHaveBeenCalledTimes(1);
  });
});
