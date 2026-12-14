/**
 * The Setup page's orchestration, mounted with each step stubbed: a device
 * that joins a Setup under way on another device, the walk Settings asks for
 * again, and the owner's own close. The steps' own pages have their own
 * tests; here a step is only the `onnext` it is handed. The store is the
 * real one, over invented server rows.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import type { GettingStartedStep } from '$lib/api/client';

vi.mock('$lib/utils/platform', async (orig) => ({
	...(await orig<Record<string, unknown>>()),
	isIOS: false,
	isIPad: false,
	isMacOS: true,
	isPhoneBrowser: false,
}));
vi.mock('$lib/components/setup/prepair.svelte', () => ({ prePair: { active: false } }));

const serverSteps = new Map<string, Partial<GettingStartedStep>>();
vi.mock('$lib/stores/gettingStarted.svelte', () => ({
	gettingStarted: {
		loaded: true,
		state: {},
		unsupported: false,
		step: (id: string) => serverSteps.get(id) ?? null,
		refresh: async () => {},
	},
}));

let devices: { id: string; kind: string; source_id: string | null; is_current: boolean; label?: string }[] = [];
const client = vi.hoisted(() => ({
	getSetupState: vi.fn(async () => ({ onboarding_status: 'onboarding' })),
	skipOnboarding: vi.fn(async (_skipped: boolean) => {}),
	updateProfile: vi.fn(async () => ({})),
}));
vi.mock('$lib/api/client', () => ({
	ApiError: class ApiError extends Error {},
	getProfile: async () => ({ preferred_name: 'Nick', home_timezone: 'America/Chicago' }),
	getAssistantProfile: async () => ({ assistant_name: 'Sol' }),
	getStreamHealth: async () => [],
	listDevices: async () => ({ devices }),
	getChatHistory: async () => [],
	...client,
}));
vi.mock('$lib/boxApi', () => ({ boxBelowFloor: async () => false }));
const opening = vi.hoisted(() => ({ openApp: vi.fn(async (_to: string) => {}) }));
vi.mock('$lib/stores/appOpening', () => opening);

/** The address bar, reactive as SvelteKit's `page` is. */
class FakePage {
	params = $state<{ step?: string }>({});
	url = $state(new URL('http://localhost/onboarding'));
	at(href: string) {
		const url = new URL(href, 'http://localhost');
		this.url = url;
		const step = url.pathname.replace(/^\/onboarding\/?/, '');
		this.params = step ? { step } : {};
	}
}
const fakePage = new FakePage();
vi.mock('$app/state', () => ({ page: fakePage }));
const nav = vi.hoisted(() => ({ goto: vi.fn(async (_to: string, _opts?: unknown) => {}), afterNavigate: () => {} }));
vi.mock('$app/navigation', () => nav);

/** Each step as the props it was handed last, keyed by its file name. */
const handed: Record<string, Record<string, unknown>> = {};
function stub(name: string) {
	return {
		default: (_anchor: unknown, props: Record<string, unknown>) => {
			handed[name] = props;
		},
	};
}
vi.mock('$lib/components/setup/SetupSide.svelte', () => stub('SetupSide'));
vi.mock('$lib/components/setup/steps/StepLook.svelte', () => stub('look'));
vi.mock('$lib/components/setup/steps/StepWelcome.svelte', () => stub('welcome'));
vi.mock('$lib/components/setup/steps/StepServer.svelte', () => stub('server'));
vi.mock('$lib/components/setup/steps/StepNames.svelte', () => stub('names'));
vi.mock('$lib/components/setup/steps/StepMac.svelte', () => stub('mac'));
vi.mock('$lib/components/setup/steps/StepPhone.svelte', () => stub('phone'));
vi.mock('$lib/components/setup/steps/StepChats.svelte', () => stub('chats'));
vi.mock('$lib/components/setup/steps/StepMore.svelte', () => stub('more'));
vi.mock('$lib/components/setup/steps/StepAi.svelte', () => stub('ai'));
vi.mock('$lib/components/setup/steps/StepMeet.svelte', () => stub('meet'));

