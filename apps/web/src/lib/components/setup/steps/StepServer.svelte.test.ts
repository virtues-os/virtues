/**
 * The Server step. Where Virtues runs, before the search for a server: a card
 * per answer, a separate server and, on a Mac, this Mac for now (an iPhone
 * cannot be the server: with none it gets a page that sends it to a computer),
 * and under them a band for a server you already have. Its "Find my server" goes on to the scan or the search, and Back
 * returns. On a device that is already paired, the same page says so
 * and goes on with Continue. Then the search, the address and code, pairing,
 * and the install on this Mac, including one already running when the step
 * opens.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

const platform = vi.hoisted(() => ({ isIOS: false, isIPad: false, isMacOS: true, isPhoneBrowser: false }));
vi.mock('$lib/utils/platform', () => ({
	get isIOS() {
		return platform.isIOS;
	},
	get isIPad() {
		return platform.isIPad;
	},
	get isMacOS() {
		return platform.isMacOS;
	},
	get isPhoneBrowser() {
		return platform.isPhoneBrowser;
	},
}));

const prePair = vi.hoisted(() => ({
	canJoinExisting: false,
	pairedAt: null as string | null,
	serversOnNetwork: vi.fn(async (): Promise<{ name: string; origin: string; claimed: boolean | null }[]> => []),
	pairByAddress: vi.fn(async (..._args: unknown[]): Promise<{ fingerprint: string | null } | undefined> => undefined),
	forget: vi.fn(async () => {}),
	joinExisting: vi.fn(),
}));
vi.mock('../prepair.svelte', () => ({ prePair }));

const bridge = vi.hoisted(() => ({
	openExternal: vi.fn(async () => {}),
	serverInstallSupport: vi.fn(async (): Promise<'ready' | 'update' | 'elsewhere'> => 'elsewhere'),
	serverInstallTakesChannel: vi.fn(async (): Promise<boolean> => false),
	startServerInstall: vi.fn(async (_channel?: 'stable' | 'prerelease'): Promise<void> => {}),
	serverInstallStatus: vi.fn(),
}));
const idle = { state: 'idle', phases: [], pair: null, error: null };
vi.mock('$lib/tauri/bridge', () => bridge);

const { default: StepServer } = await import('./StepServer.svelte');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? '').replace(/\s+/g, ' ');
const button = (name: string) =>
	[...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === name) as HTMLButtonElement | undefined;
/** The card for an answer: `mini` or `here`. */
const radio = (value: string) =>
	target.querySelector<HTMLInputElement>(`input[type="radio"][name="server"][value="${value}"]`);
const picked = (value: string) => radio(value)?.checked === true;
/** A server on "Which server is yours?", by its address. */
const found = (origin: string) => target.querySelector<HTMLInputElement>(`input[type="radio"][name="found"][value="${origin}"]`);
const h1 = () => target.querySelector('h1')?.textContent;
/** From where Virtues runs: Continue to the install line, then Find my server. */
function findMyServerFromWhere() {
	button('Continue')!.click();
	flushSync();
	button('Find my server')!.click();
}
/** The install section under way. */
const current = () => target.querySelector('[aria-current="step"]')?.textContent?.trim();
const fields = () => [...target.querySelectorAll<HTMLInputElement>('form input')];
/** Type into a field the way a person does: its value, then the input event. */
function type(el: HTMLInputElement, value: string) {
	el.value = value;
	el.dispatchEvent(new Event('input', { bubbles: true }));
	flushSync();
}
function submit() {
	target.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
	flushSync();
}

