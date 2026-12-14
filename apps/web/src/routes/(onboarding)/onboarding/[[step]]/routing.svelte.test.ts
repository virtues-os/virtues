/**
 * Where /onboarding sends a person: bare /onboarding, the step after this
 * one, a step in the URL that can't be shown, and the close bounced back by
 * the app's gate. The routing
 * decisions live in ./routing.ts, so the page is not mounted; they are read
 * against the real Setup store, fed invented server rows.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { GettingStartedStep } from '$lib/api/client';

vi.mock('$lib/utils/platform', () => ({ isIOS: false, isIPad: false, isMacOS: true, isPhoneBrowser: false }));
vi.mock('$lib/components/setup/prepair.svelte', () => ({ prePair: { active: false } }));

const serverSteps = new Map<string, Partial<GettingStartedStep>>();
vi.mock('$lib/stores/gettingStarted.svelte', () => ({
	gettingStarted: {
		unsupported: false,
		step: (id: string) => serverSteps.get(id) ?? null,
		refresh: async () => {},
	},
}));
vi.mock('$lib/api/client', () => ({
	ApiError: class ApiError extends Error {},
	getProfile: async () => ({ preferred_name: 'Nick' }),
	getAssistantProfile: async () => ({ assistant_name: 'Sol' }),
	getStreamHealth: async () => [],
	listDevices: async () => ({ devices: [] }),
	getChatHistory: async () => [],
	updateProfile: async () => ({}),
}));

const { setup } = await import('$lib/components/setup/setup.svelte');
const { bounceTarget, isBounceBack, nextStep, redirectFor, serverAnswered, startAt } = await import('./routing');

/** Where the page's `$effect` sends the step `param` in the URL. */
function redirectFrom(param: string) {
	const current = setup.steps.find((s) => s.id === param) ?? null;
	return redirectFor(param, current, setup.resumeAt);
}

beforeEach(async () => {
	localStorage.clear();
	setup.passedSteps = [];
	setup.continuedSteps = [];
	setup.chats = [];
	serverSteps.clear();
	serverSteps.set('introductions', { status: 'open' });
	serverSteps.set('connect_ai', { status: 'open' });
	serverSteps.set('connect_world', { status: 'open' });
	await setup.refresh();
});

/** Everything required behind them, and Connections done. */
function requiredDone() {
	setup.pass('welcome');
	serverSteps.set('introductions', { status: 'done' });
	serverSteps.set('connect_ai', { status: 'done' });
	serverSteps.set('connect_world', { status: 'done', acknowledged: true });
}

describe('bare /onboarding', () => {
	it('goes to the first step still open', () => {
		expect(startAt(setup.resumeAt)).toEqual({ to: '/onboarding/welcome' });
		setup.pass('welcome');
		expect(startAt(setup.resumeAt)).toEqual({ to: '/onboarding/look' });
	});

	it('goes to the first step set aside once nothing is open', () => {
		requiredDone();
		setup.pass('mac', 'continued');
		setup.pass('phone');
		setup.pass('meet');
		expect(setup.steps.some((s) => s.status === 'open')).toBe(false);
		expect(startAt(setup.resumeAt)).toEqual({ to: '/onboarding/phone' });
	});

	it('closes Setup when every step is done', () => {
		requiredDone();
		setup.pass('mac', 'continued');
		setup.pass('phone', 'continued');
		setup.pass('chats', 'continued');
		setup.pass('meet');
		expect(startAt(setup.resumeAt)).toBe('finish');
	});
});

describe('the step after this one', () => {
	it('passes over steps already done', () => {
		requiredDone();
		setup.pass('mac', 'continued');
		expect(nextStep(setup.steps, 'welcome', false)).toBe('phone');
		setup.pass('phone', 'continued');
		setup.pass('chats', 'continued');
		expect(nextStep(setup.steps, 'phone', false)).toBe('meet');
		setup.pass('meet');
		expect(nextStep(setup.steps, 'chats', false)).toBeNull();
	});

	it('walks every step again, done or not, when Settings asks for it, all but Server', () => {
		requiredDone();
		for (const id of ['mac', 'phone', 'chats'] as const) setup.pass(id, 'continued');
		setup.pass('meet');
		const walk: string[] = [];
		let at: ReturnType<typeof nextStep> = 'welcome';
		while ((at = nextStep(setup.steps, at, true))) walk.push(at);
		expect(walk).toEqual(['look', 'ai', 'mac', 'phone', 'more', 'chats', 'names', 'meet']);
	});
});

describe('a step in the URL', () => {
	it('stays on a step that can be entered', () => {
		expect(redirectFrom('welcome')).toBeNull();
		setup.pass('welcome');
		expect(redirectFrom('look')).toBeNull();
	});

	it('sends a step that cannot be entered yet to where Setup stands', () => {
		setup.pass('welcome');
		expect(redirectFrom('mac')).toBe('/onboarding/look');
		expect(redirectFrom('names')).toBe('/onboarding/look');
		expect(redirectFrom('meet')).toBe('/onboarding/look');
	});

	it('sends an unknown step to bare /onboarding, which begins where Setup stands', () => {
		expect(redirectFrom('nowhere')).toBe('/onboarding');
	});

	it('leaves bare /onboarding to its own start', () => {
		expect(redirectFor(null, null, setup.resumeAt)).toBeNull();
	});
});

describe('a bounce back from the app', () => {
	const nav = (type: string, path: string | null) => ({ type, to: path ? { url: new URL(path, 'http://box.test') } : null });

	it('is a navigation into /onboarding while Setup closes', () => {
		expect(isBounceBack(true, nav('goto', '/onboarding'))).toBe(true);
		expect(isBounceBack(true, nav('goto', '/onboarding/meet'))).toBe(true);
	});

	it('is not one when Setup is not closing, when going back, or when leaving', () => {
		expect(isBounceBack(false, nav('goto', '/onboarding'))).toBe(false);
		expect(isBounceBack(true, nav('popstate', '/onboarding'))).toBe(false);
		expect(isBounceBack(true, nav('goto', '/chat'))).toBe(false);
		expect(isBounceBack(true, nav('goto', null))).toBe(false);
	});

	it('stands on the step still open, and never closes again', () => {
		setup.pass('welcome');
		expect(bounceTarget(null, setup.resumeAt)).toBe('/onboarding/look');
		// Landed on a step: stay there.
		expect(bounceTarget('meet', setup.resumeAt)).toBeNull();
		// Nothing open: stay, rather than close and bounce again.
		expect(bounceTarget(null, null)).toBeNull();
	});
});

describe('whether the server answered', () => {
	it('answered with its state, or by being too old to have one', () => {
		expect(serverAnswered({ loaded: true, state: {}, unsupported: false })).toBe(true);
		expect(serverAnswered({ loaded: true, state: null, unsupported: true })).toBe(true);
	});

	it('did not answer when the read failed or never finished', () => {
		expect(serverAnswered({ loaded: true, state: null, unsupported: false })).toBe(false);
		expect(serverAnswered({ loaded: false, state: null, unsupported: false })).toBe(false);
	});
});
