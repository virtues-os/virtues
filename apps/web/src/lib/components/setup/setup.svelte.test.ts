/**
 * Setup's order and where each step stands, read off invented server rows,
 * what this device remembers per pairing, and the old address of a renamed
 * step.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { GettingStartedStep, StreamHealth } from '$lib/api/client';

vi.mock('$lib/utils/platform', () => ({ isIOS: false, isIPad: false, isMacOS: true, isPhoneBrowser: false }));
const prepair = vi.hoisted(() => ({ prePair: { active: false } }));
vi.mock('./prepair.svelte', () => prepair);

const serverSteps = new Map<string, Partial<GettingStartedStep>>();
const gs = vi.hoisted(() => ({ unsupported: false }));
vi.mock('$lib/stores/gettingStarted.svelte', () => ({
	gettingStarted: {
		get unsupported() {
			return gs.unsupported;
		},
		step: (id: string) => serverSteps.get(id) ?? null,
		refresh: async () => {},
	},
}));

let streams: StreamHealth[] = [];
/** The server's device list; `is_current` names this device's pairing. */
let devices: { id: string; kind: string; is_current: boolean }[] = [];
const client = vi.hoisted(() => ({
	ApiError: class ApiError extends Error {
		constructor(
			readonly status: number,
			message: string,
		) {
			super(message);
		}
	},
	updateProfile: vi.fn(async (_: unknown): Promise<unknown> => ({})),
}));
vi.mock('$lib/api/client', () => ({
	ApiError: client.ApiError,
	getProfile: async () => ({ preferred_name: 'Nick' }),
	getAssistantProfile: async () => ({ assistant_name: 'Sol' }),
	getStreamHealth: async () => streams,
	listDevices: async () => ({ devices }),
	getChatHistory: async () => [],
	updateProfile: client.updateProfile,
}));

const { setup, orderFor, ORDER, SIDE_GROUPS, renamedStep, joinsSetup } = await import('./setup.svelte');

function stream(name: string): StreamHealth {
	return { name, status: 'live', count_7d: 1 } as StreamHealth;
}

beforeEach(async () => {
	setup.forget();
	localStorage.clear();
	setup.chats = [];
	devices = [];
	gs.unsupported = false;
	serverSteps.clear();
	serverSteps.set('introductions', { status: 'open' });
	serverSteps.set('connect_ai', { status: 'open' });
	serverSteps.set('connect_world', { status: 'open' });
	streams = [];
	await setup.refresh();
});

describe('the order', () => {
	it('connects AI before any device, puts the device in hand first, and meets the assistant just before Meet yourself', () => {
		expect(orderFor(false)).toEqual(['welcome', 'server', 'look', 'ai', 'mac', 'phone', 'more', 'chats', 'names', 'meet']);
		expect(orderFor(true)).toEqual(['welcome', 'server', 'look', 'ai', 'phone', 'mac', 'more', 'chats', 'names', 'meet']);
		expect(ORDER).toEqual(orderFor(false));
		expect(setup.steps.at(-1)).toMatchObject({ id: 'meet', label: 'Meet yourself' });
	});

	it('lists Server to meeting the assistant in the sidebar, in three groups', () => {
		expect(SIDE_GROUPS.map((g) => [g.label, g.ids])).toEqual([
			['Set up', ['server', 'look', 'ai']],
			['Bring in your life', ['mac', 'phone', 'more', 'chats']],
			['', ['names']],
		]);
	});

	it('names the steps in the progress list', () => {
		expect(setup.steps.map((s) => s.label)).toEqual([
			'Welcome',
			'Server',
			'Look',
			'Your AI',
			'This Mac',
			'Your phone',
			'Your accounts',
			'Your AI chats',
			'Meet Sol',
			'Meet yourself',
		]);
	});
});

