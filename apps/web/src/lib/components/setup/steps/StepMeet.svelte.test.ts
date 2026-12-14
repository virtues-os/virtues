/**
 * Meet yourself, against invented setup-pass answers: it starts the pass
 * once and reads it every five seconds while it runs. It waits while the
 * pass composes, then opens the app on Welcome's answer's page, covered
 * once with Welcome home.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import type { SetupMeet, SetupMeetCompose } from '$lib/api/client';

const api = vi.hoisted(() => ({
	ApiError: class ApiError extends Error {
		constructor(
			readonly status: number,
			message: string,
		) {
			super(message);
		}
	},
	startSetupPass: vi.fn(),
	getSetupMeet: vi.fn(),
	getSetupReadiness: vi.fn(),
}));
vi.mock('$lib/api/client', () => api);

const fakeSetup = vi.hoisted(() => ({
	profile: { preferred_name: 'Nick' },
	assistantName: 'Sol',
	/** Welcome's answer, which picks Welcome home's page. */
	startWith: null as string | null,
	iphone: null as { id: string } | null,
}));
const nav = vi.hoisted(() => ({ goto: vi.fn() }));
vi.mock('$app/navigation', () => nav);
vi.mock('../setup.svelte', async (orig) => {
	const real = await orig<typeof import('../setup.svelte')>();
	return { ...real, setup: fakeSetup };
});

const { default: StepMeet } = await import('./StepMeet.svelte');

function composed(over: Partial<SetupMeetCompose> = {}): SetupMeetCompose {
	return {
		state: 'done',
		first_read: {
			title: 'Two weeks of early walks and a move taking shape',
			route: '/page/page_first',
			lede: 'You walked most mornings and spent the evenings packing.',
		},
		quote: { text: 'The light on the river path was the best part of the day.', route: '/day/day_2026-11-20', label: 'From your Friday page' },
		tasks: {
			s1: [
				{ id: 'k1', title: 'Sign the lease', from_route: '/mail/m1', from_label: 'Mail · Nov 18' },
				{ id: 'k2', title: 'Confirm the movers', from_route: '/record/calendar_event/c1', from_label: 'Calendar · Dec 2' },
			],
		},
		discoveries: [],
		...over,
	};
}

function base(): SetupMeet {
	return {
		pass: { state: 'running', started_at: '2026-11-23T09:00:00Z' },
		days: [
			{ date: '2026-11-22', state: 'waiting', title: null, abstract: null, route: null },
			{ date: '2026-11-21', state: 'writing', title: null, abstract: null, route: null },
			{
				date: '2026-11-20',
				state: 'written',
				title: 'A long lunch with David Okafor',
				abstract: 'You and David talked through the move over tacos, then you walked home the long way.',
				route: '/day/day_2026-11-20',
			},
		],
		findings: [
			{
				id: 'f1',
				sentence: 'You sleep longer on nights after a day without meetings.',
				method: 'Hours asleep after days with and without calendar events, over the last two months.',
				chart: {
					kind: 'bars',
					unit: 'hours',
					series: [
						{ label: 'No meetings', value: 7.6 },
						{ label: 'Meetings', value: 6.4 },
					],
				},
			},
		],
		suggestions: {
			ordinary: [
				{
					id: 's1',
					name: 'Moving to Austin',
					brief: 'Leases, movers and a new commute, across mail and your calendar.',
					evidence: [{ text: 'Lease draft from the landlord', route: '/mail/m1' }],
				},
				{ id: 's2', name: 'The garden', brief: 'Seed orders and weekend planting.', evidence: [] },
			],
		},
		wall: {
			coming_up: [{ title: 'Dinner with Maya', starts_at: '2026-11-26T19:30:00Z', all_day: false, route: '/record/calendar_event/c9' }],
			places: [
				{ name: 'Café Rosa', route: '/place/p1', lat: 30.26, lon: -97.74 },
				{ name: 'River path', route: '/place/p2', lat: 30.25, lon: -97.75 },
			],
			people: [
				{ name: 'David Okafor', route: '/person/person_d' },
				{ name: 'Maya', route: '/person/person_m' },
			],
			photos: [],
			sources: [
				{ id: 'messages', label: 'Messages', state: 'reading', progress: 0.6 },
				{ id: 'calendar', label: 'Calendar', state: 'read', progress: 1 },
				{ id: 'health', label: 'Health', state: 'reading', progress: null },
			],
		},
		compose: composed({ state: 'running', first_read: null, quote: null, tasks: {} }),
	};
}

function wallReady(over: Partial<SetupMeet> = {}): SetupMeet {
	return { ...base(), pass: { state: 'done', started_at: '2026-11-23T09:00:00Z' }, compose: composed(), ...over };
}

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? '').replace(/\s+/g, ' ');
const button = (label: string) => [...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === label);
const h1 = () => target.querySelector('h1')?.textContent?.trim();
/** The Welcome home cover Setup left for the app shell. */
const cover = () => JSON.parse(sessionStorage.getItem('virtues:welcome-home') ?? 'null');

