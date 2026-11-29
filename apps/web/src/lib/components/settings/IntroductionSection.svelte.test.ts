/**
 * Settings' "Run the introduction again": steps set aside come back, the
 * server's Setup opens again, and Setup is asked to walk every step
 * (`?replay`), which is what the section's sentence promises.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount } from 'svelte';

const nav = vi.hoisted(() => ({ goto: vi.fn(async (_to: string) => {}) }));
vi.mock('$app/navigation', () => nav);
const client = vi.hoisted(() => ({
	getGettingStarted: vi.fn(async () => ({ steps: [{ id: 'connect_world', status: 'skipped' }, { id: 'introductions', status: 'done' }] })),
	skipGettingStartedStep: vi.fn(async (_id: string, _skipped: boolean) => {}),
	skipOnboarding: vi.fn(async (_skipped: boolean) => {}),
}));
vi.mock('$lib/api/client', () => client);

const { default: IntroductionSection } = await import('./IntroductionSection.svelte');

beforeEach(() => vi.clearAllMocks());

describe('running the introduction again', () => {
	it('promises the steps the walk shows, and opens Setup to walk all of them', async () => {
		const target = document.createElement('div');
		mount(IntroductionSection, { target });
		flushSync();
		expect(target.textContent).toContain(
			'your names, your AI, your devices, your other AI chats and your other accounts',
		);

		target.querySelector('button')!.click();
		await vi.waitFor(() => expect(nav.goto).toHaveBeenCalledWith('/onboarding/welcome?replay'));
		expect(client.skipGettingStartedStep).toHaveBeenCalledWith('connect_world', false);
		expect(client.skipGettingStartedStep).toHaveBeenCalledTimes(1);
		expect(client.skipOnboarding).toHaveBeenCalledWith(false);
	});
});
