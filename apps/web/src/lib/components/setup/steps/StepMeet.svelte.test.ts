/**
 * Meet yourself, against invented setup-pass answers: it starts the pass
 * once and reads it every five seconds while it runs. It waits while the
 * pass composes the wall, then shows the wall (never a count), and Get
 * started opens the projects step, where checked projects start with the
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
	getSetupReadiness: vi.fn(),
	acceptProjectSuggestion: vi.fn(),
}));
vi.mock('$lib/api/client', () => api);

const fakeSetup = vi.hoisted(() => ({
	profile: { preferred_name: 'Nick' },
	/** Welcome's answer, which orders the wall. */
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
	api.acceptProjectSuggestion.mockResolvedValue({ project_id: 't1', route: '/project/t1' });
	fakeSetup.startWith = null;
	fakeSetup.iphone = null;
	localStorage.clear();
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
		expect(text()).toContain('Your server read your last week.');
	});
});

describe('StepMeet, the wall', () => {
	it('shows what the pass made, and never a count', async () => {
		api.getSetupMeet.mockResolvedValue(wallReady());
		open();
		await settle();
		expect(h1()).toBe('Meet yourself');
		expect(text()).not.toContain('A long lunch with David Okafor');
		expect(text()).toContain('You sleep longer on nights after a day without meetings.');
		expect(text()).toContain('Moving to Austin');
		expect(text()).toContain('Two weeks of early walks and a move taking shape');
		expect(text()).toContain('The light on the river path was the best part of the day.');
		expect(text()).toContain('Dinner with Maya');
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

	it('goes straight into the app when there are no projects to start', async () => {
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

describe('StepMeet, starting projects', () => {
	async function toProjects() {
		api.getSetupMeet.mockResolvedValue(wallReady());
		const onenter = open();
		await settle();
		button('Get started')!.click();
		flushSync();
		return onenter;
	}

	it('says what the iPhone adds when nothing from it has arrived', async () => {
		const ready = wallReady();
		ready.wall!.sources = [{ id: 'messages', label: 'Messages', state: 'read', progress: 1 }];
		api.getSetupMeet.mockResolvedValue(ready);
		open();
		await settle();
		expect(text()).toContain("Your server can't see these yet");
		expect(text()).toContain('They come from your iPhone.');
		expect(target.querySelector('a[href="/onboarding/phone"]')).not.toBeNull();
	});

	it('shows each record beside what rests on it, and the week as pictures', async () => {
		const ready = wallReady();
		ready.compose = composed({
			now_line: "Right now you're getting ready for Lisbon and a Thursday dinner at Maya's.",
			now_receipts: [
				{ label: 'Mail', text: 'Your fare to Lisbon is confirmed', route: '/record/communication_email/e1' },
				{ label: 'Day page · Thursday', text: '', route: '/day/day_2026-11-19' },
			],
		});
		ready.wall = {
			...ready.wall!,
			week: [
				{ date: '2026-11-16', blocks: [{ start_min: 570, end_min: 600, title: 'Standup', route: '/record/calendar_event/c1' }] },
				{ date: '2026-11-17', blocks: [] },
			],
			hours: Array.from({ length: 24 }, (_, h) => (h >= 18 && h <= 21 ? 1 : 0.1)),
			talked: [
				{ name: 'David Okafor', receipt: { label: 'Message · Mon 12:10 pm', text: 'Lunch Monday?', route: '/record/communication_message/m3' } },
				{ name: 'Maya', receipt: { label: 'Message · Tue 6:42 pm', text: 'Can you bring the pie dish on Thursday?', route: '/record/communication_message/m1' } },
			],
		};
		ready.suggestions.ordinary[0].evidence = [{ text: 'The lease draft from the landlord', route: '/record/communication_email/e2' }];
		api.getSetupMeet.mockResolvedValue(ready);
		open();
		await settle();
		const chips = [...target.querySelectorAll('.chips a')].map((a) => [a.textContent?.trim(), a.getAttribute('href')]);
		expect(chips).toEqual([
			['Mail: Your fare to Lisbon is confirmed', '/record/communication_email/e1'],
			['Day page · Thursday', '/day/day_2026-11-19'],
		]);
		expect(target.querySelectorAll('svg.weekgrid rect.block')).toHaveLength(1);
		expect(target.querySelector('svg.weekgrid a')?.getAttribute('href')).toBe('/record/calendar_event/c1');
		expect(text()).toContain('Your messages come mostly in the evening.');
		expect(target.querySelectorAll('svg.hours rect')).toHaveLength(24);
		expect(text()).toContain('Can you bring the pie dish on Thursday?');
		expect(target.querySelector('a.rc[href="/record/communication_email/e2"]')?.textContent?.trim()).toBe('The lease draft from the landlord');
		expect(text()).not.toMatch(/\b\d+ (days|people|places|messages|times)\b/);
	});

	it('shares one side across both when the other has nothing', async () => {
		const ready = wallReady({ findings: [] });
		ready.wall!.photos = [];
		api.getSetupMeet.mockResolvedValue(ready);
		open();
		await settle();
		const plane = target.querySelector('.plane');
		expect(plane).not.toBeNull();
		const [left, , right] = [...plane!.querySelectorAll('.row > div')];
		expect(left.querySelectorAll('.cell').length).toBeGreaterThan(0);
		expect(right.querySelectorAll('.cell').length).toBeGreaterThan(0);
	});

	it('leaves the iPhone card out once a phone source arrives', async () => {
		api.getSetupMeet.mockResolvedValue(wallReady());
		open();
		await settle();
		expect(text()).not.toContain("Your server can't see these yet");
	});

	it('starts only the projects you check, with the first tasks you keep', async () => {
		const onenter = await toProjects();
		expect(h1()).toBe('Start with these projects');
		// Tasks show once their project is checked.
		expect(text()).not.toContain('Sign the lease');
		target.querySelector<HTMLInputElement>('#meet-t-s1')!.click();
		flushSync();
		expect(text()).toContain('Sign the lease');
		target.querySelector<HTMLInputElement>('#meet-k-k2')!.click();
		flushSync();
		button('Start and open Virtues')!.click();
		await settle();
		expect(api.acceptProjectSuggestion).toHaveBeenCalledTimes(1);
		expect(api.acceptProjectSuggestion).toHaveBeenCalledWith('s1', ['k1']);
		expect(onenter).toHaveBeenCalledWith('/projects');
	});

	it('says when a project could not start, and stays', async () => {
		api.acceptProjectSuggestion.mockRejectedValue(new Error('offline'));
		const onenter = await toProjects();
		target.querySelector<HTMLInputElement>('#meet-t-s2')!.click();
		flushSync();
		button('Start and open Virtues')!.click();
		await settle();
		expect(text()).toContain("Your server couldn't start this project. Try again.");
		expect(onenter).not.toHaveBeenCalled();
	});

	it('goes in without starting any with Not now', async () => {
		const onenter = await toProjects();
		button('Not now')!.click();
		expect(api.acceptProjectSuggestion).not.toHaveBeenCalled();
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
