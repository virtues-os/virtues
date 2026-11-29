/**
 * Setup's first half, before this device has a server: whether it runs here
 * (the markers that outlive a tab and the shell's baked flag), whether the
 * page is the server's own copy, starting over after forgetting a server,
 * joining a server someone already uses, and the dev fake radio.
 *
 * `prePair` reads its markers when the module loads, so each test sets them
 * first and then loads a fresh copy.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const platform = vi.hoisted(() => ({ isTauri: true }));
vi.mock('$lib/utils/platform', () => ({
	get isTauri() {
		return platform.isTauri;
	},
}));

const bridge = vi.hoisted(() => ({ serversOnNetwork: vi.fn(async () => []) }));
vi.mock('$lib/tauri/bridge', () => bridge);

const core = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => core);

const JUST_PAIRED_KEY = 'virtues-just-paired';
const FORGOT_KEY = 'virtues-forgot-server';
const FAKE_PAIRED_KEY = 'virtues-fake-paired';

type Shell = { __VIRTUES_MOBILE__?: boolean; __VIRTUES_PAIRED__?: boolean; __VIRTUES_BOX_URL__?: string };
const shell = () => window as unknown as Shell;

async function load() {
	vi.resetModules();
	return (await import('./prepair.svelte')).prePair;
}

/** Open the page at `search`, as `?radio=fake` and friends arrive. */
function at(search: string) {
	window.history.replaceState(null, '', `/onboarding${search}`);
}

beforeEach(() => {
	platform.isTauri = true;
	localStorage.clear();
	sessionStorage.clear();
	delete shell().__VIRTUES_MOBILE__;
	delete shell().__VIRTUES_PAIRED__;
	delete shell().__VIRTUES_BOX_URL__;
	at('');
	vi.clearAllMocks();
});

afterEach(() => {
	vi.useRealTimers();
});

describe('Whether this device still has to pair', () => {
	it('runs in the app when nothing says the device is paired', async () => {
		expect((await load()).active).toBe(true);
	});

	it('never runs outside the app without the dev fake', async () => {
		platform.isTauri = false;
		expect((await load()).active).toBe(false);
	});

	it("trusts the shell's baked flag, and drops this launch's marker once the flag has caught up", async () => {
		shell().__VIRTUES_PAIRED__ = true;
		localStorage.setItem(JUST_PAIRED_KEY, 'true');
		expect((await load()).active).toBe(false);
		expect(localStorage.getItem(JUST_PAIRED_KEY)).toBeNull();
	});

	it('takes the marker a pairing in this launch left, before the shell bakes the flag', async () => {
		shell().__VIRTUES_PAIRED__ = false;
		localStorage.setItem(JUST_PAIRED_KEY, 'true');
		expect((await load()).active).toBe(false);
	});

	it('runs again after this launch forgot the server, whatever the shell baked', async () => {
		shell().__VIRTUES_PAIRED__ = true;
		sessionStorage.setItem(FORGOT_KEY, '1');
		expect((await load()).active).toBe(true);
	});
});

describe("The server's own copy of the app", () => {
	it('never runs on a page the server serves to a computer', async () => {
		shell().__VIRTUES_BOX_URL__ = window.location.origin;
		expect((await load()).active).toBe(false);
	});

	it('still runs on a phone, which carries its own copy', async () => {
		shell().__VIRTUES_BOX_URL__ = window.location.origin;
		shell().__VIRTUES_MOBILE__ = true;
		expect((await load()).active).toBe(true);
	});

	it('runs where the server is somewhere else', async () => {
		shell().__VIRTUES_BOX_URL__ = 'http://192.168.1.20:8000';
		expect((await load()).active).toBe(true);
	});
});

