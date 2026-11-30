/**
 * Meet yourself, against invented setup-pass answers: it starts the pass
 * once and reads it every five seconds while it runs. It waits while the
 * pass composes the wall, then shows the wall (never a count), and Get
 * started opens the threads step, where checked threads start with the
 * first tasks kept.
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
	acceptThreadSuggestion: vi.fn(),
}));
vi.mock('$lib/api/client', () => api);

const fakeSetup = vi.hoisted(() => ({
	profile: { preferred_name: 'Nick' },
	/** Welcome's answer, which orders the wall. */
	startWith: null as string | null,
}));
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

async function settle() {
	await vi.advanceTimersByTimeAsync(0);
	flushSync();
}

beforeEach(() => {
	vi.useFakeTimers();
	vi.clearAllMocks();
	api.startSetupPass.mockResolvedValue({ started_at: '2026-11-23T09:00:00Z' });
	api.getSetupMeet.mockResolvedValue(base());
	api.acceptThreadSuggestion.mockResolvedValue({ thread_id: 't1', route: '/thread/t1' });
	fakeSetup.startWith = null;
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
	it('starts the pass once and reads it every five seconds until it is done', async () => {
		open();
		await settle();
		expect(api.startSetupPass).toHaveBeenCalledTimes(1);
		expect(api.getSetupMeet).toHaveBeenCalledTimes(1);
		await vi.advanceTimersByTimeAsync(5000);
		expect(api.getSetupMeet).toHaveBeenCalledTimes(2);
		api.getSetupMeet.mockResolvedValue(wallReady());
		await vi.advanceTimersByTimeAsync(5000);
		await vi.advanceTimersByTimeAsync(20000);
		expect(api.getSetupMeet).toHaveBeenCalledTimes(3);
	});

	it('waits while the wall is composed, saying what your server is doing', async () => {
		const onenter = open();
		await settle();
		expect(h1()).toBe('Reading your last week');
		expect(text()).toContain('Writing your last week, one day at a time');
		expect(text()).toContain('Friday, November 20 is written. Saturday is next.');
		expect(text()).toContain('Putting together Meet yourself');
		// How long is left, in minutes, from the days still to write.
		expect(text()).toMatch(/About \d+ minutes left\./);
		// The rings name each source, with no numbers.
		expect(target.querySelector('[aria-label="Messages: reading"]')).not.toBeNull();
		expect(text()).not.toMatch(/\d+%/);
		button('Open Virtues now')!.click();
		expect(onenter).toHaveBeenCalledWith('/chat');
	});

	it('shows the wall on an older server once a day is written', async () => {
		const older = base();
		delete older.compose;
		delete older.wall;
		api.getSetupMeet.mockResolvedValue(older);
		open();
		await settle();
		expect(h1()).toBe('Meet yourself');
		expect(text()).toContain('A long lunch with David Okafor');
	});
});