describe('a renamed step', () => {
	it('sends the subscription step to Your AI', () => {
		expect(renamedStep('subscription')).toBe('ai');
		expect(renamedStep('ai')).toBeNull();
		expect(renamedStep('names')).toBeNull();
		expect(renamedStep('constructor')).toBeNull();
		expect(renamedStep(undefined)).toBeNull();
	});

	it('redirects /onboarding/subscription to /onboarding/ai, keeping the query', async () => {
		const { load } = await import('../../../routes/(onboarding)/onboarding/[[step]]/+page');
		const run = (step: string | undefined, search = '') =>
			(load as (e: unknown) => unknown)({ params: { step }, url: new URL(`http://localhost/onboarding${search}`) });
		let thrown: unknown;
		try {
			run('subscription', '?paired');
		} catch (e) {
			thrown = e;
		}
		expect(thrown).toMatchObject({ status: 308, location: '/onboarding/ai?paired' });
		expect(run('ai')).toBeUndefined();
		expect(run(undefined)).toBeUndefined();
	});
});

describe('where each step stands', () => {
	it('opens a new server on Welcome', () => {
		expect(setup.status('welcome')).toBe('open');
		expect(setup.resumeAt).toBe('welcome');
	});

	it('lists Welcome first, and keeps it reachable once it is behind them', () => {
		const welcome = () => setup.steps[0];
		expect(welcome()).toMatchObject({ id: 'welcome', label: 'Welcome', status: 'open', reachable: true });

		setup.pass('welcome');
		expect(welcome()).toMatchObject({ id: 'welcome', status: 'done', reachable: true });
		expect(setup.resumeAt).toBe('look');
	});

	it('counts Welcome done on a device that joins a Setup under way', () => {
		expect(setup.status('welcome')).toBe('open');
		setup.arrive(true);
		expect(setup.status('welcome')).toBe('done');
	});

	it('is past fresh once a device is sending, though the assistant is not met yet', async () => {
		expect(setup.fresh).toBe(true);
		streams = [stream('communication_message')];
		await setup.refresh();
		expect(setup.fresh).toBe(false);
		expect(setup.status('welcome')).toBe('done');
	});

	it('resumes a server past fresh at its step, with Welcome still listed to go back to', () => {
		serverSteps.set('introductions', { status: 'done' });
		expect(setup.fresh).toBe(false);
		expect(setup.steps[0]).toMatchObject({ id: 'welcome', status: 'done', reachable: true });
		expect(setup.resumeAt).toBe('look');
		setup.pass('look', 'continued');
		expect(setup.resumeAt).toBe('ai');
	});

	it('counts Look done once this device moved past it, or once a device is in', () => {
		expect(setup.status('look')).toBe('open');
		setup.pass('look', 'continued');
		expect(setup.status('look')).toBe('done');
	});

	it('counts the Mac done once what it sends arrives, and set aside once passed', async () => {
		setup.pass('welcome');
		expect(setup.status('mac')).toBe('open');
		setup.pass('mac');
		expect(setup.status('mac')).toBe('skipped');
		streams = [stream('communication_message')];
		await setup.refresh();
		expect(setup.status('mac')).toBe('done');
		expect(setup.arrived('mac')).toBe('Your server is receiving your messages.');
	});

	it('counts a device left by Continue done before its first rows land, and stores it', () => {
		setup.pass('mac', 'continued');
		expect(setup.status('mac')).toBe('done');
		expect(setup.continued('mac')).toBe(true);
		// No device list names this device here, so it is the unpaired record.
		expect(JSON.parse(localStorage.getItem('virtues-setup:unpaired') ?? '{}')).toMatchObject({
			passed: ['mac'],
			continued: ['mac'],
		});

		// A Skip is not a Continue.
		setup.pass('phone');
		expect(setup.status('phone')).toBe('skipped');
		expect(setup.continued('phone')).toBe(false);
	});

	it('counts Chats done once chats arrive, or once left by Continue, and set aside by a Skip', () => {
		expect(setup.status('chats')).toBe('open');
		setup.pass('chats');
		expect(setup.status('chats')).toBe('skipped');
		setup.pass('chats', 'continued');
		expect(setup.status('chats')).toBe('done');

		setup.passedSteps = [];
		setup.continuedSteps = [];
		setup.chats = [{ provider: 'claude', months: [{ month: '2026-10', messages: 1 }] }];
		expect(setup.status('chats')).toBe('done');
	});

	it('treats an older server with no getting-started steps as set up', () => {
		serverSteps.clear();
		gs.unsupported = true;
		expect(setup.status('names')).toBe('done');
		expect(setup.status('ai')).toBe('done');
		expect(setup.status('more')).toBe('done');
		expect(setup.fresh).toBe(false);
		expect(setup.ownStepReady).toBe(true);

		// A current server with the step missing keeps it open.
		gs.unsupported = false;
		expect(setup.status('names')).toBe('open');
		expect(setup.status('more')).toBe('open');
	});

	it('names what the phone sends in words, never a count', async () => {
		streams = [stream('location_point'), stream('health_sleep'), stream('content_photo')];
		await setup.refresh();
		expect(setup.status('phone')).toBe('done');
		expect(setup.arrived('phone')).toBe('Your server is receiving where you go, your Health data and your photos.');
	});

	it('reads Connections from the acknowledged connect_world step', () => {
		expect(setup.status('more')).toBe('open');
		serverSteps.set('connect_world', { status: 'skipped', acknowledged: true });
		expect(setup.status('more')).toBe('done');
	});

	it('never lets a required step be set aside', () => {
		serverSteps.set('connect_ai', { status: 'skipped' });
		expect(setup.status('ai')).toBe('open');
	});

	it('sets Chats aside once Meet the assistant after it is done, and not for the steps before it', () => {
		expect(setup.status('chats')).toBe('open');
		serverSteps.set('connect_ai', { status: 'done' });
		serverSteps.set('connect_world', { status: 'skipped', acknowledged: true });
		expect(setup.status('chats')).toBe('open');
		serverSteps.set('introductions', { status: 'done' });
		expect(setup.status('chats')).toBe('skipped');
	});

	it('holds the devices shut until AI is connected', () => {
		setup.pass('welcome');
		setup.pass('look', 'continued');
		serverSteps.set('introductions', { status: 'done' });
		const reachable = () => Object.fromEntries(setup.steps.map((s) => [s.id, s.reachable]));
		expect(reachable()).toMatchObject({ ai: true, mac: false, phone: false });
		expect(setup.resumeAt).toBe('ai');

		serverSteps.set('connect_ai', { status: 'done' });
		expect(reachable()).toMatchObject({ mac: true });
		expect(setup.resumeAt).toBe('mac');
	});

	it('holds later steps shut behind the first open one', () => {
		setup.pass('welcome');
		const byId = Object.fromEntries(setup.steps.map((s) => [s.id, s.reachable]));
		expect(byId.look).toBe(true);
		expect(byId.mac).toBe(false);
		expect(byId.names).toBe(false);
	});

	it('opens Meet yourself only once Your AI and Meet the assistant are done, and never as required', () => {
		setup.pass('welcome');
		setup.pass('mac');
		setup.pass('phone');
		setup.pass('more');
		setup.pass('chats');
		const meet = () => setup.steps.find((s) => s.id === 'meet');
		expect(meet()).toMatchObject({ status: 'open', reachable: false });
		expect(setup.resumeAt).toBe('ai');

		serverSteps.set('connect_ai', { status: 'done' });
		expect(meet()).toMatchObject({ status: 'open', reachable: false });
		expect(setup.resumeAt).toBe('names');

		serverSteps.set('introductions', { status: 'done' });
		expect(meet()).toMatchObject({ status: 'open', reachable: true });
		expect(setup.resumeAt).toBe('meet');
	});

	it('counts Meet yourself done once this device went on from it, never set aside', () => {
		expect(setup.status('meet')).toBe('open');
		setup.pass('meet');
		expect(setup.status('meet')).toBe('done');
	});

	it('knows when a device of its own can be set up, before the assistant is met', () => {
		expect(setup.ownStepReady).toBe(false);
		serverSteps.set('connect_ai', { status: 'done' });
		expect(setup.status('names')).toBe('open');
		expect(setup.ownStepReady).toBe(true);
	});
});

