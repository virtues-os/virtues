/**
 * Pairing another device from Setup. Once the device redeems the code the
 * step says so and makes no new code, even while the server's device list
 * does not show the device yet.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

const api = vi.hoisted(() => ({
	initiatePairing: vi.fn(),
	getPairingStatus: vi.fn(),
	listDevices: vi.fn(async () => ({ devices: [] })),
	pairDeny: vi.fn(async () => {}),
	revokeDevice: vi.fn(async () => {}),
}));
vi.mock('$lib/api/client', () => api);

const openExternal = vi.hoisted(() => vi.fn(async (_url: string) => {}));
const createPairHandoff = vi.hoisted(() => vi.fn(async (_label?: string): Promise<object> => ({ kind: 'no-shell' })));
vi.mock('$lib/tauri/bridge', () => ({
	openExternal,
	openPairDoor: vi.fn(async () => null),
	closePairDoor: vi.fn(async () => {}),
	createPairHandoff,
}));

const { default: PairDevice } = await import('./PairDevice.svelte');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? '').replace(/\s+/g, ' ');

beforeEach(() => {
	vi.useFakeTimers();
	vi.clearAllMocks();
	api.initiatePairing.mockResolvedValue({ source_id: 'tok_1', token: '123456', pair_url: 'http://192.168.1.20:8000/pair' });
	api.getPairingStatus.mockResolvedValue({ status: 'pending' });
	createPairHandoff.mockResolvedValue({ kind: 'no-shell' });
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
	vi.useRealTimers();
});

describe('PairDevice', () => {
	it('says the Mac is paired once the code is redeemed, and mints nothing more', async () => {
		const onpaired = vi.fn();
		mounted = mount(PairDevice, { target, props: { deviceType: 'mac', onpaired } });
		await vi.advanceTimersByTimeAsync(0);
		flushSync();
		expect(text()).toContain('123456');

		api.getPairingStatus.mockResolvedValue({ status: 'active' });
		await vi.advanceTimersByTimeAsync(2000);
		flushSync();

		expect(onpaired).toHaveBeenCalledTimes(1);
		expect(text()).toContain('Your Mac is paired.');
		expect(text()).not.toContain('Making a pairing code');
		expect(api.initiatePairing).toHaveBeenCalledTimes(1);

		unmount(mounted);
		mounted = null;
		expect(api.pairDeny).not.toHaveBeenCalled();
	});

	it('links a Mac to the downloads page, and opens it outside the app', async () => {
		mounted = mount(PairDevice, { target, props: { deviceType: 'mac', onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		flushSync();

		const link = [...target.querySelectorAll('a')].find((a) => a.textContent?.trim() === 'virtues.com/downloads');
		expect(link?.getAttribute('href')).toBe('https://virtues.com/downloads');
		link!.click();
		expect(openExternal).toHaveBeenCalledWith('https://virtues.com/downloads');
	});

	it('gives an iPhone a code to get the app beside the code to pair it', async () => {
		mounted = mount(PairDevice, { target, props: { deviceType: 'ios', onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		flushSync();

		const app = target.querySelector<HTMLImageElement>('img[alt="Code to get the Virtues app"]');
		expect(app?.getAttribute('src')).toBe('/onboarding/get-the-app.svg');
		expect(text()).toContain("Scan with your iPhone's camera to install Virtues.");
	});

	it('says the server could not make a code, without the raw reason, and offers another', async () => {
		const quiet = vi.spyOn(console, 'error').mockImplementation(() => {});
		api.initiatePairing.mockRejectedValueOnce(new Error('HTTP 502: upstream connect error'));
		mounted = mount(PairDevice, { target, props: { deviceType: 'mac', onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		flushSync();

		const alert = target.querySelector('[role="alert"]')?.textContent ?? '';
		expect(alert).toBe("Your server couldn't make a pairing code. Check your connection and try again.");
		expect(text()).not.toContain('502');

		[...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Try again')!.click();
		await vi.advanceTimersByTimeAsync(0);
		flushSync();
		expect(text()).toContain('123456');
		quiet.mockRestore();
	});

	it("shows this Mac's code for any network first, with the typed address and code one tap away", async () => {
		createPairHandoff.mockResolvedValue({
			kind: 'ok',
			handoff: { deviceId: 'dev_1', qrSvg: '<svg data-test="handoff"></svg>' },
		});
		api.initiatePairing.mockResolvedValue({
			source_id: 'tok_1',
			token: '123456',
			pair_url: 'http://192.168.1.20:8000/pair',
			scan_qr_svg: '<svg data-test="server"></svg>',
		});
		mounted = mount(PairDevice, { target, props: { deviceType: 'ios', onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		flushSync();

		expect(target.querySelector('[data-test="handoff"]')).toBeTruthy();
		expect(target.querySelector('[data-test="server"]')).toBeNull();
		// The iPhone's own words for the way there (StepServer).
		expect(text()).toContain('In the app, tap Connect to my server, then Open the camera, and scan this.');
		expect(text()).not.toContain("server's network.");
		expect(text()).not.toContain('123456');

		const toggle = [...target.querySelectorAll('button')].find((b) => b.textContent?.includes("Can't scan?"))!;
		expect(toggle.getAttribute('aria-expanded')).toBe('false');
		toggle.click();
		flushSync();
		expect(toggle.getAttribute('aria-expanded')).toBe('true');
		expect(text()).toContain('123456');
	});

	it("falls back to the server's code when this Mac can't make one, and says why in words", async () => {
		createPairHandoff.mockResolvedValue({ kind: 'failed', error: 'reach: not connected to your box' });
		api.initiatePairing.mockResolvedValue({
			source_id: 'tok_1',
			token: '123456',
			pair_url: 'http://192.168.1.20:8000/pair',
			scan_qr_svg: '<svg data-test="server"></svg>',
		});
		mounted = mount(PairDevice, { target, props: { deviceType: 'ios', onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		flushSync();

		expect(target.querySelector('[data-test="server"]')).toBeTruthy();
		expect(text()).toContain(
			"This Mac isn't connected to your server through Virtues, so it can't make a code for any network. This code works when your iPhone is on your server's network.",
		);
		expect(text()).not.toContain('reach:');
	});

	it("shows the server's code in a browser, which has no code of its own", async () => {
		api.initiatePairing.mockResolvedValue({
			source_id: 'tok_1',
			token: '123456',
			pair_url: 'http://192.168.1.20:8000/pair',
			scan_qr_svg: '<svg data-test="server"></svg>',
		});
		mounted = mount(PairDevice, { target, props: { deviceType: 'ios', onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		flushSync();

		expect(target.querySelector('[data-test="server"]')).toBeTruthy();
		expect(text()).toContain("This code works when your iPhone is on your server's network.");
		expect(text()).not.toContain('This Mac');
	});

	it("shows the server's fingerprint beside the code, for the phone to compare", async () => {
		api.initiatePairing.mockResolvedValue({
			source_id: 'tok_1',
			token: '123456',
			pair_url: 'http://192.168.1.20:8000/pair',
			server_fingerprint: '7KQM 2XFD 9HTR',
		});
		mounted = mount(PairDevice, { target, props: { deviceType: 'ios', onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		flushSync();
		expect(text()).toContain('Server fingerprint');
		expect(text()).toContain('7KQM 2XFD 9HTR');
	});

	it('opens the address and code to type when there is no code to scan at all', async () => {
		createPairHandoff.mockResolvedValue({ kind: 'failed', error: 'enroll refused' });
		mounted = mount(PairDevice, { target, props: { deviceType: 'ios', onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		flushSync();

		expect(target.querySelector('.pair-qr svg')).toBeNull();
		expect(text()).toContain("There's no code to scan. Type the address and code below.");
		expect(text()).toContain('In the app, tap Connect to my server, then Type the address and code.');
		expect(text()).toContain('123456');
		expect(text()).not.toContain('enroll refused');
	});

	it('says the code expired once five minutes pass unused, undoes it, and offers a new one', async () => {
		mounted = mount(PairDevice, { target, props: { deviceType: 'mac', onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		flushSync();

		await vi.advanceTimersByTimeAsync(300_000);
		flushSync();

		expect(text()).toContain('The code expired before your Mac used it.');
		expect(api.pairDeny).toHaveBeenCalledWith('tok_1');
		const again = [...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Make a new code');
		expect(again).toBeTruthy();

		again!.click();
		await vi.advanceTimersByTimeAsync(0);
		flushSync();
		expect(api.initiatePairing).toHaveBeenCalledTimes(2);
		expect(text()).toContain('123456');
	});

	it('says the server cancelled the code when it is revoked, without the raw reason', async () => {
		const quiet = vi.spyOn(console, 'error').mockImplementation(() => {});
		mounted = mount(PairDevice, { target, props: { deviceType: 'mac', onpaired: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		flushSync();

		api.getPairingStatus.mockResolvedValue({ status: 'revoked' });
		await vi.advanceTimersByTimeAsync(2000);
		flushSync();

		expect(target.querySelector('[role="alert"]')?.textContent).toBe(
			'Your server cancelled this code before your Mac used it. Make a new code to try again.',
		);
		expect(text()).not.toContain('Pairing was cancelled');
		expect([...target.querySelectorAll('button')].some((b) => b.textContent?.trim() === 'Make a new code')).toBe(true);
		quiet.mockRestore();
	});
});
