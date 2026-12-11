/**
 * The app's Setup gate: a server whose Setup is open sends a device to
 * /onboarding, except a device that joined that Setup and finished its own
 * step, which goes in while the device running Setup finishes it.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('$lib/boxApi', () => ({ boxBelowFloor: async () => false }));
vi.mock('$lib/stores/setupState.svelte', () => ({ setupStateStore: { seed: () => {} } }));
vi.mock('$lib/stores/sidebarDoors.svelte', () => ({ sidebarDoors: { seed: () => {} } }));
vi.mock('$lib/stores/units.svelte', () => ({ units: { seed: () => {} } }));
vi.mock('$lib/perf/startup', () => ({ markStartup: () => {} }));

const { load } = await import('./+layout');
const { readMemory, writeMemory } = await import('$lib/components/setup/memory');

const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });
function server(onboarding_status: string) {
	return (async (input: string) => {
		if (input === '/auth/session') return json({ user: { id: 'u', device_id: 'dev-phone' } });
		if (input === '/api/setup/state') return json({ onboarding_status, onboarding_complete: false });
		if (input === '/api/profile') return json({ preferred_name: 'Nick' });
		throw new Error(`unexpected ${input}`);
	}) as unknown as typeof fetch;
}

async function run(fetch: typeof globalThis.fetch, loadFn: typeof load = load) {
	try {
		return { data: await (loadFn as (e: unknown) => Promise<unknown>)({ fetch, url: new URL('http://localhost/chat') }) };
	} catch (e) {
		return { thrown: e };
	}
}

beforeEach(() => localStorage.clear());

describe("the app's Setup gate", () => {
	it('sends a device to Setup while the server has it open', async () => {
		expect((await run(server('onboarding'))).thrown).toMatchObject({ status: 303, location: '/onboarding' });
	});

	it('lets in a joining device that finished its own step', async () => {
		writeMemory('dev-phone', { ...readMemory('dev-phone'), joined: true, joinedDone: true });
		expect((await run(server('onboarding'))).data).toMatchObject({ preferredName: 'Nick' });
	});

	it("does not let in a device on another pairing's record", async () => {
		writeMemory('dev-old', { ...readMemory('dev-old'), joined: true, joinedDone: true });
		expect((await run(server('onboarding'))).thrown).toMatchObject({ location: '/onboarding' });
	});

	it('lets everyone in once Setup is closed', async () => {
		expect((await run(server('active'))).data).toMatchObject({ preferredName: 'Nick' });
	});
});

/** `server('active')`, with the session answering after `ms`, or never
 *  (`null`). `failFirst` makes the first session request throw. */
function slowSession(ms: number | null, failFirst = false) {
	const base = server('active');
	let tries = 0;
	return (async (input: string) => {
		if (input === '/auth/session') {
			if (failFirst && tries++ === 0) throw new TypeError('Load failed');
			if (ms === null) return new Promise<Response>(() => {});
			await new Promise((r) => setTimeout(r, ms));
		}
		return base(input);
	}) as unknown as typeof fetch;
}

const shell = window as unknown as { __VIRTUES_MOBILE__?: boolean };
const verified = () => localStorage.getItem('virtues-install-verified');

describe("the phone's wait for its server", () => {
	// A fresh copy of the layout per test: it remembers, for the life of the
	// page, whether it has shown the shell yet.
	let freshLoad: typeof load;
	beforeEach(async () => {
		vi.resetModules();
		freshLoad = (await import('./+layout')).load;
		vi.useFakeTimers();
	});
	afterEach(() => {
		vi.useRealTimers();
		delete shell.__VIRTUES_MOBILE__;
	});

	/** Run the load and report whether it has finished after `ms`. */
	async function runFor(fetch: typeof globalThis.fetch, ms: number) {
		let done = false;
		const result = run(fetch, freshLoad).finally(() => (done = true));
		await vi.advanceTimersByTimeAsync(ms);
		return { done, result };
	}

	it('opens /reconnect when the server does not answer in 8 s', async () => {
		shell.__VIRTUES_MOBILE__ = true;
		const early = await runFor(slowSession(null), 7_900);
		expect(early.done).toBe(false);
		await vi.advanceTimersByTimeAsync(100);
		expect((await early.result).thrown).toMatchObject({ status: 303, location: '/reconnect' });
	});

	it('counts the retry inside the same 8 s', async () => {
		shell.__VIRTUES_MOBILE__ = true;
		const { done, result } = await runFor(slowSession(null, true), 8_000);
		expect(done).toBe(true);
		expect((await result).thrown).toMatchObject({ location: '/reconnect' });
	});

	it('opens the app when a slow server answers in time', async () => {
		shell.__VIRTUES_MOBILE__ = true;
		const { result } = await runFor(slowSession(3_000), 3_000);
		expect((await result).data).toMatchObject({ preferredName: 'Nick' });
	});

	it('keeps the shell when a later run misses the deadline', async () => {
		// A page change re-runs this load. Sending the phone to /reconnect then
		// would throw away the page being opened over one slow moment.
		shell.__VIRTUES_MOBILE__ = true;
		expect((await run(server('active'), freshLoad)).data).toMatchObject({ preferredName: 'Nick' });
		const later = await runFor(slowSession(null), 8_000);
		expect(later.done).toBe(true);
		expect((await later.result).data).toMatchObject({ session: null });
	});

	it('marks the install once the phone has a session', async () => {
		// The launch page waits for its probe on an install without this mark,
		// so a launch that reached the app another way still has to set it.
		shell.__VIRTUES_MOBILE__ = true;
		await run(server('active'), freshLoad);
		expect(verified()).toBe('true');
	});

	it('does not mark an install whose server did not answer', async () => {
		shell.__VIRTUES_MOBILE__ = true;
		await (await runFor(slowSession(null), 8_000)).result;
		expect(verified()).toBeNull();
	});

	it('leaves other shells waiting as before', async () => {
		const { done, result } = await runFor(slowSession(20_000), 20_000);
		expect(done).toBe(true);
		expect((await result).data).toMatchObject({ preferredName: 'Nick' });
		expect(verified()).toBeNull();
	});
});