async function settle() {
	await vi.advanceTimersByTimeAsync(0);
	flushSync();
}

beforeEach(() => {
	vi.useFakeTimers();
	vi.clearAllMocks();
	api.startSetupPass.mockResolvedValue({ started_at: '2026-11-23T09:00:00Z' });
	api.getSetupMeet.mockResolvedValue(base());
	api.getSetupReadiness.mockResolvedValue({ enough_days: true, sources: ['messages', 'health'] });
	fakeSetup.startWith = null;
	fakeSetup.iphone = null;
	localStorage.clear();
	sessionStorage.clear();
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
	vi.useRealTimers();
});

function open(onenter = vi.fn()) {
	mounted = mount(StepMeet, { target, props: { onenter } });
	return onenter;
}

describe('StepMeet, while the pass runs', () => {
	it('offers only the app while it reads: the chats and accounts came before it', async () => {
		open();
		await settle();
		expect(button('Open Virtues now')).toBeDefined();
		expect(text()).not.toContain('import chats and accounts');
	});

	it('starts the pass once and reads it every five seconds until it is done', async () => {
		open();
		await settle();
		expect(api.startSetupPass).toHaveBeenCalledTimes(1);
		// One read to see whether the pass has started, then the page's own.
		expect(api.getSetupMeet).toHaveBeenCalledTimes(2);
		await vi.advanceTimersByTimeAsync(5000);
		expect(api.getSetupMeet).toHaveBeenCalledTimes(3);
		api.getSetupMeet.mockResolvedValue(wallReady());
		await vi.advanceTimersByTimeAsync(5000);
		await vi.advanceTimersByTimeAsync(20000);
		expect(api.getSetupMeet).toHaveBeenCalledTimes(4);
	});
});

describe('StepMeet, with little to read', () => {
	const fresh = () => ({ ...base(), pass: { state: 'not_started' as const, started_at: null }, days: [] });

	it('asks before the pass starts, naming what your server has and what would add the most', async () => {
		api.getSetupMeet.mockResolvedValue(fresh());
		api.getSetupReadiness.mockResolvedValue({ enough_days: false, sources: ['messages', 'calendar', 'browser'] });
		open();
		await settle();
		expect(h1()).toBe('Your server has little to read yet');
		expect(text()).toContain('So far your server has your messages, your calendar and your Safari history.');
		expect([...target.querySelectorAll('.gate-name')].map((n) => n.textContent)).toEqual(['Your iPhone', 'Your mail', 'Your bank']);
		expect(api.startSetupPass).not.toHaveBeenCalled();
		expect(text()).not.toMatch(/\d/);
	});

	it('starts the pass on Continue with what is here', async () => {
		api.getSetupMeet.mockResolvedValue(fresh());
		api.getSetupReadiness.mockResolvedValue({ enough_days: false, sources: ['messages'] });
		open();
		await settle();
		api.getSetupMeet.mockResolvedValue(base());
		button("Continue with what's here")!.click();
		await settle();
		expect(api.startSetupPass).toHaveBeenCalledTimes(1);
		expect(h1()).toBe('Reading your last week');
	});

	it('goes into Virtues on Skip for now without starting the pass, and remembers the skip', async () => {
		api.getSetupMeet.mockResolvedValue(fresh());
		api.getSetupReadiness.mockResolvedValue({ enough_days: false, sources: [] });
		const onenter = open();
		await settle();
		expect(text()).toContain('Nothing has arrived yet.');
		// With nothing to read, a pass would find nothing: no way to start one.
		expect(button("Continue with what's here")).toBeUndefined();
		button('Skip for now')!.click();
		expect(onenter).toHaveBeenCalledWith('/chat');
		expect(api.startSetupPass).not.toHaveBeenCalled();
		expect(localStorage.getItem('virtues:meet-skipped')).toBe('yes');
	});

	it('asks again about a pass that ended with nothing, and lets it run again', async () => {
		const empty = { ...base(), pass: { state: 'done' as const, started_at: '2026-11-23T09:00:00Z' }, days: [], compose: composed({ state: 'skipped', first_read: null, quote: null, tasks: {} }) };
		api.getSetupMeet.mockResolvedValue(empty);
		api.getSetupReadiness.mockResolvedValue({ enough_days: false, sources: ['messages'] });
		open();
		await settle();
		expect(h1()).toBe('Your server has little to read yet');
		expect(api.startSetupPass).not.toHaveBeenCalled();
		api.getSetupMeet.mockResolvedValue(base());
		button("Continue with what's here")!.click();
		await settle();
		expect(api.startSetupPass).toHaveBeenCalledTimes(1);
	});

	it('goes on by itself once enough has arrived while the page stands', async () => {
		api.getSetupMeet.mockResolvedValue(fresh());
		api.getSetupReadiness.mockResolvedValueOnce({ enough_days: false, sources: [] }).mockResolvedValue({ enough_days: true, sources: ['messages', 'health'] });
		open();
		await settle();
		expect(h1()).toBe('Your server has little to read yet');
		api.getSetupMeet.mockResolvedValueOnce(fresh()).mockResolvedValue(base());
		await vi.advanceTimersByTimeAsync(15_000);
		await settle();
		expect(api.startSetupPass).toHaveBeenCalledTimes(1);
	});

	it('opens the phone step from Connect', async () => {
		api.getSetupMeet.mockResolvedValue(fresh());
		api.getSetupReadiness.mockResolvedValue({ enough_days: true, sources: ['messages', 'mail', 'bank'] });
		open();
		await settle();
		expect([...target.querySelectorAll('.gate-name')].map((n) => n.textContent)).toEqual(['Your iPhone']);
		button('Connect')!.click();
		expect(nav.goto).toHaveBeenCalledWith('/onboarding/phone');
	});

	it('goes straight on with enough days and a phone, or on a server without the question', async () => {
		api.getSetupMeet.mockResolvedValueOnce(fresh()).mockResolvedValue(base());
		open();
		await settle();
		expect(api.startSetupPass).toHaveBeenCalledTimes(1);
		unmount(mounted!);
		mounted = null;
		api.startSetupPass.mockClear();
		api.getSetupMeet.mockReset().mockResolvedValueOnce(fresh()).mockResolvedValue(base());
		api.getSetupReadiness.mockRejectedValue(new api.ApiError(404, 'not found'));
		open();
		await settle();
		expect(api.startSetupPass).toHaveBeenCalledTimes(1);
	});

	it('waits while the wall is composed, saying which day is written', async () => {
		const onenter = open();
		await settle();
		expect(h1()).toBe('Reading your last week');
		expect(text()).toContain('Friday is written. Saturday is next.');
		// How long is left, in minutes, from the days still to write.
		expect(text()).toMatch(/About \d+ minutes left\./);
		expect(text()).not.toMatch(/\d+%/);
		button('Open Virtues now')!.click();
		expect(onenter).toHaveBeenCalledWith('/chat');
	});

	it('goes into the app on an older server once a day is written', async () => {
		const older = base();
		delete older.compose;
		delete older.wall;
		api.getSetupMeet.mockResolvedValue(older);
		const onenter = open();
		await settle();
		expect(onenter).toHaveBeenCalledWith('/day/day_2026-11-20');
		expect(cover()).toEqual({ who: 'Nick', line: 'Sol read your last week and wrote it down. Here is Friday.' });
	});
});

