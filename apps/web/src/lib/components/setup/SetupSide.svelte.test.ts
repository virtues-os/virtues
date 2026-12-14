/**
 * Setup's sidebar: the steps from Server to meeting the assistant in three
 * groups, the step on screen marked, earlier steps to go back to with what
 * was said in each, and later steps that can't be entered yet as quiet text.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import type { SetupStep } from './setup.svelte';

const store = vi.hoisted(() => ({ chats: [] as unknown[], accounts: 0 }));
vi.mock('./setup.svelte', () => ({
	setup: {
		get chats() {
			return store.chats;
		},
	},
	SIDE_GROUPS: [
		{ label: 'Set up', ids: ['server', 'look', 'ai'] },
		{ label: 'Bring in your life', ids: ['mac', 'phone', 'more', 'chats'] },
		{ label: '', ids: ['names'] },
	],
}));

vi.mock('$lib/stores/gettingStarted.svelte', () => ({
	gettingStarted: { step: (id: string) => (id === 'connect_world' ? { connected: store.accounts } : null) },
}));

const { default: SetupSide } = await import('./SetupSide.svelte');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;

beforeEach(() => {
	store.chats = [];
	store.accounts = 0;
	target = document.createElement('div');
	document.body.appendChild(target);
	localStorage.setItem('virtues-theme', 'asgard');
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
	localStorage.clear();
});

/** On Your AI, with the steps after it shut until it is done. */
const steps: SetupStep[] = [
	{ id: 'welcome', label: 'Welcome', status: 'done', reachable: true },
	{ id: 'server', label: 'Server', status: 'done', reachable: true },
	{ id: 'look', label: 'Look', status: 'done', reachable: true },
	{ id: 'ai', label: 'Your AI', status: 'open', reachable: true },
	{ id: 'mac', label: 'This Mac', status: 'open', reachable: false },
	{ id: 'phone', label: 'Your phone', status: 'open', reachable: false },
	{ id: 'more', label: 'Your accounts', status: 'open', reachable: false },
	{ id: 'chats', label: 'Your AI chats', status: 'open', reachable: false },
	{ id: 'names', label: 'Meet Sol', status: 'open', reachable: false },
	{ id: 'meet', label: 'Meet yourself', status: 'open', reachable: false },
];

/** On Meet the assistant, with everything before it behind you. */
const atTheEnd: SetupStep[] = steps.map((s) =>
	s.id === 'phone'
		? { ...s, status: 'skipped', reachable: true }
		: s.id === 'names' || s.id === 'meet'
			? { ...s, reachable: s.id === 'names' }
			: { ...s, status: 'done', reachable: true },
);

function open(current: SetupStep['id'], list = steps, ongo = vi.fn()) {
	mounted = mount(SetupSide, { target, props: { steps: list, current, ongo } });
	flushSync();
	return ongo;
}

const row = (id: string) => target.querySelector<HTMLElement>(`[data-step="${id}"] > *`)!;
const said = (id: string) => row(id).querySelector('.side-val')?.textContent ?? '';
const heads = () => [...target.querySelectorAll('.side-head')].map((el) => el.textContent?.replace(/\s+/g, ' ').trim());

describe("Setup's sidebar", () => {
	it('lists Server to meeting the assistant in three groups, and not Welcome or Meet yourself', () => {
		open('ai');
		const labels = [...target.querySelectorAll('.side-label')].map((el) => el.textContent);
		expect(labels).toEqual(['Server', 'Look', 'Your AI', 'This Mac', 'Your phone', 'Your accounts', 'Your AI chats', 'Meet Sol']);
		// Meeting the assistant stands alone, with no heading.
		expect(heads()).toEqual(['Set up 3 of 3', 'Bring in your life']);
	});

	it('marks the step on screen, and says how far along its group is', () => {
		open('look');
		expect(row('look').getAttribute('aria-current')).toBe('step');
		expect(heads()[0]).toBe('Set up 2 of 3');
	});

	it('says beside each earlier step what was said there', () => {
		open('ai');
		expect(said('server')).toBe('Paired');
		expect(said('look')).toBe('Dark');
	});

	it('says what came of the accounts and the chats, and Not now for a step that was skipped', () => {
		store.accounts = 1;
		open('names', atTheEnd);
		expect(said('phone')).toBe('Not now');
		expect(said('more')).toBe('Connected');
		expect(said('chats')).toBe('Requested');
		expect(heads()).toEqual(['Set up', 'Bring in your life']);
	});

	it('says Not now for the accounts when you went on with none connected', () => {
		open('names', atTheEnd);
		expect(said('more')).toBe('Not now');
	});

	it('says the chats were imported once they are in', () => {
		store.chats = [{ provider: 'claude', months: [] }];
		open('names', atTheEnd);
		expect(said('chats')).toBe('Imported');
	});

	it('gives Meet the assistant the ∴ for its icon', () => {
		open('ai');
		expect(row('names').querySelectorAll('svg circle')).toHaveLength(3);
	});

	it('goes back to an earlier step', () => {
		const ongo = open('names', atTheEnd);
		(row('more') as HTMLButtonElement).click();
		expect(ongo).toHaveBeenCalledWith('more');
	});

	it('shows a later step that cannot be entered yet as quiet text, not a button', () => {
		open('ai');
		for (const id of ['mac', 'names']) {
			expect(row(id).tagName).toBe('SPAN');
			expect(row(id).classList.contains('is-later')).toBe(true);
		}
	});

	it('goes forward into a later step that can already be entered', () => {
		const list = steps.map((s) => (s.id === 'mac' ? { ...s, reachable: true } : s));
		const ongo = open('ai', list);
		(row('mac') as HTMLButtonElement).click();
		expect(ongo).toHaveBeenCalledWith('mac');
	});

	it('offers the foot row, for switching paths', () => {
		const onclick = vi.fn();
		mounted = mount(SetupSide, {
			target,
			props: { steps, current: 'server', ongo: vi.fn(), foot: { label: 'Connect to my server instead', icon: 'mynaui:link', onclick } },
		});
		flushSync();
		const foot = target.querySelector<HTMLButtonElement>('.side-foot')!;
		expect(foot.textContent).toContain('Connect to my server instead');
		foot.click();
		expect(onclick).toHaveBeenCalled();
	});
});