describe('StepMeet, the wall', () => {
	it('shows what the pass made, and never a count', async () => {
		api.getSetupMeet.mockResolvedValue(wallReady());
		open();
		await settle();
		expect(h1()).toBe('Meet yourself');
		expect(text()).toContain('A long lunch with David Okafor');
		expect(text()).toContain('You sleep longer on nights after a day without meetings.');
		expect(text()).toContain('Moving to Austin');
		expect(text()).toContain('Two weeks of early walks and a move taking shape');
		expect(text()).toContain('The light on the river path was the best part of the day.');
		expect(text()).toContain('Dinner with Maya');
		expect(text()).toContain('David Okafor and Maya');
		expect(text()).toContain('Café Rosa and River path');
		expect(text()).not.toMatch(/\b\d+ (days|people|places|messages|times)\b/);
	});

	it('shows you now and over the years, with no tally', async () => {
		const ready = wallReady();
		ready.compose = composed({
			now_line: "Right now you're packing up the study and planning a move to Austin.",
			always_line: 'For years: long walks by the river and dinners with David.',
			years: {
				people: [
					{ name: 'David Okafor', route: '/person/person_d', since: 2016 },
					{ name: 'Nick', route: '/person/person_n', since: 2012 },
				],
				places: [{ name: 'Café Rosa', when: 'since 2020' }],
			},
		});
		ready.wall = {
			...ready.wall!,
			photos: [
				{ caption: 'Friends around a long table', place: null, when: 'Nov 20', src: '/api/drive/files/a1/download', route: '/photo/p1' },
				{ caption: null, place: 'Blue Lake', when: '2023', src: '/api/drive/files/a2/download', route: '/photo/p2' },
				{ caption: null, place: null, when: '2018', src: '/api/drive/files/a3/download', route: '/photo/p3' },
			],
			sleep: {
				nights: Array.from({ length: 14 }, (_, i) => ({ date: `2026-11-${String(9 + i).padStart(2, '0')}`, hours: 6.5 + (i % 3) * 0.4 })),
				usual: { low: 6.8, high: 7.6 },
			},
		};
		api.getSetupMeet.mockResolvedValue(ready);
		open();
		await settle();
		expect(text()).toContain("Right now you're packing up the study and planning a move to Austin.");
		expect(text()).toContain('For years: long walks by the river and dinners with David.');
		expect(text()).not.toContain('This is what it found');
		expect(text()).toContain('Over the years');
		expect(text()).toContain('This week');
		expect(text()).toContain('Friends around a long table · Nov 20');
		expect(text()).toContain('Blue Lake · 2023');
		expect(text()).toContain('Café Rosa');
		expect(text()).toContain('since 2020');
		expect(text()).toContain('since 2016');
		expect(target.querySelector('[aria-label="Hours asleep each night this week, beside your usual range"]')).not.toBeNull();
		expect(target.querySelectorAll('svg.sleep rect.night')).toHaveLength(14);
		expect(text()).not.toMatch(/\b\d+ (days|people|places|messages|times|visits|nights)\b/);
	});

	it('opens a card through onenter', async () => {
		api.getSetupMeet.mockResolvedValue(wallReady());
		const onenter = open();
		await settle();
		target.querySelector<HTMLAnchorElement>('a[href="/page/page_first"]')!.click();
		expect(onenter).toHaveBeenCalledWith('/page/page_first');
	});

	it('goes straight into the app when there are no threads to start', async () => {
		api.getSetupMeet.mockResolvedValue(wallReady({ suggestions: { ordinary: [] } }));
		const onenter = open();
		await settle();
		button('Open Virtues')!.click();
		expect(onenter).toHaveBeenCalledWith('/chat');
	});

	it('says why some days come later', async () => {
		api.getSetupMeet.mockResolvedValue(
			wallReady({ pass: { state: 'done', started_at: '2026-11-23T09:00:00Z', stopped_at_limit: true } }),
		);
		open();
		await settle();
		expect(text()).toContain('Your server writes more of your last week later, one day at a time.');
	});
});

describe('StepMeet, starting threads', () => {
	async function toThreads() {
		api.getSetupMeet.mockResolvedValue(wallReady());
		const onenter = open();
		await settle();
		button('Get started')!.click();
		flushSync();
		return onenter;
	}

	it('starts only the threads you check, with the first tasks you keep', async () => {
		const onenter = await toThreads();
		expect(h1()).toBe('Start with these threads');
		// Tasks show once their thread is checked.
		expect(text()).not.toContain('Sign the lease');
		target.querySelector<HTMLInputElement>('#meet-t-s1')!.click();
		flushSync();
		expect(text()).toContain('Sign the lease');
		target.querySelector<HTMLInputElement>('#meet-k-k2')!.click();
		flushSync();
		button('Start and open Virtues')!.click();
		await settle();
		expect(api.acceptThreadSuggestion).toHaveBeenCalledTimes(1);
		expect(api.acceptThreadSuggestion).toHaveBeenCalledWith('s1', ['k1']);
		expect(onenter).toHaveBeenCalledWith('/threads');
	});

	it('says when a thread could not start, and stays', async () => {
		api.acceptThreadSuggestion.mockRejectedValue(new Error('offline'));
		const onenter = await toThreads();
		target.querySelector<HTMLInputElement>('#meet-t-s2')!.click();
		flushSync();
		button('Start and open Virtues')!.click();
		await settle();
		expect(text()).toContain("Your server couldn't start this thread. Try again.");
		expect(onenter).not.toHaveBeenCalled();
	});

	it('goes in without starting any with Not now', async () => {
		const onenter = await toThreads();
		button('Not now')!.click();
		expect(api.acceptThreadSuggestion).not.toHaveBeenCalled();
		expect(onenter).toHaveBeenCalledWith('/chat');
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
