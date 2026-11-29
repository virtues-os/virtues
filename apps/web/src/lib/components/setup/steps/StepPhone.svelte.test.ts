/**
 * The phone step. From another device: the steps and the code on the left,
 * and a drawing of the phone whose screen changes once it pairs, marking a
 * row On only when the server is receiving that data. On the iPhone: one
 * Card list of what it can share, each row with its state in a word, and a
 * way to turn each one on.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import type { StreamHealth } from '$lib/api/client';

const platform = vi.hoisted(() => ({ isIOS: false, isIPad: false }));
vi.mock('$lib/utils/platform', async (original) => ({
	...(await original<object>()),
	get isIOS() {
		return platform.isIOS;
	},
	get isIPad() {
		return platform.isIPad;
	},
}));

const api = vi.hoisted(() => ({
	initiatePairing: vi.fn(),
	getPairingStatus: vi.fn(async () => ({ status: 'pending' })),
	listDevices: vi.fn(async () => ({ devices: [] })),
	pairDeny: vi.fn(async () => {}),
	revokeDevice: vi.fn(async () => {}),
}));
vi.mock('$lib/api/client', async (original) => ({ ...(await original<object>()), ...api }));
vi.mock('$lib/tauri/bridge', async (original) => ({
	...(await original<object>()),
	openExternal: vi.fn(async () => {}),
	openPairDoor: vi.fn(async () => null),
	closePairDoor: vi.fn(async () => {}),
	createPairHandoff: vi.fn(async () => ({ kind: 'no-shell' })),
}));

const perms = vi.hoisted(() => ({
	locationStatus: vi.fn(async (): Promise<string> => 'denied'),
	requestLocation: vi.fn(async () => 'when_in_use'),
	healthStatus: vi.fn(async (): Promise<object | null> => null),
	enableHealth: vi.fn(async () => null),
	micPermission: vi.fn(async (): Promise<string> => 'undetermined'),
	audioStatus: vi.fn(async (): Promise<object | null> => null),
	enableAudio: vi.fn(async () => null),
	sheetStatus: vi.fn(async (_stream: string): Promise<object> => ({ authorized: false })),
	enableSheet: vi.fn(async (_stream: string): Promise<object> => ({ authorized: true })),
	collectSheet: vi.fn(async (_stream: string) => {}),
	openAppSettings: vi.fn(async () => true),
}));
vi.mock('$lib/tauri/devicePermissions', async (original) => ({ ...(await original<object>()), ...perms }));

// The store's own logic, over streams the test sets: `receiving` is the
// real `arriving`, and `arrived` is the store's own method.
const fake = vi.hoisted(() => ({
	streams: [] as StreamHealth[],
	iphone: null as object | null,
	refresh: vi.fn(async () => {}),
	pass: vi.fn(),
	receiving: (..._names: string[]): boolean => false,
	arrived: (_device: 'mac' | 'phone') => null as string | null,
}));
vi.mock('../setup.svelte', async (original) => {
	const real = await original<typeof import('../setup.svelte')>();
	fake.receiving = (...names) => names.some((n) => real.arriving(fake.streams, n));
	fake.arrived = (device) => real.setup.arrived.call(fake as never, device);
	return { ...real, setup: fake };
});

const { default: StepPhone } = await import('./StepPhone.svelte');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? '').replace(/\s+/g, ' ');
const button = (name: string, within: ParentNode = target) =>
	[...within.querySelectorAll('button')].find((b) => b.textContent?.trim() === name) as HTMLButtonElement | undefined;
const screenRows = () =>
	[...target.querySelectorAll('.phone-picture-row')].map((r) => r.textContent?.replace(/\s+/g, ' ').trim());
const row = (title: string) =>
	[...target.querySelectorAll('.phone-row')].find((r) => r.querySelector('.phone-row-title')?.textContent === title) as HTMLElement;
const rowText = (title: string) => (row(title).textContent ?? '').replace(/\s+/g, ' ');
const state = (title: string) => row(title).querySelector('.phone-row-state')?.textContent;

function stream(name: string, over: Partial<StreamHealth> = {}): StreamHealth {
	return { name, status: 'live', count_7d: 3, last_ingest: new Date().toISOString(), ...over } as StreamHealth;
}

async function settle() {
	for (let i = 0; i < 3; i++) await new Promise((r) => setTimeout(r, 0));
	flushSync();
}

async function open(onnext = vi.fn()) {
	mounted = mount(StepPhone, { target, props: { onnext } });
	await settle();
	return onnext;
}

beforeEach(() => {
	vi.clearAllMocks();
	platform.isIOS = false;
	platform.isIPad = false;
	fake.streams = [];
	fake.iphone = null;
	perms.locationStatus.mockResolvedValue('denied');
	perms.healthStatus.mockResolvedValue(null);
	perms.micPermission.mockResolvedValue('undetermined');
	perms.audioStatus.mockResolvedValue(null);
	perms.sheetStatus.mockResolvedValue({ authorized: false });
	perms.enableSheet.mockResolvedValue({ authorized: true });
	perms.openAppSettings.mockResolvedValue(true);
	api.initiatePairing.mockResolvedValue({ source_id: 'tok_1', token: '123456', pair_url: 'http://192.168.1.20:8000/pair' });
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

describe('Connect your phone', () => {
	it('shows the steps and the code, with the phone on the screen it opens on', async () => {
		const onnext = await open();

		expect(text()).toContain('Install Virtues on your iPhone');
		expect(text()).toContain('123456');
		expect(text()).toContain('http://192.168.1.20:8000');
		expect(target.querySelector('.phone-picture')?.textContent).toContain('Connect to an existing server');
		expect(screenRows()).toEqual([]);

		button('Skip for now')!.click();
		expect(fake.pass).toHaveBeenCalledWith('phone');
		expect(onnext).toHaveBeenCalledTimes(1);
	});

	it('once paired, marks a row On only for data the server is receiving', async () => {
		fake.iphone = { id: 'p1' };
		fake.streams = [stream('location_point'), stream('content_photo', { status: 'never', count_7d: 0, last_ingest: null })];
		const onnext = await open();

		expect(text()).toContain('Your iPhone is paired.');
		expect(text()).toContain('Your server is receiving where you go.');
		expect(screenRows()).toEqual(['Location On', 'Health Not yet', 'Microphone Not yet', 'Photos Not yet']);
		expect(api.initiatePairing).not.toHaveBeenCalled();

		button('Continue')!.click();
		expect(fake.pass).toHaveBeenCalledWith('phone', 'continued');
		expect(onnext).toHaveBeenCalledTimes(1);
	});

	it('marks Health On from any of its streams, stalled included', async () => {
		fake.iphone = { id: 'p1' };
		fake.streams = [stream('health_sleep', { status: 'stalled' })];
		await open();

		expect(screenRows()).toContain('Health On');
	});
});

describe('Connect this iPhone', () => {
	beforeEach(() => {
		platform.isIOS = true;
	});

	it('lists what it can share, each with its state, and sends a refusal to Settings', async () => {
		const onnext = await open();

		const rows = [...target.querySelectorAll('.phone-row')];
		expect(rows.map((r) => r.querySelector('.phone-row-title')?.textContent)).toEqual([
			'Location',
			'Health',
			'Microphone',
			'Photo favorites',
			'Contacts',
			'Calendar',
		]);
		expect(rows.map((r) => r.querySelector('.phone-row-state')?.textContent)).toEqual(['Off', 'Off', 'Off', 'Off', 'Off', 'Off']);
		// Location was refused, so its row opens Settings instead of asking.
		expect(row('Location').textContent).toContain('Open Settings');
		expect(row('Health').textContent).toContain('Turn on');
		// What happens to a photo, without naming where it goes (the manual does).
		expect(row('Photo favorites').textContent).toContain('Virtues describes each one so you can search them.');
		expect(target.textContent).not.toMatch(/model provider/i);

		button('Skip for now')!.click();
		expect(fake.pass).toHaveBeenCalledWith('phone');
		expect(onnext).toHaveBeenCalledTimes(1);
	});

	it('turns on Location, then Continue records a Continue', async () => {
		perms.locationStatus.mockResolvedValue('not_determined');
		const onnext = await open();
		expect(button('Continue')).toBeUndefined();

		perms.locationStatus.mockResolvedValue('when_in_use');
		button('Turn on', row('Location'))!.click();
		await settle();

		expect(perms.requestLocation).toHaveBeenCalledTimes(1);
		expect(state('Location')).toBe('On');
		expect(fake.refresh).toHaveBeenCalled();

		button('Continue')!.click();
		expect(fake.pass).toHaveBeenCalledWith('phone', 'continued');
		expect(onnext).toHaveBeenCalledTimes(1);
	});

	it('says Health was asked once iOS has shown its sheet, and On only once data arrives', async () => {
		await open();

		perms.healthStatus.mockResolvedValue({ permission: 'requested' });
		button('Turn on', row('Health'))!.click();
		await settle();

		expect(perms.enableHealth).toHaveBeenCalledTimes(1);
		expect(state('Health')).toBe('Asked');
		expect(row('Health').textContent).toContain('Health readings arrive within a few minutes.');
		expect(button('Turn on', row('Health'))).toBeUndefined();
	});

	it('offers Continue once only Health was asked, before any reading arrives', async () => {
		const onnext = await open();
		expect(button('Continue')).toBeUndefined();

		perms.healthStatus.mockResolvedValue({ permission: 'requested' });
		button('Turn on', row('Health'))!.click();
		await settle();

		expect(fake.streams).toEqual([]);
		button('Continue')!.click();
		expect(fake.pass).toHaveBeenCalledWith('phone', 'continued');
		expect(onnext).toHaveBeenCalledTimes(1);
	});

	it('shows the microphone consent before turning it on', async () => {
		await open();

		button('Turn on', row('Microphone'))!.click();
		flushSync();
		expect(perms.enableAudio).not.toHaveBeenCalled();
		expect(rowText('Microphone')).toContain('everyone in the room');
		expect(rowText('Microphone')).toContain("recording a conversation needs everyone's consent");

		button('Not now', row('Microphone'))!.click();
		flushSync();
		expect(rowText('Microphone')).not.toContain('everyone in the room');

		button('Turn on', row('Microphone'))!.click();
		flushSync();
		perms.micPermission.mockResolvedValue('granted');
		perms.audioStatus.mockResolvedValue({ enabled: true });
		button('Turn the microphone on', row('Microphone'))!.click();
		await settle();

		expect(perms.enableAudio).toHaveBeenCalledTimes(1);
		expect(state('Microphone')).toBe('On');
	});

	it('turns on a sheet stream and starts sending it at once', async () => {
		await open();

		perms.sheetStatus.mockImplementation(async (s: string) => ({ authorized: s === 'photos' }));
		button('Turn on', row('Photo favorites'))!.click();
		await settle();

		expect(perms.enableSheet).toHaveBeenCalledWith('photos');
		expect(perms.collectSheet).toHaveBeenCalledWith('photos');
		expect(state('Photo favorites')).toBe('On');
	});

	it('sends a refused sheet to Settings, and says how when Settings will not open', async () => {
		await open();

		perms.enableSheet.mockResolvedValue({ authorized: false });
		button('Turn on', row('Contacts'))!.click();
		await settle();

		expect(perms.collectSheet).not.toHaveBeenCalled();
		expect(row('Contacts').textContent).toContain('Turn it on in Settings.');

		perms.openAppSettings.mockResolvedValue(false);
		button('Open Settings', row('Contacts'))!.click();
		await settle();

		expect(perms.openAppSettings).toHaveBeenCalledTimes(1);
		expect(target.querySelector('[role="alert"]')?.textContent).toBe('Open the Settings app, then Virtues, to turn it on.');
	});
});