describe('what this device remembers, per pairing', () => {
	const record = (id: string) => JSON.parse(localStorage.getItem(`virtues-setup:${id}`) ?? 'null');

	it("keeps each pairing's steps apart, so a new pairing starts with nothing done", async () => {
		devices = [{ id: 'dev-a', kind: 'desktop_app', is_current: true }];
		await setup.refresh();
		setup.pass('mac', 'continued');
		setup.askedExport('chatgpt', '2026-11-20T10:00:00Z');
		setup.pass('meet');
		expect(record('dev-a')).toMatchObject({ passed: ['mac', 'meet'], continued: ['mac'] });

		// Start over, or another server: the server names this device anew.
		devices = [{ id: 'dev-b', kind: 'desktop_app', is_current: true }];
		await setup.refresh();
		expect(setup.status('mac')).toBe('open');
		expect(setup.status('meet')).toBe('open');
		expect(setup.exportsAsked).toEqual({});
		expect(record('dev-a')).toMatchObject({ continued: ['mac'] });
	});

	it('gives what this device did before it paired to its first pairing', async () => {
		setup.pass('welcome');
		expect(record('unpaired')).toMatchObject({ passed: ['welcome'] });

		devices = [{ id: 'dev-a', kind: 'mobile_app', is_current: true }];
		await setup.refresh();
		expect(setup.passed('welcome')).toBe(true);
		expect(record('dev-a')).toMatchObject({ passed: ['welcome'] });
		expect(localStorage.getItem('virtues-setup:unpaired')).toBeNull();
	});

	it('forgets every pairing and any waiting Welcome answer on Start over', async () => {
		devices = [{ id: 'dev-a', kind: 'desktop_app', is_current: true }];
		await setup.refresh();
		setup.pass('mac', 'continued');
		localStorage.setItem('virtues-setup-start-with', 'days');
		localStorage.setItem('virtues-other', 'kept');

		setup.forget();
		expect(setup.status('mac')).toBe('open');
		expect(record('dev-a')).toBeNull();
		expect(localStorage.getItem('virtues-setup-start-with')).toBeNull();
		expect(localStorage.getItem('virtues-other')).toBe('kept');
	});

	it('remembers a joining device and a replay across a relaunch of the page', async () => {
		devices = [{ id: 'dev-a', kind: 'mobile_app', is_current: true }];
		await setup.refresh();
		setup.arrive(true);
		expect(setup.joining).toBe(true);
		expect(record('dev-a')).toMatchObject({ joined: true });

		// Walking it again from Settings is the owner's Setup, not a joiner's.
		setup.startReplay();
		expect(setup.joining).toBe(false);
		setup.endReplay();
		expect(setup.joining).toBe(true);
		expect(record('dev-a')).toMatchObject({ joined: true, replay: false });
	});
});

