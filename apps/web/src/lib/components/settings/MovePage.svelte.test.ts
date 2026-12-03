/**
 * Settings · Move your server. The move is not built yet, so the page says
 * what a move will do, shows a disabled Start a move, and says it is coming
 * soon. These check that pressing the button starts nothing.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

const focus = vi.hoisted(() => ({ openSettingsPage: vi.fn() }));
vi.mock('$lib/settings/focus', () => focus);

// A Settings page shows its link back on the phone only (SettingsPage).
const layout = vi.hoisted(() => ({ mobileLayout: { isMobile: false } }));
vi.mock('$lib/stores/mobileLayout.svelte', () => layout);

const { default: MovePage } = await import('./MovePage.svelte');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const realFetch = globalThis.fetch;
const fetchSpy = vi.fn();

const text = () => (target.textContent ?? '').replace(/\s+/g, ' ');
const button = (label: string) =>
	[...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === label) as HTMLButtonElement | undefined;

beforeEach(() => {
	vi.clearAllMocks();
	layout.mobileLayout.isMobile = false;
	globalThis.fetch = fetchSpy as unknown as typeof fetch;
	target = document.createElement('div');
	document.body.appendChild(target);
	mounted = mount(MovePage, { target });
	flushSync();
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
	globalThis.fetch = realFetch;
});

describe('MovePage', () => {
	it('is titled Move your server, with one lede sentence', () => {
		expect(target.querySelector('h1')?.textContent?.trim()).toBe('Move your server');
		expect(target.querySelector('.lede')?.textContent?.trim()).toBe(
			'Copy your server to another computer, and your devices follow it there.',
		);
	});

	it('describes the move as the plan does', () => {
		expect(text()).toContain('You install Virtues on the new computer');
		expect(text()).toContain('without pairing again');
		expect(text()).toContain('undo brings that copy back');
		expect(text()).toContain('from a laptop to a mini computer, or from one server to another');
	});

	it('shows Start a move disabled, with the quiet line Coming soon.', () => {
		const start = button('Start a move');
		expect(start).toBeDefined();
		expect(start!.disabled).toBe(true);
		expect(text()).toContain('Coming soon.');
	});

	it('starts nothing when Start a move is pressed', () => {
		button('Start a move')!.click();
		flushSync();
		expect(fetchSpy).not.toHaveBeenCalled();
		expect(focus.openSettingsPage).not.toHaveBeenCalled();
	});

	it('has no link back on a computer, where the page bar goes back', () => {
		expect(button('Your server')).toBeUndefined();
	});

	it('goes back to Your server on the phone', () => {
		if (mounted) unmount(mounted);
		layout.mobileLayout.isMobile = true;
		mounted = mount(MovePage, { target });
		flushSync();
		button('Your server')!.click();
		expect(focus.openSettingsPage).toHaveBeenCalledWith('/virtues/system', expect.any(String));
	});

	it('has no counts and no em dashes', () => {
		expect(text()).not.toMatch(/\d/);
		expect(text()).not.toMatch(/—/);
	});
});
