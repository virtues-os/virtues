/**
 * The (onboarding) gate: only a real rejection sends a device to pairing,
 * and a server below this app's floor goes to "Your server needs an update"
 * before Setup starts, as the app's own gate does.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest';

const prepair = vi.hoisted(() => ({ prePair: { active: false } }));
vi.mock('$lib/components/setup/prepair.svelte', () => prepair);
const box = vi.hoisted(() => ({ boxBelowFloor: vi.fn(async (_f?: unknown) => false) }));
vi.mock('$lib/boxApi', () => box);

const { load } = await import('./+layout');

const answering = (session: Response) =>
	(async (input: string) => {
		if (input === '/auth/session') return session;
		throw new Error(`unexpected ${input}`);
	}) as unknown as typeof fetch;
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });

async function run(fetch: typeof globalThis.fetch) {
	try {
		return { data: await (load as (e: unknown) => Promise<unknown>)({ fetch, url: new URL('http://localhost/onboarding') }) };
	} catch (e) {
		return { thrown: e };
	}
}

beforeEach(() => {
	prepair.prePair.active = false;
	box.boxBelowFloor.mockReset();
	box.boxBelowFloor.mockResolvedValue(false);
});

describe('the onboarding gate', () => {
	it('opens Setup for a paired device on a server new enough', async () => {
		const r = await run(answering(json({ user: { id: 'u', device_id: 'dev-a' } })));
		expect(r.data).toMatchObject({ session: { user: { device_id: 'dev-a' } } });
	});

	it('sends a server below the floor to the update screen before Setup starts', async () => {
		box.boxBelowFloor.mockResolvedValue(true);
		const r = await run(answering(json({ user: { id: 'u', device_id: 'dev-a' } })));
		expect(r.thrown).toMatchObject({ status: 303, location: '/server-update' });
	});

	it('sends an unpaired device to pairing, whatever its server reports', async () => {
		box.boxBelowFloor.mockResolvedValue(true);
		const r = await run(answering(json({ error: 'unauthorized' }, 401)));
		expect(r.thrown).toMatchObject({ status: 303, location: '/pair' });
	});

	it('asks nothing before this device has a server', async () => {
		prepair.prePair.active = true;
		const r = await run(answering(json({})));
		expect(r.data).toEqual({ session: null });
		expect(box.boxBelowFloor).not.toHaveBeenCalled();
	});
});
