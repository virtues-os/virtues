/**
 * Settings › Devices › Start over: once the server has unpaired every
 * device, this one also forgets what it remembered about Setup, so the
 * Setup that follows starts clean here.
 */

import { describe, expect, it, vi } from 'vitest';
import { flushSync, mount } from 'svelte';

const client = vi.hoisted(() => ({ reopenOnboarding: vi.fn(async () => {}) }));
vi.mock('$lib/api/client', () => client);

const { default: ReopenSection } = await import('./ReopenSection.svelte');
const { readMemory, writeMemory } = await import('$lib/components/setup/memory');

const button = (target: HTMLElement, name: string) =>
	[...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === name) as HTMLButtonElement;

describe('Start over', () => {
	it("forgets this device's Setup memory once the server has unpaired everything", async () => {
		writeMemory('dev-mac', { ...readMemory('dev-mac'), passed: ['mac', 'meet'], continued: ['mac'] });
		localStorage.setItem('virtues-setup-start-with', 'days');
		const reload = vi.fn();
		Object.defineProperty(window, 'location', { value: { ...window.location, reload }, configurable: true });

		const target = document.createElement('div');
		mount(ReopenSection, { target });
		flushSync();
		button(target, 'Put this server back into setup').click();
		flushSync();
		button(target, 'Unpair everything').click();

		await vi.waitFor(() => expect(reload).toHaveBeenCalled());
		expect(client.reopenOnboarding).toHaveBeenCalledTimes(1);
		expect(readMemory('dev-mac').passed).toEqual([]);
		expect(localStorage.getItem('virtues-setup-start-with')).toBeNull();
	});
});
