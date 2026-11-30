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

async function run(fetch: typeof globalThis.fetch) {
	try {
		return { data: await (load as (e: unknown) => Promise<unknown>)({ fetch, url: new URL('http://localhost/chat') }) };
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

describe("the phone's wait for its server", () => {
	beforeEach(() => vi.useFakeTimers());
	afterEach(() => {
		vi.useRealTimers();
		delete shell.__VIRTUES_MOBILE__;
	});

	/** Run the load and report whether it has finished after `ms`. */
	async function runFor(fetch: typeof globalThis.fetch, ms: number) {
		let done = false;
		const result = run(fetch).finally(() => (done = true));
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

	it('leaves other shells waiting as before', async () => {
		const { done, result } = await runFor(slowSession(20_000), 20_000);
		expect(done).toBe(true);
		expect((await result).data).toMatchObject({ preferredName: 'Nick' });
	});
});