const { setup } = await import('$lib/components/setup/setup.svelte');
const { readMemory, writeMemory } = await import('$lib/components/setup/memory');
const { default: Page } = await import('./+page.svelte');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? '').replace(/\s+/g, ' ');
const button = (name: string) =>
	[...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === name) as HTMLButtonElement | undefined;

async function settle() {
	for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0));
	flushSync();
}

async function open(href: string) {
	fakePage.at(href);
	mounted = mount(Page, { target });
	await settle();
}

/** The address the page last went to. */
const wentTo = () => nav.goto.mock.calls.at(-1)?.[0];

/** A step's `onnext`, as the page handed it. */
async function next(step: string) {
	const props = handed[step];
	const go = (props.onnext ?? props.oncontinue ?? props.onbegin) as () => unknown;
	await go();
	await settle();
}

function doneThrough(...ids: string[]) {
	for (const id of ids) serverSteps.set(id, { status: 'done', acknowledged: true });
}

beforeEach(async () => {
	vi.clearAllMocks();
	nav.goto.mockImplementation(async (to: string) => fakePage.at(to));
	setup.forget();
	localStorage.clear();
	for (const k of Object.keys(handed)) delete handed[k];
	serverSteps.clear();
	for (const id of ['introductions', 'connect_ai', 'connect_world']) serverSteps.set(id, { status: 'open' });
	devices = [{ id: 'dev-mac', kind: 'desktop_app', source_id: 'mac', is_current: true }];
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

describe('a device that joins a Setup under way on another device', () => {
	beforeEach(() => {
		// The owner's iPhone is running Setup and is past Your AI.
		devices.push({ id: 'dev-phone', kind: 'mobile_app', source_id: 'ios', is_current: false, label: "Nick's iPhone" });
		doneThrough('introductions', 'connect_ai');
	});

	it("sets up its own step, and its close leaves the server's Setup open", async () => {
		await open('/onboarding?paired');
		expect(wentTo()).toBe('/onboarding/mac');
		expect(readMemory('dev-mac')).toMatchObject({ joined: true });

		await next('mac');
		expect(target.querySelector('h1')?.textContent).toMatch(/^This (Mac|device) is paired$/);
		expect(text()).toContain('Everything you set up on your other devices is already here.');
		const rows = [...target.querySelectorAll('.setup-done > div')].map((r) => [
			r.querySelector('dt')?.textContent,
			r.querySelector('dd')?.textContent,
		]);
		expect(rows[0]).toEqual(['Also paired', "Nick's iPhone"]);
		expect(rows[1][0]).toBe('Assistant');
		expect(client.skipOnboarding).not.toHaveBeenCalled();
		expect(readMemory('dev-mac')).toMatchObject({ joinedDone: true });

		button('Open Virtues')!.click();
		await settle();
		expect(opening.openApp).toHaveBeenCalledWith('/chat');
		expect(client.skipOnboarding).not.toHaveBeenCalled();
	});

	it('still knows it joined after a relaunch mid-step', async () => {
		writeMemory('dev-mac', { ...readMemory('dev-mac'), joined: true });
		await open('/onboarding');
		expect(wentTo()).toBe('/onboarding/mac');

		await next('mac');
		expect(target.querySelector('h1')?.textContent).toMatch(/is paired$/);
		expect(client.skipOnboarding).not.toHaveBeenCalled();
	});

	it('waits while Your AI is still open on the other device, since its own step comes after it', async () => {
		serverSteps.set('introductions', { status: 'open' });
		serverSteps.set('connect_ai', { status: 'open' });
		await open('/onboarding?paired');

		expect(wentTo()).toBe('/onboarding');
		expect(text()).toContain('Setup is open on another device');
		expect(handed.mac).toBeUndefined();

		// The other device finishes Your AI. Meeting the assistant comes
		// later in its Setup, and this device doesn't wait for it.
		doneThrough('connect_ai');
		button('Check again')!.click();
		await settle();
		expect(wentTo()).toBe('/onboarding/mac');
	});

	it('can set up on this device instead', async () => {
		serverSteps.set('introductions', { status: 'open' });
		serverSteps.set('connect_ai', { status: 'open' });
		await open('/onboarding?paired');

		[...target.querySelectorAll('button')].find((b) => b.textContent?.includes('Set up on this device instead'))!.click();
		await settle();
		expect(setup.joining).toBe(false);
		expect(wentTo()).toBe('/onboarding/welcome');
	});
});

describe("the owner's Setup", () => {
	it('runs on the first app to pair, even where Your AI and the assistant are done (after Start over)', async () => {
		doneThrough('introductions', 'connect_ai');
		await open('/onboarding?paired');
		expect(setup.joining).toBe(false);
		// Its own step waits behind Look, which this device hasn't seen.
		expect(wentTo()).toBe('/onboarding/look');
		setup.pass('look', 'continued');
		await next('look');
		expect(wentTo()).toBe('/onboarding/mac');

		// It goes on past its own step, toward Meet yourself.
		setup.pass('mac', 'continued');
		await next('mac');
		expect(wentTo()).toBe('/onboarding/phone');
		expect(client.skipOnboarding).not.toHaveBeenCalled();
	});

	it('releases the gate from Meet yourself', async () => {
		doneThrough('introductions', 'connect_ai', 'connect_world');
		setup.pass('welcome');
		setup.pass('mac', 'continued');
		setup.pass('phone');
		setup.pass('chats');
		await open('/onboarding/meet');

		await (handed.meet.onenter as (to?: string) => Promise<void>)();
		await settle();
		expect(client.skipOnboarding).toHaveBeenCalledWith(true);
		expect(setup.passed('meet')).toBe(true);
	});
});

describe('running the introduction again from Settings', () => {
	beforeEach(() => {
		doneThrough('introductions', 'connect_ai', 'connect_world');
		setup.pass('welcome');
		setup.pass('mac', 'continued');
		setup.pass('phone', 'continued');
		setup.pass('chats', 'continued');
		setup.pass('meet');
	});

	it('walks every step in order, done or not, and closes on Meet yourself', async () => {
		await open('/onboarding/welcome?replay');
		expect(setup.replaying).toBe(true);

		const walked: string[] = [];
		let at = 'welcome';
		for (let i = 0; i < 10 && at !== 'meet'; i++) {
			await next(at);
			at = String(wentTo()).replace('/onboarding/', '');
			walked.push(at);
		}
		expect(walked).toEqual(['look', 'ai', 'mac', 'phone', 'more', 'chats', 'names', 'meet']);

		// Meet yourself goes into the app, releasing the gate.
		await (handed.meet.onenter as (to?: string) => Promise<void>)();
		await settle();
		expect(client.skipOnboarding).toHaveBeenCalledWith(true);
		expect(setup.replaying).toBe(false);
	});

	it('releases the gate from Meet yourself in the walk too', async () => {
		await open('/onboarding/meet?replay');
		await (handed.meet.onenter as (to?: string) => Promise<void>)();
		await settle();
		expect(client.skipOnboarding).toHaveBeenCalledWith(true);
		expect(setup.replaying).toBe(false);
	});

	it('passes over the steps already done without it', async () => {
		await open('/onboarding/welcome');
		await next('welcome');
		expect(client.getSetupState).toHaveBeenCalled();
		expect(text()).toContain('This device is set up');
	});

	it("closes the server's Setup even on a device that once joined it", async () => {
		writeMemory('dev-mac', { ...readMemory('dev-mac'), joined: true, joinedDone: true });
		await open('/onboarding/mac?replay');
		expect(setup.joining).toBe(false);

		// Its own step goes on to the next one rather than closing.
		await next('mac');
		expect(wentTo()).toBe('/onboarding/phone');
		expect(text()).not.toContain('This device is set up');
	});
});
