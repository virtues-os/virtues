/**
 * The bar along the top of Setup's sheet: back and forward between steps,
 * and "Setup / <step>", whose "Setup" opens the list of every step.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import type { SetupStep } from './setup.svelte';

const store = vi.hoisted(() => ({
	startWith: 'threads' as string | null,
	profile: { preferred_name: 'Nick', home_city: 'Portland' } as Record<string, string> | null,
	continuedIds: [] as string[],
	passedIds: [] as string[],
	chats: [] as { provider: string; months: { month: string; messages: number }[] }[],
}));
vi.mock('./setup.svelte', () => ({
	setup: {
		get startWith() {
			return store.startWith;
		},
		get profile() {
			return store.profile;
		},
		get chats() {
			return store.chats;
		},
		continued: (id: string) => store.continuedIds.includes(id),
		passed: (id: string) => store.passedIds.includes(id),
	},
}));

const { default: SetupBar } = await import('./SetupBar.svelte');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;

beforeEach(() => {
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

const steps: SetupStep[] = [
	{ id: 'welcome', label: 'Welcome', status: 'done', reachable: true },
	{ id: 'server', label: 'Server', status: 'done', reachable: true },
	{ id: 'names', label: 'You', status: 'open', reachable: true },
	{ id: 'ai', label: 'Your AI', status: 'open', reachable: false },
];

function open(current: SetupStep['id'], ongo = vi.fn()) {
	mounted = mount(SetupBar, { target, props: { steps, current, ongo } });
	flushSync();
	return ongo;
}

const button = (label: RegExp) =>
	[...document.querySelectorAll<HTMLButtonElement>('button')].find((b) => label.test(b.getAttribute('aria-label') ?? b.textContent ?? ''));

describe('the Setup bar', () => {
	it('names the step on screen after "Setup"', () => {
		open('names');
		expect(target.querySelector('[aria-current="page"]')?.textContent).toBe('You');
	});

	it('goes back to the step before', () => {
		const ongo = open('names');
		button(/^Back to Server$/)!.click();
		expect(ongo).toHaveBeenCalledWith('server');
	});

	it('cannot go forward into a step that cannot be entered yet', () => {
		open('names');
		expect(button(/^Forward$/)!.disabled).toBe(true);
	});

	it('cannot go back from the first step', () => {
		open('welcome');
		expect(button(/^Back$/)!.disabled).toBe(true);
	});

	it('opens the list of steps, with earlier steps to go back to and later ones quiet', async () => {
		const ongo = open('names');
		button(/^Setup$/)!.click();
		flushSync();
		const items = [...document.querySelectorAll<HTMLElement>('#setup-steps > li > *')];
		expect(items.map((el) => el.firstElementChild?.textContent)).toEqual(['Welcome', 'Server', 'You', 'Your AI']);
		expect(items[2].getAttribute('aria-current')).toBe('step');
		expect(items[3].tagName).toBe('SPAN');
		expect(document.querySelector('[role="menu"], [role="menuitem"]')).toBeNull();
		(items[1] as HTMLButtonElement).click();
		expect(ongo).toHaveBeenCalledWith('server');
		// Choosing a step closes the list. Let its exit run out before the
		// bar unmounts, or the cancelled animation rejects.
		flushSync();
		await new Promise((r) => setTimeout(r, 300));
	});

	it("says under each earlier step what was chosen there, in the person's words", async () => {
		const later: SetupStep[] = [
			{ id: 'welcome', label: 'Welcome', status: 'done', reachable: true },
			{ id: 'names', label: 'You', status: 'done', reachable: true },
			{ id: 'mac', label: 'Your Mac', status: 'skipped', reachable: true },
			{ id: 'more', label: 'Connections', status: 'done', reachable: true },
			{ id: 'meet', label: 'Meet yourself', status: 'open', reachable: true },
		];
		// Connections settled by Skip reads as set aside, not connected.
		store.passedIds = ['more'];
		mounted = mount(SetupBar, { target, props: { steps: later, current: 'meet', ongo: vi.fn() } });
		flushSync();
		button(/^Setup$/)!.click();
		flushSync();
		const said = () => [...document.querySelectorAll('#setup-steps .setup-step-said')].map((el) => el.textContent);
		expect(said()).toEqual(['A second brain that fills itself', 'Nick, Portland', 'Not now', 'Not now']);
		button(/^Setup$/)!.click();
		flushSync();
		store.passedIds = [];
		await new Promise((r) => setTimeout(r, 300));
	});

	async function saidFor(later: SetupStep[]): Promise<(string | null)[]> {
		mounted = mount(SetupBar, { target, props: { steps: later, current: 'meet', ongo: vi.fn() } });
		flushSync();
		button(/^Setup$/)!.click();
		flushSync();
		const words = [...document.querySelectorAll('#setup-steps .setup-step-said')].map((el) => el.textContent);
		button(/^Setup$/)!.click();
		flushSync();
		await new Promise((r) => setTimeout(r, 300));
		return words;
	}

	it('says Paired, Imported and Connected for the steps that did them', async () => {
		store.continuedIds = ['more'];
		store.passedIds = ['more'];
		store.chats = [{ provider: 'claude', months: [{ month: '2026-10', messages: 4 }] }];
		const words = await saidFor([
			{ id: 'server', label: 'Server', status: 'done', reachable: true },
			{ id: 'ai', label: 'Your AI', status: 'done', reachable: true },
			{ id: 'mac', label: 'Your Mac', status: 'done', reachable: true },
			{ id: 'phone', label: 'Your phone', status: 'done', reachable: true },
			{ id: 'chats', label: 'Chats', status: 'done', reachable: true },
			{ id: 'more', label: 'Connections', status: 'done', reachable: true },
			{ id: 'meet', label: 'Meet yourself', status: 'open', reachable: true },
		]);
		expect(words).toEqual(['Paired', 'Connected', 'Connected', 'Paired', 'Imported', 'Connected']);
		store.continuedIds = [];
		store.passedIds = [];
		store.chats = [];
	});

	it('says Export requested for Chats left by Continue with nothing imported yet', async () => {
		store.continuedIds = ['chats'];
		store.passedIds = ['chats'];
		const words = await saidFor([
			{ id: 'chats', label: 'Chats', status: 'done', reachable: true },
			{ id: 'meet', label: 'Meet yourself', status: 'open', reachable: true },
		]);
		expect(words).toEqual(['Export requested']);
		store.continuedIds = [];
		store.passedIds = [];
	});

	it('goes forward into a later step that can already be entered', () => {
		const open: SetupStep[] = steps.map((s) => (s.id === 'ai' ? { ...s, reachable: true } : s));
		const ongo = vi.fn();
		mounted = mount(SetupBar, { target, props: { steps: open, current: 'names', ongo } });
		flushSync();
		button(/^Forward to Your AI$/)!.click();
		expect(ongo).toHaveBeenCalledWith('ai');
	});
});
