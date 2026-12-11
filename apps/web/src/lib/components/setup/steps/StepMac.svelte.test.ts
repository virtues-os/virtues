/**
 * The Mac step. On this Mac: what the Mac needs in one Card list, and
 * beside it what the server has received, read off the server's streams
 * and nothing else. Continue waits until the Mac is ready; until then the
 * quiet way beside it moves on, and says so when Full Disk Access is
 * missing. From the Windows or Linux app, an iPhone or a browser it pairs a
 * Mac.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import type { CollectorStatus } from '$lib/tauri/bridge';
import type { StreamHealth } from '$lib/api/client';

const bridge = vi.hoisted(() => ({
	getCollectorStatus: vi.fn(),
	installCollector: vi.fn(async (_token: string) => {}),
	recheckCollector: vi.fn(async () => null),
	shellSupports: vi.fn(async () => false),
	closePermissionTile: vi.fn(async () => {}),
	openExternal: vi.fn(async () => {}),
	openPairDoor: vi.fn(async () => null),
	closePairDoor: vi.fn(async () => {}),
	createPairHandoff: vi.fn(async () => ({ kind: 'no-shell' })),
}));
vi.mock('$lib/tauri/bridge', async (original) => ({ ...(await original<object>()), ...bridge }));

const platform = vi.hoisted(() => ({ isIOS: false, isMacOS: true, isTauri: true }));
vi.mock('$lib/utils/platform', async (original) => ({
	...(await original<object>()),
	get isIOS() {
		return platform.isIOS;
	},
	get isMacOS() {
		return platform.isMacOS;
	},
	get isTauri() {
		return platform.isTauri;
	},
}));

const api = vi.hoisted(() => ({
	mintCollectorToken: vi.fn(async () => ({ token: 't' })),
	initiatePairing: vi.fn(async () => ({ source_id: 'tok_1', token: '123456', pair_url: 'http://192.168.1.20:8000/pair' })),
	getPairingStatus: vi.fn(async () => ({ status: 'pending' })),
	listDevices: vi.fn(async () => ({ devices: [] })),
	pairDeny: vi.fn(async () => {}),
	revokeDevice: vi.fn(async () => {}),
}));
vi.mock('$lib/api/client', async (original) => ({ ...(await original<object>()), ...api }));

// MacPermissions takes its controls from the `$lib` barrel, which loads
// modules that reach for a server on import; these two are all it uses.
vi.mock('$lib', async () => ({
	Button: (await import('$lib/components/Button.svelte')).default,
	TextAction: (await import('$lib/components/TextAction.svelte')).default,
}));

// The store's own logic, over streams the test sets: `receiving` is the
// real `arriving`, and `arrived` is the store's own method.
const fake = vi.hoisted(() => ({
	streams: [] as StreamHealth[],
	mac: null as object | null,
	iphone: null as object | null,
	refresh: vi.fn(async () => {}),
	pass: vi.fn(),
	receiving: (..._names: string[]): boolean => false,
	arrived: (_device: 'mac' | 'phone', _stopped?: boolean) => null as string | null,
}));
vi.mock('../setup.svelte', async (original) => {
	const real = await original<typeof import('../setup.svelte')>();
	fake.receiving = (...names) => names.some((n) => real.arriving(fake.streams, n));
	fake.arrived = (device, stopped) => real.setup.arrived.call(fake as never, device, stopped);
	return { ...real, setup: fake };
});

const { default: StepMac } = await import('./StepMac.svelte');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? '').replace(/\s+/g, ' ');
const button = (name: string) =>
	[...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === name) as HTMLButtonElement | undefined;
const said = () => target.querySelector('[aria-label="What your server has received"]')?.textContent?.replace(/\s+/g, ' ') ?? '';
const received = () => [...target.querySelectorAll('.mac-received-row')].map((s) => s.textContent?.replace(/\s+/g, ' ').trim());

function stream(name: string, over: Partial<StreamHealth> = {}): StreamHealth {
	return { name, status: 'live', count_7d: 3, last_ingest: new Date().toISOString(), ...over } as StreamHealth;
}

function status(over: Partial<CollectorStatus>): CollectorStatus {
	return {
		version: '0.1.5',
		running: false,
		paused: false,
		pendingEvents: 0,
		pendingMessages: 0,
		lastSync: null,
		hasFullDiskAccess: false,
		hasAccessibility: false,
		permissionsReportedByDaemon: true,
		permissionsCheckedAt: null,
		safariLibrary: null,
		...over,
	};
}

async function settle() {
	await new Promise((r) => setTimeout(r, 0));
	flushSync();
}

async function open(onnext = vi.fn()) {
	mounted = mount(StepMac, { target, props: { onnext } });
	await settle();
	return onnext;
}

beforeEach(() => {
	vi.clearAllMocks();
	platform.isIOS = false;
	platform.isMacOS = true;
	platform.isTauri = true;
	fake.streams = [];
	fake.mac = null;
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
	vi.useRealTimers();
});

describe('Connect this Mac', () => {
	it('asks to turn on collecting first, with no Continue yet and nothing received', async () => {
		bridge.getCollectorStatus.mockResolvedValue(status({ running: false }));
		await open();

		expect(text()).toContain('Collecting');
		expect(button('Collect from this Mac')).toBeTruthy();
		expect(text()).toContain('Full Disk Access');
		expect(text()).toContain('Accessibility');
		expect(button('Continue')).toBeUndefined();
		expect(button('Skip for now')).toBeTruthy();
		expect(said()).toContain("Your server hasn't received anything from this Mac yet.");
		expect(received()).toEqual([]);
	});

	it('says what this Mac sends, all of it, in its subtitle', async () => {
		bridge.getCollectorStatus.mockResolvedValue(status({ running: false }));
		await open();

		expect(target.querySelector('.setup-lead')?.textContent).toBe(
			'Your Mac sends all your messages, your browser history and bookmarks, the apps you use and when you step away.',
		);
		expect(text()).toContain('Messages, their attachments up to 10 MB each, and Safari history need it.');
	});

	it('makes collecting the main way on until it is on, and says what comes next', async () => {
		bridge.getCollectorStatus.mockResolvedValue(status({ running: false }));
		await open();

		const ways = [...target.querySelectorAll('.setup-ways button')].map((b) => b.textContent?.trim());
		expect(ways).toEqual(['Skip for now']);
		const row = [...target.querySelectorAll('.mac-row')].find((r) => r.textContent?.includes('Collecting'));
		expect(row?.querySelector('button')?.textContent?.trim()).toBe('Collect from this Mac');
		expect(target.querySelector('.setup-next')?.textContent).toMatch(/^Next: /);
	});

	it('skips without recording a Continue', async () => {
		bridge.getCollectorStatus.mockResolvedValue(status({ running: false }));
		const onnext = await open();

		button('Skip for now')!.click();
		expect(fake.pass).toHaveBeenCalledWith('mac');
		expect(onnext).toHaveBeenCalledTimes(1);
	});

	it('offers to go on without Messages while Full Disk Access is missing, and records a Continue', async () => {
		bridge.getCollectorStatus.mockResolvedValue(status({ running: true, hasFullDiskAccess: false }));
		const onnext = await open();

		expect(text()).toContain("It's on. Your Mac sends what it reads to your server.");
		expect(button('Open Full Disk Access')).toBeTruthy();
		expect(button('Continue')).toBeUndefined();

		button('Go on without Messages and Safari history')!.click();
		expect(fake.pass).toHaveBeenCalledWith('mac', 'continued');
		expect(onnext).toHaveBeenCalledTimes(1);
	});

	it('keeps the choice to go on without Messages while only the apps you use arrive', async () => {
		bridge.getCollectorStatus.mockResolvedValue(status({ running: true, hasFullDiskAccess: false }));
		fake.streams = [stream('activity_app_session')];
		await open();

		expect(said()).toContain('Your server is receiving the apps you use.');
		expect(button('Continue')).toBeUndefined();
		expect(button('Go on without Messages and Safari history')).toBeTruthy();
		expect(text()).toContain('Allow Full Disk Access above, or go on without it.');
	});

	it('lets Continue through once messages arrive, even when the collector is too old to report access', async () => {
		bridge.getCollectorStatus.mockResolvedValue(
			status({ running: true, hasFullDiskAccess: true, permissionsReportedByDaemon: false }),
		);
		fake.streams = [stream('communication_message')];
		await open();

		expect(button('Continue')?.disabled).toBe(false);
		expect(button('Go on without Messages and Safari history')).toBeUndefined();
	});

	it('shows only what the server is receiving, and Continue records a Continue', async () => {
		bridge.getCollectorStatus.mockResolvedValue(status({ running: true, hasFullDiskAccess: true }));
		fake.streams = [stream('activity_app_session'), stream('communication_message', { status: 'never', count_7d: 0, last_ingest: null })];
		const onnext = await open();

		expect(said()).toContain('Your server is receiving the apps you use.');
		expect(received()).toEqual([expect.stringContaining('The apps you use')]);
		expect(received()[0]).toContain('Last arrived just now');

		button('Continue')!.click();
		expect(fake.pass).toHaveBeenCalledWith('mac', 'continued');
		expect(onnext).toHaveBeenCalledTimes(1);
	});

	it('says what the server has received, in the past, while collecting is off', async () => {
		bridge.getCollectorStatus.mockResolvedValue(status({ running: false }));
		fake.streams = [stream('activity_app_session')];
		await open();

		expect(said()).toContain('Your server has received the apps you use.');
		expect(said()).not.toContain('is receiving');
	});

	it('announces only the arrived sentence, not the times under it', async () => {
		bridge.getCollectorStatus.mockResolvedValue(status({ running: true, hasFullDiskAccess: true }));
		fake.streams = [stream('activity_app_session')];
		await open();

		const live = [...target.querySelectorAll('[aria-live]')];
		expect(live).toHaveLength(1);
		expect(live[0].textContent?.trim()).toBe('Your server is receiving the apps you use.');
		expect(live[0].querySelector('.mac-received')).toBeNull();
	});

	it('counts a stalled stream, and one with data this week, as arriving', async () => {
		bridge.getCollectorStatus.mockResolvedValue(status({ running: true, hasFullDiskAccess: true }));
		fake.streams = [
			stream('communication_message', { status: 'stalled' }),
			stream('activity_web_browsing', { status: 'never', count_7d: 2 }),
		];
		await open();

		expect(said()).toContain('Your server is receiving your messages and the sites you visit.');
		expect(received()).toHaveLength(2);
	});
});

describe('Turning on this Mac', () => {
	it('mints a token, installs the collector, and waits for it to run', async () => {
		vi.useFakeTimers();
		bridge.getCollectorStatus.mockResolvedValue(status({ running: false }));
		mounted = mount(StepMac, { target, props: { onnext: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		flushSync();

		// The daemon reports running on the second look after install.
		bridge.getCollectorStatus
			.mockResolvedValueOnce(status({ running: false }))
			.mockResolvedValue(status({ running: true, hasFullDiskAccess: false }));
		button('Collect from this Mac')!.click();
		await vi.advanceTimersByTimeAsync(1500);
		flushSync();

		expect(api.mintCollectorToken).toHaveBeenCalledTimes(1);
		expect(bridge.installCollector).toHaveBeenCalledWith('t');
		expect(text()).toContain("It's on. Your Mac sends what it reads to your server.");
		expect(target.querySelector('[role="alert"]')).toBeNull();
		expect(fake.refresh).toHaveBeenCalled();
	});

	it("says so when the collector installs but doesn't start", async () => {
		vi.useFakeTimers();
		bridge.getCollectorStatus.mockResolvedValue(status({ running: false }));
		mounted = mount(StepMac, { target, props: { onnext: vi.fn() } });
		await vi.advanceTimersByTimeAsync(0);
		flushSync();

		button('Collect from this Mac')!.click();
		await vi.advanceTimersByTimeAsync(13_000);
		flushSync();

		expect(target.querySelector('[role="alert"]')?.textContent).toBe(
			"This Mac didn't start collecting. Try again, and if it still won't, restart this Mac.",
		);
	});

	it('says so, without the raw reason, when installing fails', async () => {
		const quiet = vi.spyOn(console, 'error').mockImplementation(() => {});
		bridge.getCollectorStatus.mockResolvedValue(status({ running: false }));
		bridge.installCollector.mockRejectedValueOnce(new Error('launchctl bootstrap: 5: Input/output error'));
		await open();

		button('Collect from this Mac')!.click();
		await settle();

		const alert = target.querySelector('[role="alert"]')?.textContent ?? '';
		expect(alert).toBe("This Mac couldn't turn on collecting. Try again, and if it still won't, restart this Mac.");
		expect(alert).not.toContain('launchctl');
		quiet.mockRestore();
	});
});

describe('Connect your Mac from a Windows or Linux computer', () => {
	it('says collecting is Mac only, offers to pair one, and skips', async () => {
		platform.isMacOS = false;
		const onnext = await open();

		expect(text()).toContain('Collecting works on a Mac for now. Pair one here, or skip this step.');
		expect(button('Collect from this Mac')).toBeUndefined();
		expect(bridge.getCollectorStatus).not.toHaveBeenCalled();
		expect(button('Pair a Mac')).toBeTruthy();
		expect(button('Continue')).toBeUndefined();

		button('Skip for now')!.click();
		expect(fake.pass).toHaveBeenCalledWith('mac');
		expect(onnext).toHaveBeenCalledTimes(1);
	});

	it("shows a Mac that is already paired, and goes on", async () => {
		platform.isMacOS = false;
		fake.mac = { id: 'm1', permissions: { full_disk_access: true, accessibility: false } };
		const onnext = await open();

		expect(text()).toContain('Your Mac is paired.');
		button('Continue')!.click();
		expect(fake.pass).toHaveBeenCalledWith('mac', 'continued');
		expect(onnext).toHaveBeenCalledTimes(1);
	});
});

describe('Connect your Mac from an iPhone or a browser', () => {
	it('pairs a Mac with a code, and Continue records a Continue once it has paired', async () => {
		vi.useFakeTimers();
		platform.isIOS = true;
		const onnext = vi.fn();
		mounted = mount(StepMac, { target, props: { onnext } });
		await vi.advanceTimersByTimeAsync(0);
		flushSync();

		expect(text()).toContain('Pair your Mac with your server');
		expect(button('Continue')).toBeUndefined();
		button('Pair a Mac')!.click();
		await vi.advanceTimersByTimeAsync(0);
		flushSync();

		expect(api.initiatePairing).toHaveBeenCalledTimes(1);
		expect(text()).toContain('Install Virtues on your Mac');
		expect(text()).toContain('123456');
		expect(button('Skip for now')).toBeTruthy();
		expect(button('Continue')).toBeUndefined();

		// The Mac redeems the code on the pairing's next look.
		api.getPairingStatus.mockResolvedValue({ status: 'active' });
		await vi.advanceTimersByTimeAsync(2000);
		flushSync();

		expect(text()).toContain('Your Mac is paired.');
		expect(onnext).not.toHaveBeenCalled();
		const go = button('Continue')!;
		expect(go.disabled).toBe(false);
		go.click();
		expect(fake.pass).toHaveBeenCalledWith('mac', 'continued');
		expect(onnext).toHaveBeenCalledTimes(1);
	});

	it("shows a paired Mac's permissions, unframed, and goes on", async () => {
		platform.isIOS = true;
		fake.mac = { id: 'm1', permissions: { full_disk_access: true, accessibility: false } };
		const onnext = await open();

		expect(text()).toContain('Your Mac is paired.');
		expect(target.querySelector('[aria-label="What your Mac has allowed"] .v-card')).toBeNull();
		expect(text()).toContain('Full Disk Access');

		button('Continue')!.click();
		expect(fake.pass).toHaveBeenCalledWith('mac', 'continued');
		expect(onnext).toHaveBeenCalledTimes(1);
	});
});