describe('whether a device that has just paired joins a Setup under way', () => {
	const me = { is_current: true, kind: 'mobile_app' as const };

	it("runs Setup itself as a server's first app, and as the first after Start over", () => {
		expect(joinsSetup([me])).toBe(false);
		expect(joinsSetup([])).toBe(false);
	});

	it('joins when another app of yours is already paired', () => {
		expect(joinsSetup([me, { is_current: false, kind: 'desktop_app' }])).toBe(true);
		expect(joinsSetup([me, { is_current: false, kind: 'mobile_app' }])).toBe(true);
		// A command-line tool or an agent is not someone walking Setup.
		expect(joinsSetup([me, { is_current: false, kind: 'cli' }, { is_current: false, kind: 'agent' }])).toBe(false);
	});
});

describe("Welcome's answer", () => {
	const key = () => localStorage.getItem('virtues-setup-start-with');

	beforeEach(() => {
		vi.useFakeTimers();
		client.updateProfile.mockReset();
		client.updateProfile.mockResolvedValue({});
		prepair.prePair.active = false;
	});
	afterEach(() => {
		vi.useRealTimers();
	});

	it('saves the answer the arrow keys stop on, once, and then reads the server copy', async () => {
		setup.setStartWith('insights');
		setup.setStartWith('days');
		setup.setStartWith('threads');
		expect(setup.startWith).toBe('threads');
		expect(key()).toBe('threads');
		expect(client.updateProfile).not.toHaveBeenCalled();

		await vi.advanceTimersByTimeAsync(600);
		expect(client.updateProfile).toHaveBeenCalledTimes(1);
		expect(client.updateProfile).toHaveBeenCalledWith({ start_with: 'threads' });
		expect(key()).toBeNull();
		expect(setup.startWith).toBe('threads');

		// Settings changes the server's copy; this device holds nothing over it.
		setup.profile = { ...setup.profile!, start_with: 'numbers' };
		expect(setup.startWith).toBe('numbers');
	});

	it('keeps an answer picked before pairing and sends it once this device runs the Setup', async () => {
		prepair.prePair.active = true;
		setup.setStartWith('days');
		await vi.advanceTimersByTimeAsync(600);
		expect(client.updateProfile).not.toHaveBeenCalled();
		expect(key()).toBe('days');

		// Paired, but Setup doesn't know yet whose Setup this is.
		prepair.prePair.active = false;
		await setup.refresh();
		await vi.advanceTimersByTimeAsync(0);
		expect(client.updateProfile).not.toHaveBeenCalled();

		setup.arrive(false);
		await vi.advanceTimersByTimeAsync(0);
		expect(client.updateProfile).toHaveBeenCalledWith({ start_with: 'days' });
		expect(key()).toBeNull();
	});

	it("never sends a joining device's answer over the owner's", async () => {
		prepair.prePair.active = true;
		setup.setStartWith('threads');
		prepair.prePair.active = false;

		setup.arrive(true);
		await vi.advanceTimersByTimeAsync(600);
		await setup.refresh();
		await vi.advanceTimersByTimeAsync(0);
		expect(client.updateProfile).not.toHaveBeenCalled();
		expect(key()).toBeNull();
		// The server's answer, the owner's, is the one this device reads.
		setup.profile = { ...setup.profile!, start_with: 'numbers' };
		expect(setup.startWith).toBe('numbers');
	});

	it('keeps a failed save waiting for the next refresh', async () => {
		client.updateProfile.mockRejectedValueOnce(new TypeError('Failed to fetch'));
		setup.setStartWith('numbers');
		await vi.advanceTimersByTimeAsync(600);
		expect(key()).toBe('numbers');
		expect(setup.startWith).toBe('numbers');

		await setup.refresh();
		await vi.advanceTimersByTimeAsync(0);
		expect(client.updateProfile).toHaveBeenCalledTimes(2);
		expect(key()).toBeNull();
	});

	it('stops sending an answer the server refuses, and keeps it for this page only', async () => {
		client.updateProfile.mockRejectedValue(new client.ApiError(400, 'not one of the five'));
		setup.setStartWith('insights');
		await vi.advanceTimersByTimeAsync(600);
		await setup.refresh();
		await vi.advanceTimersByTimeAsync(0);
		expect(client.updateProfile).toHaveBeenCalledTimes(1);
		expect(setup.startWith).toBe('insights');
		// Not stored, so a later launch, after the server updates, sends
		// nothing over what Settings chose by then.
		expect(key()).toBeNull();
	});

	it('gives a server older than the Welcome question the older answer with the same meaning', async () => {
		client.updateProfile.mockImplementation(async (p: unknown) => {
			if ((p as { start_with?: string }).start_with === 'numbers')
				throw new client.ApiError(400, 'start_with must be one of days, patterns, memory, habit, ownership');
			return {};
		});
		setup.setStartWith('numbers');
		await vi.advanceTimersByTimeAsync(600);
		await vi.advanceTimersByTimeAsync(0);
		expect(client.updateProfile).toHaveBeenNthCalledWith(1, { start_with: 'numbers' });
		expect(client.updateProfile).toHaveBeenNthCalledWith(2, { start_with: 'patterns' });
		expect(key()).toBeNull();
	});
});