describe('StepMeet, into the app', () => {
	it('opens the day written in full with no answer, covered once with Welcome home', async () => {
		api.getSetupMeet.mockResolvedValue(wallReady());
		const onenter = open();
		await settle();
		expect(onenter).toHaveBeenCalledTimes(1);
		expect(onenter).toHaveBeenCalledWith('/page/page_first');
		expect(cover()).toEqual({ who: 'Nick', line: 'Sol read your last week and wrote it down.' });
		// This device has seen its pass's page: the shell's notice stays quiet.
		expect(localStorage.getItem('virtues:meet-seen')).toBe('2026-11-23T09:00:00Z');
	});

	it("opens the answer's own page for every answer but days", async () => {
		fakeSetup.startWith = 'numbers';
		api.getSetupMeet.mockResolvedValue(wallReady());
		const onenter = open();
		await settle();
		expect(onenter).toHaveBeenCalledWith('/welcome');
		expect(cover()?.line).toBe('Sol compared your last week with your own history.');
	});

	it('goes to the next page that has something when the answer has nothing to show', async () => {
		fakeSetup.startWith = 'threads';
		api.getSetupMeet.mockResolvedValue(wallReady({ suggestions: { ordinary: [] }, findings: [] }));
		const onenter = open();
		await settle();
		expect(onenter).toHaveBeenCalledWith('/page/page_first');
	});

	it('goes in once, though the page reads again', async () => {
		api.getSetupMeet.mockResolvedValue(wallReady({ pass: { state: 'running', started_at: '2026-11-23T09:00:00Z' } }));
		const onenter = open();
		await settle();
		await vi.advanceTimersByTimeAsync(10_000);
		expect(onenter).toHaveBeenCalledTimes(1);
	});
});

describe('StepMeet, on a server without the pass', () => {
	it('says what it can and opens Virtues', async () => {
		api.startSetupPass.mockRejectedValue(new api.ApiError(404, 'Not found'));
		const onenter = open();
		await settle();
		expect(h1()).toBe('Welcome home');
		button('Open Virtues')!.click();
		expect(onenter).toHaveBeenCalledWith('/chat');
	});
});