describe('Starting over', () => {
	it('runs the first half again on this launch, and forgets the address', async () => {
		shell().__VIRTUES_PAIRED__ = true;
		const prePair = await load();
		expect(prePair.active).toBe(false);
		prePair.pairedAt = '192.168.1.20:8000';
		localStorage.setItem(JUST_PAIRED_KEY, 'true');

		prePair.startOver();
		expect(prePair.active).toBe(true);
		expect(prePair.pairedAt).toBeNull();
		expect(sessionStorage.getItem(FORGOT_KEY)).toBe('1');
		expect(localStorage.getItem(JUST_PAIRED_KEY)).toBeNull();
		// A reload in the same launch remembers it.
		expect((await load()).active).toBe(true);
	});

	it('stays off where the page cannot pair', async () => {
		platform.isTauri = false;
		const prePair = await load();
		prePair.startOver();
		expect(prePair.active).toBe(false);
	});

	it('forgets what this device remembered about Setup with the server', async () => {
		shell().__VIRTUES_PAIRED__ = true;
		const prePair = await load();
		localStorage.setItem('virtues-setup:dev-a', JSON.stringify({ passed: ['mac'], continued: ['mac'] }));
		localStorage.setItem('virtues-setup-start-with', 'days');

		prePair.startOver();
		expect(localStorage.getItem('virtues-setup:dev-a')).toBeNull();
		expect(localStorage.getItem('virtues-setup-start-with')).toBeNull();
	});
});

describe('Joining a server someone already uses', () => {
	it('is offered while the device still has to pair, in the app', async () => {
		expect((await load()).canJoinExisting).toBe(true);
	});

	it('is not offered once the device is paired', async () => {
		shell().__VIRTUES_PAIRED__ = true;
		expect((await load()).canJoinExisting).toBe(false);
	});

	it('is not offered in the dev fake, which has no connect page', async () => {
		platform.isTauri = false;
		at('?radio=fake');
		const prePair = await load();
		expect(prePair.active).toBe(true);
		expect(prePair.canJoinExisting).toBe(false);
	});
});

describe('Pairing in the app', () => {
	it('leaves a marker for this launch and clears a forgotten server', async () => {
		sessionStorage.setItem(FORGOT_KEY, '1');
		core.invoke.mockResolvedValue({ paired: true });
		const prePair = await load();

		await prePair.pairByAddress('http://192.168.1.20:8000/', '123 456');
		expect(core.invoke).toHaveBeenCalledWith('plugin:reach|pair', {
			payload: { server: 'http://192.168.1.20:8000/', code: '123456' },
		});
		expect(localStorage.getItem(JUST_PAIRED_KEY)).toBe('true');
		expect(sessionStorage.getItem(FORGOT_KEY)).toBeNull();
		expect(prePair.pairedAt).toBe('192.168.1.20:8000');
		expect(prePair.active).toBe(false);
	});

	it('stays unpaired when the plugin says pairing did not complete', async () => {
		core.invoke.mockResolvedValue({ paired: false });
		const prePair = await load();
		await expect(prePair.pairByAddress('http://192.168.1.20:8000', '123456')).rejects.toThrow('Pairing did not complete.');
		expect(prePair.active).toBe(true);
		expect(localStorage.getItem(JUST_PAIRED_KEY)).toBeNull();
	});
});

describe('The dev fake radio', () => {
	beforeEach(() => {
		platform.isTauri = false;
		vi.useFakeTimers();
	});

	it('finds one server with nearby=diy, pairs with it, and stays paired for the tab', async () => {
		at('?radio=fake&nearby=diy');
		const prePair = await load();
		expect(prePair.active).toBe(true);

		const found = prePair.serversOnNetwork();
		await vi.advanceTimersByTimeAsync(1200);
		expect(await found).toEqual([{ name: 'virtues', origin: 'http://192.168.1.20:8000', claimed: false }]);
		expect(bridge.serversOnNetwork).not.toHaveBeenCalled();

		const pairing = prePair.pairByAddress('http://192.168.1.20:8000', '123456');
		await vi.advanceTimersByTimeAsync(900);
		await pairing;
		expect(core.invoke).not.toHaveBeenCalled();
		expect(sessionStorage.getItem(FAKE_PAIRED_KEY)).toBe('1');
		expect(prePair.pairedAt).toBe('192.168.1.20:8000');
		expect(prePair.active).toBe(false);

		// The flag stays in the tab, so the page needs no query to stay on.
		at('');
		expect((await load()).active).toBe(false);
	});

	it('finds nothing with nearby=none', async () => {
		at('?radio=fake&nearby=none');
		const prePair = await load();
		const found = prePair.serversOnNetwork();
		await vi.advanceTimersByTimeAsync(1200);
		expect(await found).toEqual([]);
	});

	it('turns off with radio=off', async () => {
		at('?radio=fake');
		expect((await load()).active).toBe(true);
		at('?radio=off');
		expect((await load()).active).toBe(false);
	});
});