beforeEach(() => {
	vi.clearAllMocks();
	platform.isIOS = false;
	platform.isIPad = false;
	platform.isMacOS = true;
	platform.isPhoneBrowser = false;
	prePair.canJoinExisting = false;
	prePair.pairedAt = null;
	bridge.serverInstallSupport.mockResolvedValue('elsewhere');
	bridge.serverInstallTakesChannel.mockResolvedValue(false);
	bridge.serverInstallStatus.mockReset().mockResolvedValue(idle);
	bridge.startServerInstall.mockReset().mockResolvedValue(undefined);
	prePair.serversOnNetwork.mockReset().mockResolvedValue([]);
	prePair.pairByAddress.mockReset().mockResolvedValue(undefined);
	prePair.forget.mockReset().mockResolvedValue(undefined);
	localStorage.clear();
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

describe('Where Virtues runs', () => {
	it('offers a mini computer on a Mac, and searches only once asked', async () => {
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		flushSync();

		expect(target.querySelector('h1')?.textContent).toBe('Where should Virtues run?');
		expect(target.querySelector('.setup-lead')?.textContent).toBe('Pick the computer your server lives on. You can move it later.');
		expect(text()).toContain('A separate server');
		expect(text()).toContain('Recommended');
		expect(radio('have')).toBeNull();
		expect(text()).toContain('Need one? See recommended servers');
		expect(text()).toContain('This Mac, for now');
		expect(text()).toContain('The quickest start. Move it to a mini computer anytime.');
		expect(text()).not.toContain('Not for lasting use');
		expect(radio('here')).not.toBeNull();
		expect(text()).not.toMatch(/Mac mini/i);
		expect(picked('mini')).toBe(true);
		// The page asks only where Virtues runs: the install line and the way
		// to find a server are on the next page.
		expect(text()).not.toContain('curl');
		expect(button('Find my server')).toBeUndefined();
		expect(prePair.serversOnNetwork).not.toHaveBeenCalled();

		button('Continue')!.click();
		flushSync();
		expect(target.querySelector('h1')?.textContent).toBe('Install Virtues on your server');
		expect(target.querySelector('.setup-lead')?.textContent).toBe(
			'This puts Virtues on your mini computer, which stays on and keeps writing your days.',
		);
		expect(text()).toContain('curl -sSL https://virtues.com/sh | sudo sh');
		expect([...target.querySelectorAll('.server-steps li')].map((li) => li.textContent?.replace(/\s+/g, ' ').trim())).toEqual([
			"1 On your mini computer, open a terminal window. On a Mac, that's the Terminal app.",
			'2 Copy the line here, paste it there and press Return. When it asks, type the password you log in with.',
			'3 Leave it running. When it finishes, it shows a code. Choose Find my server and enter it.',
		]);
		expect(text()).not.toMatch(/Mac mini/i);
		expect(text()).toContain('No mini computer yet?');
		expect(target.querySelector('.setup-next')).toBeNull();
		expect(prePair.serversOnNetwork).not.toHaveBeenCalled();

		button('Back')!.click();
		flushSync();
		expect(target.querySelector('h1')?.textContent).toBe('Where should Virtues run?');

		// No mini computer yet: back to Where with this Mac picked, and
		// nothing installs until its own button.
		button('Continue')!.click();
		flushSync();
		button('Start on this Mac instead')!.click();
		flushSync();
		expect(target.querySelector('h1')?.textContent).toBe('Where should Virtues run?');
		expect(picked('here')).toBe(true);
		expect(button('Install on this Mac')).toBeDefined();
		radio('mini')!.click();
		flushSync();

		findMyServerFromWhere();
		await vi.waitFor(() => expect(prePair.serversOnNetwork).toHaveBeenCalled());
		flushSync();
		expect(target.querySelector('h1')?.textContent).toBe('Find your server');

		button('Back')!.click();
		flushSync();
		expect(target.querySelector('h1')?.textContent).toBe('Where should Virtues run?');
	});

	it('shows what This Mac will do until the mini computer is chosen again', () => {
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		flushSync();
		expect(button('Install on this Mac')).toBeUndefined();

		radio('here')!.click();
		flushSync();
		expect(picked('here')).toBe(true);
		expect(text()).toContain("While this Mac sleeps, your days aren't written and your phone can't reach your server.");
		// Outside the Mac app the install cannot run, and nothing says it is coming.
		expect(button('Install on this Mac')?.disabled).toBe(true);
		expect(text()).not.toContain("isn't available yet");
		expect(button('Continue')).toBeUndefined();

		radio('mini')!.click();
		flushSync();
		expect(button('Install on this Mac')).toBeUndefined();
		expect(text()).toContain('It stays on, so your days get written and your phone can reach your server at any hour.');
		expect(button('Continue')).toBeDefined();
	});

	it('never calls either computer more private', () => {
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		flushSync();
		for (const id of ['mini', 'here']) {
			radio(id)!.click();
			flushSync();
			expect(text()).not.toMatch(/private/i);
		}
	});

	it('tells a Mac that a paired iPhone can make it a code', async () => {
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		flushSync();
		findMyServerFromWhere();
		await vi.waitFor(() => expect(prePair.serversOnNetwork).toHaveBeenCalled());
		flushSync();
		button('Enter address and code')!.click();
		flushSync();
		expect(text()).toContain('If your iPhone already uses your server, it can make a code for you.');
		expect(text()).toContain('open Devices and choose Add a device.');
	});

	it('finds a server set up before from the separate server card, and not from This Mac', async () => {
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		flushSync();
		radio('here')!.click();
		flushSync();
		expect(button('Continue')).toBeUndefined();
		radio('mini')!.click();
		flushSync();
		expect(text()).not.toContain('scan');
		findMyServerFromWhere();
		await vi.waitFor(() => expect(prePair.serversOnNetwork).toHaveBeenCalled());
	});

	it('opens an iPhone on the scan, and with no server sends it to a computer', async () => {
		platform.isIOS = true;
		platform.isMacOS = false;
		prePair.canJoinExisting = true;
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		flushSync();

		// A phone is nearly always joining a server that exists.
		expect(target.querySelector('h1')?.textContent).toBe("Scan your server's code");
		expect(prePair.serversOnNetwork).not.toHaveBeenCalled();
		button("I don't have a server yet")!.click();
		flushSync();

		// A phone can never be the server, so it is shown no install.
		expect(h1()).toBe('Virtues starts on a computer');
		expect(text()).not.toContain('Where should Virtues run?');
		expect(text()).not.toContain('curl');
		expect(radio('mini')).toBeNull();
		expect(radio('here')).toBeNull();
		expect(text()).toContain('When it reaches Add your phone, scan the code it shows.');
		expect(button('Send the link')).toBeDefined();
		// It looks for the server the computer is about to install.
		await vi.waitFor(() => expect(prePair.serversOnNetwork).toHaveBeenCalled());
		expect(text()).toContain('Looking for your server on this network');

		button('I have a server')!.click();
		flushSync();
		expect(h1()).toBe("Scan your server's code");
	});

	it("sends the downloads page to a computer through the phone's share sheet", async () => {
		platform.isIOS = true;
		platform.isMacOS = false;
		prePair.canJoinExisting = true;
		const share = vi.fn(async (_data: ShareData) => {});
		Object.defineProperty(navigator, 'share', { value: share, configurable: true });
		try {
			mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
			flushSync();
			button("I don't have a server yet")!.click();
			flushSync();
			button('Send the link')!.click();
			await vi.waitFor(() => expect(share).toHaveBeenCalledOnce());
			expect(share.mock.calls[0][0].url).toBe('https://virtues.com/downloads');
		} finally {
			delete (navigator as { share?: unknown }).share;
		}
	});

	it('offers to connect once the server the computer installed is on the network', async () => {
		platform.isIOS = true;
		platform.isMacOS = false;
		prePair.canJoinExisting = true;
		prePair.serversOnNetwork.mockResolvedValue([
			{ name: 'virtues-mini', origin: 'http://192.0.2.20:8000', claimed: false },
		]);
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		flushSync();
		button("I don't have a server yet")!.click();
		flushSync();
		await vi.waitFor(() => expect(button('Connect')).toBeDefined());
		expect(text()).toContain('is on this network.');
		expect(button('Send the link')).toBeUndefined();

		button('Connect')!.click();
		await vi.waitFor(() => expect(h1()).toBe('Enter your code'));
	});

	it("never offers a phone's browser to be the server", () => {
		platform.isMacOS = false;
		platform.isPhoneBrowser = true;
		mounted = mount(StepServer, { target, props: { paired: true, onpaired: vi.fn() } });
		flushSync();

		expect(text()).not.toContain('for now');
		expect(radio('here')).toBeNull();
		expect(text()).toContain('This device is paired with your server.');
	});
});

describe('Where Virtues runs, on a paired device', () => {
	it('opens on the same page, says the device is paired, and goes on with Continue', () => {
		const oncontinue = vi.fn();
		mounted = mount(StepServer, { target, props: { paired: true, oncontinue, onpaired: vi.fn() } });
		flushSync();

		expect(target.querySelector('h1')?.textContent).toBe('Where should Virtues run?');
		expect(text()).toContain('This Mac is paired with your server.');
		expect(button('Find my server')).toBeUndefined();

		// Continue stays whichever choice is open.
		radio('here')!.click();
		flushSync();
		expect(button('Install on this Mac')).toBeUndefined();
		button('Continue')!.click();
		expect(oncontinue).toHaveBeenCalledOnce();
		expect(prePair.serversOnNetwork).not.toHaveBeenCalled();
	});

	it('names the address this device paired with, when it knows it', () => {
		prePair.pairedAt = '192.168.1.20:8000';
		mounted = mount(StepServer, { target, props: { paired: true, oncontinue: vi.fn(), onpaired: vi.fn() } });
		flushSync();

		expect(text()).toContain('This Mac is paired with your server at 192.168.1.20:8000.');
	});

	it('names no loopback address after an install on this Mac', () => {
		prePair.pairedAt = '127.0.0.1:8000';
		mounted = mount(StepServer, { target, props: { paired: true, oncontinue: vi.fn(), onpaired: vi.fn() } });
		flushSync();

		expect(text()).toContain('This Mac is paired with your server.');
		expect(text()).not.toContain('127.0.0.1');
	});

	it('follows no install, even one still running', async () => {
		bridge.serverInstallStatus.mockResolvedValue({ state: 'running', phases: ['Installing the server'], pair: null, error: null });
		const onpairing = vi.fn();
		mounted = mount(StepServer, { target, props: { paired: true, oncontinue: vi.fn(), onpaired: vi.fn(), onpairing } });
		await vi.waitFor(() => expect(bridge.serverInstallSupport).toHaveBeenCalled());
		await Promise.resolve();
		flushSync();

		expect(h1()).toBe('Where should Virtues run?');
		expect(bridge.serverInstallStatus).not.toHaveBeenCalled();
		expect(onpairing).not.toHaveBeenCalled();
	});

	it('gives an iPhone Continue in place of Find my server', () => {
		platform.isIOS = true;
		platform.isMacOS = false;
		const oncontinue = vi.fn();
		mounted = mount(StepServer, { target, props: { paired: true, oncontinue, onpaired: vi.fn() } });
		flushSync();

		expect(text()).toContain('This iPhone is paired with your server.');
		expect(button('Find my server')).toBeUndefined();
		button('Continue')!.click();
		expect(oncontinue).toHaveBeenCalledOnce();
	});
});

describe('Install on this Mac', () => {
	const status = (over: Record<string, unknown> = {}) => ({ state: 'running', phases: [], pair: null, error: null, ...over });

	async function chooseHere() {
		bridge.serverInstallSupport.mockResolvedValue('ready');
		const onpaired = vi.fn();
		mounted = mount(StepServer, { target, props: { onpaired } });
		await vi.advanceTimersByTimeAsync(0);
		radio('here')!.click();
		flushSync();
		return onpaired;
	}

	beforeEach(() => {
		vi.useFakeTimers();
	});
	afterEach(() => {
		vi.useRealTimers();
	});

	it('installs from the Mac app, lists the sections, then pairs with the server it installed', async () => {
		const onpaired = await chooseHere();
		bridge.serverInstallStatus
			.mockResolvedValueOnce(status({ phases: ['Checking this Mac'] }))
			.mockResolvedValueOnce(status({ phases: ['Checking this Mac', 'Installing'] }))
			.mockResolvedValue(
				status({ state: 'done', phases: ['Checking this Mac', 'Installing', 'Verifying'], pair: { code: '123456', addresses: [], expires_at: null } }),
			);
		button('Install on this Mac')!.click();
		await vi.advanceTimersByTimeAsync(0);
		expect(bridge.startServerInstall).toHaveBeenCalledOnce();
		expect(target.querySelector('h1')?.textContent).toBe('Installing Virtues on this Mac');
		expect(text()).toContain('macOS asks for your password once, and the install takes a few minutes.');
		expect(text()).toContain('Keep this Mac awake until it finishes.');
		// Every section is listed from the start, the first one under way.
		expect(text()).toContain('Checking that the server runs');
		expect(text()).toContain('Pairing this Mac with it');
		expect(current()).toBe('Checking this Mac');
		expect(text()).toContain('Look at our recommended servers');
		expect(text()).toContain('See recommended servers');

		await vi.advanceTimersByTimeAsync(1000);
		// A section the list doesn't know is shown after the known ones.
		expect(current()).toBe('Installing');

		await vi.advanceTimersByTimeAsync(1000);
		expect(prePair.pairByAddress).toHaveBeenCalledWith('http://127.0.0.1:8000', '123456', undefined);
		await vi.advanceTimersByTimeAsync(1500);
		expect(onpaired).toHaveBeenCalledOnce();
	});

	it('never moves the bar back when the installer names an earlier section again', async () => {
		await chooseHere();
		bridge.serverInstallStatus
			.mockResolvedValueOnce(status({ phases: ['Checking this Mac', 'Installing the server'] }))
			.mockResolvedValue(status({ phases: ['Checking this Mac', 'Installing the server', 'Setting up search'] }));
		button('Install on this Mac')!.click();
		await vi.advanceTimersByTimeAsync(0);
		expect(current()).toBe('Installing the server');
		await vi.advanceTimersByTimeAsync(1000);
		expect(current()).toBe('Installing the server');
	});

	it("shows the installer's output only when asked", async () => {
		await chooseHere();
		bridge.serverInstallStatus.mockResolvedValue(status({ phases: ['Checking this Mac'], log: ['  ∴  Pre-flight', 'macOS 26.2 on arm64'] }));
		button('Install on this Mac')!.click();
		await vi.advanceTimersByTimeAsync(0);
		expect(target.querySelector('.server-install-log')).toBeNull();
		button('Show details')!.click();
		flushSync();
		expect(target.querySelector('.server-install-log')?.textContent).toBe('  ∴  Pre-flight\nmacOS 26.2 on arm64');
		button('Hide details')!.click();
		flushSync();
		expect(target.querySelector('.server-install-log')).toBeNull();
	});

	it('says it is connecting while Setup waits for the server it just paired with', async () => {
		const onpaired = await chooseHere();
		onpaired.mockReturnValue(new Promise(() => {}));
		bridge.serverInstallStatus.mockResolvedValue(
			status({ state: 'done', phases: ['Checking this Mac'], pair: { code: '123456', addresses: [], expires_at: null } }),
		);
		button('Install on this Mac')!.click();
		await vi.advanceTimersByTimeAsync(0);
		await vi.advanceTimersByTimeAsync(1000);
		expect(text()).not.toContain('Connecting to your server');
		await vi.advanceTimersByTimeAsync(1500);
		expect(onpaired).toHaveBeenCalledOnce();
		expect(text()).toContain('Connecting to your server. This can take a minute.');
	});

	it('offers no details when the app sends no output', async () => {
		await chooseHere();
		bridge.serverInstallStatus.mockResolvedValue(status({ phases: ['Checking this Mac'] }));
		button('Install on this Mac')!.click();
		await vi.advanceTimersByTimeAsync(0);
		expect(button('Show details')).toBeUndefined();
	});

	it("says what to do when this Mac can't pair with the server it installed, without asking for a code", async () => {
		vi.spyOn(console, 'error').mockImplementation(() => {});
		await chooseHere();
		bridge.serverInstallStatus.mockResolvedValue(
			status({ state: 'done', phases: ['Installing'], pair: { code: '123456', addresses: [], expires_at: null } }),
		);
		prePair.pairByAddress.mockRejectedValue(new Error('pair failed: 401 Unauthorized — {"error":"invalid_or_expired_token"}'));
		button('Install on this Mac')!.click();
		await vi.advanceTimersByTimeAsync(0);
		expect(h1()).toBe('Installing Virtues on this Mac');
		expect(text()).toContain("Virtues installed the server on this Mac but couldn't pair with it. Choose Try again to run the install again.");
		expect(text()).toContain('Try again runs the whole install again.');
		expect(text()).not.toContain('six-digit code');
		expect(fields()).toHaveLength(0);
		expect(button('Try again')).toBeDefined();
		vi.mocked(console.error).mockRestore();
	});

	it("doesn't pair again with an install code this device already used", async () => {
		localStorage.setItem('virtues-install-code-used', '123456');
		bridge.serverInstallSupport.mockResolvedValue('ready');
		bridge.serverInstallStatus.mockResolvedValue(
			status({ state: 'done', phases: ['Installing'], pair: { code: '123456', addresses: [], expires_at: null } }),
		);
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		expect(h1()).toBe('Where should Virtues run?');
		expect(prePair.pairByAddress).not.toHaveBeenCalled();
	});

	it('says why a failed install stopped, and offers Try again and Back', async () => {
		await chooseHere();
		bridge.serverInstallStatus.mockResolvedValue(
			status({ state: 'failed', phases: ['Checking this Mac'], error: 'You closed the password prompt, so nothing was installed.' }),
		);
		button('Install on this Mac')!.click();
		await vi.advanceTimersByTimeAsync(0);
		expect(text()).toContain('You closed the password prompt, so nothing was installed.');
		expect(target.querySelector('li[data-state="failed"]')?.textContent?.trim()).toBe('Checking this Mac');
		expect(prePair.pairByAddress).not.toHaveBeenCalled();

		button('Back')!.click();
		flushSync();
		expect(target.querySelector('h1')?.textContent).toBe('Where should Virtues run?');
		expect(button('Try again')).toBeUndefined();
	});

	it('installs the released server unless Beta is chosen', async () => {
		bridge.serverInstallTakesChannel.mockResolvedValue(true);
		await chooseHere();
		// Beta waits behind a quiet link, so nobody picks it by accident.
		expect(text()).toContain('Installs the released server.');
		expect(target.querySelector('input[name="server-build"]')).toBeNull();
		expect(text()).not.toContain('They can break.');
		button('Install on this Mac')!.click();
		await vi.advanceTimersByTimeAsync(0);
		expect(bridge.startServerInstall).toHaveBeenCalledWith('stable');
	});

	it('installs an early build when Beta is chosen', async () => {
		bridge.serverInstallTakesChannel.mockResolvedValue(true);
		await chooseHere();
		button('Choose a beta build instead')!.click();
		flushSync();
		expect(text()).toContain('Releases that have been tested.');
		expect(text()).toContain('Builds before they’re released, for testing. They can break.');
		const builds = [...target.querySelectorAll<HTMLInputElement>('input[name="server-build"]')];
		expect(builds).toHaveLength(2);
		builds[1].click();
		flushSync();
		button('Install on this Mac')!.click();
		await vi.advanceTimersByTimeAsync(0);
		expect(bridge.startServerInstall).toHaveBeenCalledWith('prerelease');
	});

	it('offers no choice of build in an app that would ignore it', async () => {
		await chooseHere();
		expect(target.querySelector('input[name="server-build"]')).toBeNull();
		expect(text()).not.toContain('They can break.');
	});

	it('says to choose Beta when the released server refuses a Mac', async () => {
		await chooseHere();
		bridge.serverInstallStatus.mockResolvedValue(status({ state: 'failed', error: 'Linux-only. Detected: Darwin' }));
		button('Install on this Mac')!.click();
		await vi.advanceTimersByTimeAsync(0);
		expect(text()).toContain("The released server doesn't run on a Mac yet. Go back and choose Beta to install a beta build.");
	});

	it('keeps the install off outside the Mac app', async () => {
		bridge.serverInstallSupport.mockResolvedValue('elsewhere');
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		radio('here')!.click();
		flushSync();
		expect(button('Install on this Mac')?.disabled).toBe(true);
	});
});

describe('Finding the server', () => {
	const studio = { name: 'virtues-studio', origin: 'http://studio.local:8000', claimed: false };
	const attic = { name: 'virtues-attic', origin: 'http://192.168.1.30:8000', claimed: true };

	async function findMyServer() {
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		flushSync();
		findMyServerFromWhere();
		await vi.waitFor(() => expect(prePair.serversOnNetwork).toHaveBeenCalled());
		flushSync();
	}

	it('copies the install line', async () => {
		const writeText = vi.fn(async () => {});
		Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		flushSync();
		button('Continue')!.click();
		flushSync();

		expect(target.querySelector('pre code')?.textContent).toBe('curl -sSL https://virtues.com/sh | sudo sh');
		button('Copy')!.click();
		await vi.waitFor(() => expect(writeText).toHaveBeenCalledWith('curl -sSL https://virtues.com/sh | sudo sh'));
		await vi.waitFor(() => {
			flushSync();
			expect(button('Copied')).toBeDefined();
		});
	});

	it('links to the guide for choosing a mini computer, and opens it in the browser', () => {
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		flushSync();
		const link = [...target.querySelectorAll('a')].find((a) => a.textContent?.trim() === 'Need one? See recommended servers');
		expect(link?.getAttribute('href')).toBe('https://virtues.com/server');
		link!.click();
		expect(bridge.openExternal).toHaveBeenCalledWith('https://virtues.com/server');
	});

	it('goes straight to the address, filled in, when it finds one server', async () => {
		prePair.serversOnNetwork.mockResolvedValue([studio]);
		await findMyServer();
		await vi.waitFor(() => expect(h1()).toBe('Enter your code'));
		expect(fields()[0].value).toBe('http://studio.local:8000');
		expect(document.activeElement).toBe(fields()[1]);
	});

	it('asks which server is yours when it finds two, and fills in the one picked', async () => {
		prePair.serversOnNetwork.mockResolvedValue([studio, attic]);
		await findMyServer();
		await vi.waitFor(() => expect(h1()).toBe('Which server is yours?'));
		expect(text()).toContain('These are on your network. Pick yours, then enter the code it gives you.');
		const rows = [...target.querySelectorAll('fieldset label')].map((l) => l.textContent?.replace(/\s+/g, ' ').trim());
		expect(rows).toEqual(['New studio studio.local:8000', 'Set up attic 192.168.1.30:8000']);
		// The first is picked until you pick another.
		expect(found('http://studio.local:8000')!.checked).toBe(true);
		expect(text()).toContain('Still looking on your network');

		found('http://192.168.1.30:8000')!.click();
		flushSync();
		button('Continue')!.click();
		await vi.waitFor(() => expect(h1()).toBe('Enter your code'));
		expect(fields()[0].value).toBe('http://192.168.1.30:8000');
	});

	it('keeps looking while the list shows, and adds a server that turns up', async () => {
		vi.useFakeTimers();
		try {
			prePair.serversOnNetwork.mockResolvedValue([studio, attic]);
			await findMyServer();
			await vi.waitFor(() => expect(h1()).toBe('Which server is yours?'));
			const den = { name: 'virtues-den', origin: 'http://192.168.1.44:8000', claimed: null };
			prePair.serversOnNetwork.mockResolvedValue([attic, den]);
			await vi.advanceTimersByTimeAsync(4000);
			flushSync();
			// Studio stays though this round missed it, and den joins at the end.
			expect([...target.querySelectorAll('fieldset input')].map((i) => (i as HTMLInputElement).value)).toEqual([
				'http://studio.local:8000',
				'http://192.168.1.30:8000',
				'http://192.168.1.44:8000',
			]);
			expect(found('http://studio.local:8000')!.checked).toBe(true);
			button('Enter an address instead')!.click();
			await vi.waitFor(() => expect(h1()).toBe('Enter your code'));
			expect(fields()[0].value).toBe('');
		} finally {
			vi.useRealTimers();
		}
	});

	it('puts the address and code first when nothing is found', async () => {
		await findMyServer();
		await vi.waitFor(() => expect(text()).toContain('Enter the address and code that virtues pair printed on your server.'));
		expect(h1()).toBe('Find your server');
		expect(text()).toContain('No server has turned up on this network yet');
		button('Enter address and code')!.click();
		await vi.waitFor(() => expect(h1()).toBe('Enter your code'));
	});

	it('fills both fields from a pasted virtues pair line, in either field', async () => {
		prePair.serversOnNetwork.mockResolvedValue([studio]);
		await findMyServer();
		await vi.waitFor(() => expect(h1()).toBe('Enter your code'));

		type(fields()[0], 'http://192.168.1.20:8000   123 456');
		expect(fields()[0].value).toBe('http://192.168.1.20:8000');
		expect(fields()[1].value).toBe('123456');

		const paste = new Event('paste', { bubbles: true, cancelable: true });
		Object.defineProperty(paste, 'clipboardData', { value: { getData: () => 'http://10.0.0.5:8000 654 321' } });
		fields()[1].dispatchEvent(paste);
		flushSync();
		expect(paste.defaultPrevented).toBe(true);
		expect(fields()[0].value).toBe('http://10.0.0.5:8000');
		expect(fields()[1].value).toBe('654321');
	});

	it('says what is missing, and only once it is time to', async () => {
		await findMyServer();
		await vi.waitFor(() => expect(button('Enter address and code')).toBeDefined());
		button('Enter address and code')!.click();
		await vi.waitFor(() => expect(h1()).toBe('Enter your code'));
		type(fields()[1], '123');
		expect(text()).not.toContain('Add the address');

		submit();
		expect(text()).toContain('Add the address your server printed, above the code.');

		type(fields()[0], 'http://192.168.1.20:8000');
		submit();
		expect(text()).toContain('The code has six digits.');
		expect(prePair.pairByAddress).not.toHaveBeenCalled();
	});

	it('gives an iPhone the camera, the search and the address, and the scan again after a search', async () => {
		platform.isIOS = true;
		platform.isMacOS = false;
		prePair.canJoinExisting = true;
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		flushSync();
		expect(h1()).toBe("Scan your server's code");
		expect(text()).toContain('Your server printed a QR code when it finished installing.');

		button('Open the camera')!.click();
		expect(prePair.joinExisting).toHaveBeenCalledOnce();

		button('Find it on this network')!.click();
		await vi.waitFor(() => expect(button('scan the code it shows')).toBeDefined());
		expect(text()).toContain('If another device already uses your server, scan the code it shows.');
		button('scan the code it shows')!.click();
		expect(prePair.joinExisting).toHaveBeenCalledTimes(2);

		button("I don't have a server yet")!.click();
		flushSync();
		button('I have a server')!.click();
		flushSync();
		button('Type the address and code')!.click();
		await vi.waitFor(() => expect(h1()).toBe('Enter your code'));
		expect(document.activeElement).toBe(fields()[0]);
	});
});

describe('Pairing by address', () => {
	beforeEach(() => vi.useFakeTimers());
	afterEach(() => vi.useRealTimers());

	it('names the server once paired, then hands off to onpaired', async () => {
		const onpaired = vi.fn();
		const onpairing = vi.fn();
		mounted = mount(StepServer, { target, props: { onpaired, onpairing } });
		await vi.advanceTimersByTimeAsync(0);
		findMyServerFromWhere();
		await vi.advanceTimersByTimeAsync(0);
		button('Enter address and code')!.click();
		await vi.advanceTimersByTimeAsync(0);

		type(fields()[0], 'http://studio.local:8000');
		type(fields()[1], '123 456');
		submit();
		await vi.advanceTimersByTimeAsync(0);
		expect(onpairing).toHaveBeenCalledOnce();
		expect(prePair.pairByAddress).toHaveBeenCalledWith('http://studio.local:8000', '123456', undefined);
		expect(h1()).toBe('This Mac is paired with studio');
		expect(text()).toContain('Only the devices you pair can reach it, and any program on a paired computer.');
		expect(onpaired).not.toHaveBeenCalled();

		await vi.advanceTimersByTimeAsync(1500);
		expect(onpaired).toHaveBeenCalledOnce();
	});

	async function typeAndPair(line: string) {
		const onpaired = vi.fn();
		mounted = mount(StepServer, { target, props: { onpaired } });
		await vi.advanceTimersByTimeAsync(0);
		findMyServerFromWhere();
		await vi.advanceTimersByTimeAsync(0);
		button('Enter address and code')!.click();
		await vi.advanceTimersByTimeAsync(0);
		type(fields()[0], line);
		submit();
		await vi.advanceTimersByTimeAsync(0);
		return onpaired;
	}

	it("shows a typed code's server fingerprint, and waits for Continue", async () => {
		prePair.pairByAddress.mockResolvedValue({ fingerprint: '7KQM 2XFD 9HTR' });
		const onpaired = await typeAndPair('http://192.168.1.20:8000   123 456');
		// On the code's own page, under the code.
		expect(h1()).toBe('Enter your code');
		expect(text()).toContain("Check that these match the letters beside your code. If they don't, this isn't your server.");
		expect(target.querySelector('.pair-check-words')?.textContent?.replace(/\s+/g, ' ').trim()).toBe('7KQM 2XFD 9HTR');
		await vi.advanceTimersByTimeAsync(1500);
		expect(onpaired).not.toHaveBeenCalled();
		button('They match')!.click();
		await vi.advanceTimersByTimeAsync(0);
		// The digits gather into the ∴ first, and the buttons go.
		expect(target.querySelector('.pair-gathered')).not.toBeNull();
		expect(button('They match')).toBeFalsy();
		expect(onpaired).not.toHaveBeenCalled();
		await vi.advanceTimersByTimeAsync(700);
		expect(onpaired).toHaveBeenCalledOnce();
		// It hands on where the ∴ is, for the route to fly it to the sidebar.
		expect(onpaired.mock.calls[0][0]).toEqual({ x: expect.any(Number), y: expect.any(Number) });
	});

	it("forgets the server when its fingerprint doesn't match", async () => {
		prePair.pairByAddress.mockResolvedValue({ fingerprint: '7KQM 2XFD 9HTR' });
		const onpaired = await typeAndPair('http://192.168.1.20:8000   123 456');
		button("They don't match")!.click();
		await vi.advanceTimersByTimeAsync(0);
		expect(prePair.forget).toHaveBeenCalledOnce();
		expect(h1()).toBe('Enter your code');
		expect(text()).toContain('Virtues forgot that server.');
		expect(fields()[1].value).toBe('');
		expect(onpaired).not.toHaveBeenCalled();
	});

	it("pins the server id a pasted QR line carries, and needs no fingerprint", async () => {
		const id = 'ab'.repeat(32);
		prePair.pairByAddress.mockResolvedValue({ fingerprint: '7KQM 2XFD 9HTR' });
		const onpaired = await typeAndPair(`http://${id}@192.168.1.20:8000   123 456`);
		expect(prePair.pairByAddress).toHaveBeenCalledWith('http://192.168.1.20:8000', '123456', id);
		expect(text()).not.toContain('fingerprint');
		await vi.advanceTimersByTimeAsync(1500);
		expect(onpaired).toHaveBeenCalledOnce();
	});

	it('drops a pasted line\'s server id once the address is changed to another server', async () => {
		const id = 'ab'.repeat(32);
		vi.spyOn(console, 'error').mockImplementation(() => {});
		// The pasted line pairs at once, and this network can't reach that address.
		prePair.pairByAddress.mockRejectedValueOnce(new Error('timed out'));
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		findMyServerFromWhere();
		await vi.advanceTimersByTimeAsync(0);
		button('Enter address and code')!.click();
		await vi.advanceTimersByTimeAsync(0);

		type(fields()[0], `http://${id}@192.168.1.20:8000   123 456`);
		await vi.advanceTimersByTimeAsync(0);
		expect(prePair.pairByAddress).toHaveBeenCalledWith('http://192.168.1.20:8000', '123456', id);

		type(fields()[0], 'http://192.168.1.30:8000');
		submit();
		await vi.advanceTimersByTimeAsync(0);
		expect(prePair.pairByAddress).toHaveBeenLastCalledWith('http://192.168.1.30:8000', '123456', undefined);
	});

	it('pairs once the code is whole, with no button to press', async () => {
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		findMyServerFromWhere();
		await vi.advanceTimersByTimeAsync(0);
		button('Enter address and code')!.click();
		await vi.advanceTimersByTimeAsync(0);

		type(fields()[0], 'http://192.168.1.20:8000');
		type(fields()[1], '12345');
		expect(prePair.pairByAddress).not.toHaveBeenCalled();
		expect([...target.querySelectorAll('.code-box')].map((b) => b.textContent?.trim())).toEqual(['1', '2', '3', '4', '5', '']);
		type(fields()[1], '123456');
		await vi.advanceTimersByTimeAsync(0);
		expect(prePair.pairByAddress).toHaveBeenCalledWith('http://192.168.1.20:8000', '123456', undefined);
	});

	it('shows a port clash after the server took the code as paired, with what to do, and waits', async () => {
		vi.spyOn(console, 'error').mockImplementation(() => {});
		prePair.pairByAddress.mockRejectedValue(new Error('bind 127.0.0.1:7117: Address already in use (os error 48)'));
		const onpaired = vi.fn();
		mounted = mount(StepServer, { target, props: { onpaired } });
		await vi.advanceTimersByTimeAsync(0);
		findMyServerFromWhere();
		await vi.advanceTimersByTimeAsync(0);
		button('Enter address and code')!.click();
		await vi.advanceTimersByTimeAsync(0);

		type(fields()[0], 'http://studio.local:8000');
		type(fields()[1], '123 456');
		submit();
		await vi.advanceTimersByTimeAsync(0);

		expect(h1()).toBe('This Mac is paired with studio');
		expect(text()).toContain('Paired. Another copy of Virtues on this Mac is using the port it needs.');
		expect(target.querySelector('[role="alert"]')).toBeNull();
		expect(fields()).toHaveLength(0);

		await vi.advanceTimersByTimeAsync(1500);
		expect(onpaired).not.toHaveBeenCalled();
		vi.mocked(console.error).mockRestore();
	});
});

describe('Install on this Mac, when it goes wrong or is already running', () => {
	const status = (over: Record<string, unknown> = {}) => ({ state: 'running', phases: [], pair: null, error: null, ...over });

	beforeEach(() => {
		vi.useFakeTimers();
		vi.spyOn(console, 'error').mockImplementation(() => {});
		bridge.serverInstallSupport.mockResolvedValue('ready');
	});
	afterEach(() => {
		vi.useRealTimers();
		vi.mocked(console.error).mockRestore();
	});

	async function install() {
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		radio('here')!.click();
		flushSync();
		button('Install on this Mac')!.click();
		await vi.advanceTimersByTimeAsync(0);
	}

	it('says the install did not start in its own words, with Try again', async () => {
		bridge.startServerInstall.mockRejectedValue(new Error('osascript: exited with status 1'));
		await install();
		expect(text()).toContain("The install didn't start. Check your connection and try again.");
		expect(text()).not.toContain('osascript');
		expect(button('Try again')).toBeDefined();
		expect(button('Back')).toBeDefined();
	});

	it("replaces an installer line it doesn't know with its own words", async () => {
		bridge.serverInstallStatus.mockResolvedValue(status({ state: 'failed', error: 'E: Could not get lock /var/lib/dpkg/lock' }));
		await install();
		expect(text()).toContain('The install stopped before it finished. Check your connection, then choose Try again.');
		expect(text()).not.toContain('dpkg');
	});

	it("shows the installer's own sentence as it is, less its backticks", async () => {
		bridge.serverInstallStatus.mockResolvedValue(
			status({
				state: 'failed',
				error: "The server is installed, but `virtues pair --no-wait --json` didn't give a pairing code (exit status 1). Run virtues pair in Terminal.",
			}),
		);
		await install();
		expect(text()).toContain(
			"The server is installed, but virtues pair --no-wait --json didn't give a pairing code (exit status 1). Run virtues pair in Terminal.",
		);
		expect(text()).toContain('Try again runs the whole install again.');
	});

	it('opens on an install that is already running and pairs when its code arrives', async () => {
		const onpairing = vi.fn();
		bridge.serverInstallStatus
			.mockResolvedValueOnce(status({ phases: ['Installing the server'] }))
			.mockResolvedValueOnce(status({ phases: ['Installing the server'] }))
			.mockResolvedValue(status({ phases: ['Installing the server'], pair: { code: '123456', addresses: [], expires_at: null } }));
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn(), onpairing } });
		await vi.advanceTimersByTimeAsync(0);

		expect(h1()).toBe('Installing Virtues on this Mac');
		expect(current()).toBe('Installing the server');
		expect(onpairing).toHaveBeenCalled();
		expect(bridge.startServerInstall).not.toHaveBeenCalled();

		await vi.advanceTimersByTimeAsync(1000);
		expect(prePair.pairByAddress).toHaveBeenCalledWith('http://127.0.0.1:8000', '123456', undefined);
	});

	it('stays on where Virtues runs when no install is running', async () => {
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		expect(h1()).toBe('Where should Virtues run?');
	});
});

describe('The connect path', () => {
	beforeEach(() => vi.useFakeTimers());
	afterEach(() => vi.useRealTimers());

	it('opens on finding the server, and its Back goes to the ways to start', async () => {
		const onstart = vi.fn();
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn(), pairFirst: true, onstart } });
		await vi.advanceTimersByTimeAsync(0);
		expect(prePair.serversOnNetwork).toHaveBeenCalled();
		expect(h1()).not.toBe('Where should Virtues run?');
		button('Back')!.click();
		expect(onstart).toHaveBeenCalledOnce();
	});

	it('goes back to where Virtues runs when it was reached from the install line', async () => {
		const onstart = vi.fn();
		mounted = mount(StepServer, { target, props: { onpaired: vi.fn(), onstart } });
		await vi.advanceTimersByTimeAsync(0);
		findMyServerFromWhere();
		await vi.advanceTimersByTimeAsync(0);
		button('Back')!.click();
		flushSync();
		expect(onstart).not.toHaveBeenCalled();
		expect(h1()).toBe('Where should Virtues run?');
	});
});
