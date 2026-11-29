/**
 * The app's Setup gate: a server whose Setup is open sends a device to
 * /onboarding, except a device that joined that Setup and finished its own
 * step, which goes in while the device running Setup finishes it.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest';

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
