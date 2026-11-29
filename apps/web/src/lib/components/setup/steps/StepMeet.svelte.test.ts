/**
 * Meet yourself, against invented setup-pass answers: it starts the pass
 * once, reads it every five seconds while it runs, keeps the sensitive
 * threads closed until opened, and answers a choice in words.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import type { SetupMeet, StreamHealth } from '$lib/api/client';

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
	dismissThreadSuggestion: vi.fn(),
}));
vi.mock('$lib/api/client', () => api);

const defaultPages = vi.hoisted(() => ({ findDefaultPage: vi.fn() }));
vi.mock('$lib/api/defaultPages', () => defaultPages);

function stream(name: string, status: StreamHealth['status']): StreamHealth {
	return {
		name,
		display_name: name,
		status,
		total: 0,
		count_24h: 0,
		count_7d: 0,
		last_event: null,
		last_ingest: null,
		provided_by: [],
		connected: status !== 'never',
		derived: false,
	};
}

const fakeSetup = vi.hoisted(() => ({
	profile: { preferred_name: 'Nick' },
	chats: [
		{
			provider: 'chatgpt',
			months: [
				{ month: '2026-09', messages: 214 },
				{ month: '2026-10', messages: 187 },
			],
		},
		{ provider: 'hermes', months: [{ month: '2026-10', messages: 42 }] },
	],
	streams: [] as StreamHealth[],
	/** Set from the real `arriving` when the module loads. */
	receiving: (..._names: string[]): boolean => false,
	arrived: (device: string) => (device === 'mac' ? 'Your server is receiving your messages.' : null),
	/** Welcome's answer, which orders the parts. */
	startWith: null as string | null,
}));
vi.mock('../setup.svelte', async (orig) => {
	const real = await orig<typeof import('../setup.svelte')>();
	fakeSetup.receiving = (...names) => names.some((n) => real.arriving(fakeSetup.streams, n));
	return { ...real, setup: fakeSetup };
});

const { default: StepMeet } = await import('./StepMeet.svelte');

function running(): SetupMeet {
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
						{ label: 'After a day without meetings', value: 7.6 },
						{ label: 'After a day with meetings', value: 6.4 },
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
					evidence: [
						{ text: 'Lease draft from the landlord', route: '/mail/m1' },
						{ text: 'Movers booked for December', route: null },
					],
				},
				{ id: 's2', name: 'The garden', brief: 'Seed orders and weekend planting.', evidence: [] },
			],
			sensitive: [
				{
					id: 's3',
					name: 'Sleep and evenings',
					brief: 'Late nights and how the next day goes.',
					evidence: [{ text: 'A note to Maya about evenings', route: null }],
				},
			],
		},
	};
}

function done(over: Partial<SetupMeet> = {}): SetupMeet {
	return { ...running(), pass: { state: 'done', started_at: '2026-11-23T09:00:00Z' }, ...over };
}

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? '').replace(/\s+/g, ' ');
const buttons = (label: string) => [...target.querySelectorAll('button')].filter((b) => b.textContent?.trim() === label);

async function settle() {
	await vi.advanceTimersByTimeAsync(0);
	flushSync();
}

beforeEach(() => {
	vi.useFakeTimers();
	vi.clearAllMocks();
	api.startSetupPass.mockResolvedValue({ started_at: '2026-11-23T09:00:00Z' });
	api.getSetupMeet.mockResolvedValue(running());
	api.acceptThreadSuggestion.mockResolvedValue({ thread_id: 't1', route: '/threads/t1' });
	api.dismissThreadSuggestion.mockResolvedValue({});
	defaultPages.findDefaultPage.mockResolvedValue(null);
	fakeSetup.startWith = null;
	fakeSetup.streams = [stream('health_sleep', 'live'), stream('calendar_event', 'stalled')];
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

describe('StepMeet', () => {
	it('shows what the pass found and keeps the sensitive threads closed', async () => {
		open();
		await settle();

		expect(target.querySelector('h1')?.textContent).toBe('Welcome home, Nick.');
		expect(text()).toContain('Here is what your server has found so far, and it keeps working after you go on.');
		// The day being written is a line; the waiting day is not listed.
		expect(text()).toContain('Writing Saturday.');
		expect(text()).not.toContain('Sunday');
		// A written day is one card that opens its page: date, title, abstract.
		const day = target.querySelector<HTMLAnchorElement>('a[href="/day/day_2026-11-20"]');
		expect(day?.textContent?.replace(/\s+/g, ' ').trim()).toBe(
			'Friday, November 20 A long lunch with David Okafor You and David talked through the move over tacos, then you walked home the long way.',
		);

		expect(text()).toContain('You sleep longer on nights after a day without meetings.');
		expect(text()).toContain('After a day without meetings');
		expect(text()).toContain('7.6 hours');
		expect(target.querySelector('.setup-quiet')?.textContent).toContain('Hours asleep after days');

		expect(text()).toContain('Moving to Austin');
		expect(target.querySelector('a[href="/mail/m1"]')?.textContent).toBe('Lease draft from the landlord');

		const disclosure = target.querySelector<HTMLButtonElement>('button[aria-controls="meet-sensitive"]');
		expect(disclosure).not.toBeNull();
		expect(disclosure?.getAttribute('aria-expanded')).toBe('false');
		expect(disclosure?.textContent?.trim()).toBe('Sensitive threads');
		expect(target.querySelector('#meet-sensitive')?.children).toHaveLength(0);
		expect(text()).not.toContain('Sleep and evenings');
		expect(text()).not.toContain('hard to see written down');

		disclosure!.click();
		flushSync();
		expect(disclosure?.getAttribute('aria-expanded')).toBe('true');
		expect(text()).toContain(
			'These touch on things that can be hard to see written down. They stay here until you choose.',
		);
		expect(text()).toContain('Sleep and evenings');

		// Closing it takes them off the page again.
		disclosure!.click();
		flushSync();
		expect(disclosure?.getAttribute('aria-expanded')).toBe('false');
		expect(text()).not.toContain('Sleep and evenings');

		// No counts, percentages or tallies anywhere.
		expect(text()).not.toMatch(/%|\b\d+ (days|threads|findings|people)\b/);
	});

	it("puts the part Welcome's answer names first", async () => {
		const headings = () => [...target.querySelectorAll('h2')].map((h) => h.textContent);

		open();
		await settle();
		expect(headings()).toEqual(['Your last two weeks', 'From your own record', "What you're in the middle of"]);
		unmount(mounted!);

		fakeSetup.startWith = 'threads';
		open();
		await settle();
		expect(headings()).toEqual(["What you're in the middle of", 'Your last two weeks', 'From your own record']);
		unmount(mounted!);

		fakeSetup.startWith = 'numbers';
		open();
		await settle();
		expect(headings()).toEqual(['From your own record', 'Your last two weeks', "What you're in the middle of"]);
	});

	it('starts the pass once and reads it every five seconds until it is done', async () => {
		open();
		await settle();
		expect(api.startSetupPass).toHaveBeenCalledTimes(1);
		expect(api.getSetupMeet).toHaveBeenCalledTimes(1);

		await vi.advanceTimersByTimeAsync(5000);
		expect(api.getSetupMeet).toHaveBeenCalledTimes(2);

		api.getSetupMeet.mockResolvedValue(done());
		await vi.advanceTimersByTimeAsync(5000);
		expect(api.getSetupMeet).toHaveBeenCalledTimes(3);
		await vi.advanceTimersByTimeAsync(20_000);
		expect(api.getSetupMeet).toHaveBeenCalledTimes(3);
		expect(api.startSetupPass).toHaveBeenCalledTimes(1);
	});

	it('stops reading when the person leaves', async () => {
		open();
		await settle();
		unmount(mounted!);
		mounted = null;
		await vi.advanceTimersByTimeAsync(20_000);
		expect(api.getSetupMeet).toHaveBeenCalledTimes(1);
	});

	it('says in words what each choice did, and keeps it after the server stops listing it', async () => {
		open();
		await settle();

		buttons('Start this thread')[0].click();
		await settle();
		expect(api.acceptThreadSuggestion).toHaveBeenCalledWith('s1');
		expect(text()).toContain("Started. It's in Threads.");

		buttons('Not now')[0].click();
		await settle();
		expect(api.dismissThreadSuggestion).toHaveBeenCalledWith('s2');
		expect(text()).toContain('You set this aside.');

		const after = running();
		after.suggestions.ordinary = [];
		api.getSetupMeet.mockResolvedValue(after);
		await vi.advanceTimersByTimeAsync(5000);
		flushSync();
		expect(text()).toContain('Moving to Austin');
		expect(text()).toContain("Started. It's in Threads.");
		expect(text()).toContain('You set this aside.');
	});

	it("says the server's own reason when it turns a choice down", async () => {
		api.dismissThreadSuggestion.mockRejectedValue(
			new api.ApiError(400, 'This suggestion is already a thread. You can end the thread from its page.'),
		);
		api.acceptThreadSuggestion.mockRejectedValue(new api.ApiError(502, 'Bad Gateway'));
		open();
		await settle();

		buttons('Not now')[0].click();
		await settle();
		expect(text()).toContain('This suggestion is already a thread. You can end the thread from its page.');
		expect(buttons('Not now')).toHaveLength(2);

		buttons('Start this thread')[1].click();
		await settle();
		expect(text()).toContain("Your server couldn't start this thread. Try again.");
		expect(text()).not.toContain('Bad Gateway');
	});

	it('says what is still being looked for while a part has nothing yet', async () => {
		api.getSetupMeet.mockResolvedValue({
			...running(),
			days: [],
			findings: [],
			suggestions: { ordinary: [], sensitive: [] },
		});
		open();
		await settle();
		expect(text()).toContain('Reading your last two weeks.');
		expect(text()).toContain('Looking for patterns in your sleep and calendar.');
		expect(text()).toContain("Looking for what you're in the middle of.");
		expect(target.querySelector('[aria-controls="meet-sensitive"]')).toBeNull();
	});

	it('names only what is arriving while it looks for patterns', async () => {
		api.getSetupMeet.mockResolvedValue({ ...running(), findings: [] });
		fakeSetup.streams = [stream('health_sleep', 'live'), stream('calendar_event', 'never')];
		open();
		await settle();
		expect(text()).toContain('Looking for patterns in your sleep.');
		unmount(mounted!);

		fakeSetup.streams = [stream('health_sleep', 'never')];
		open();
		await settle();
		const line = target.querySelector('[aria-labelledby="meet-findings"] .meet-sub')?.textContent;
		expect(line).toBe('Looking for patterns in your own record.');
	});

	it('stops waiting after three failed reads and shows what it can say without the pass', async () => {
		api.getSetupMeet.mockRejectedValue(new Error('502'));
		open();
		await settle();
		expect(api.getSetupMeet).toHaveBeenCalledTimes(1);
		expect(text()).toContain('Reading your last two weeks.');

		await vi.advanceTimersByTimeAsync(5000);
		expect(api.getSetupMeet).toHaveBeenCalledTimes(2);
		expect(text()).toContain('Reading your last two weeks.');

		await vi.advanceTimersByTimeAsync(5000);
		flushSync();
		expect(api.getSetupMeet).toHaveBeenCalledTimes(3);
		expect(text()).not.toContain('Reading your last two weeks.');
		expect(text()).toContain('Your server is receiving your messages.');
		expect(text()).toContain('Your server writes a page for each day after it ends.');
		expect(buttons('Open Virtues')).toHaveLength(1);

		await vi.advanceTimersByTimeAsync(20_000);
		expect(api.getSetupMeet).toHaveBeenCalledTimes(3);
	});

	it('says at once what it can on a server older than the setup pass', async () => {
		api.startSetupPass.mockRejectedValue(new api.ApiError(404, 'not_found'));
		api.getSetupMeet.mockRejectedValue(new api.ApiError(404, 'not_found'));
		open();
		await settle();
		expect(api.getSetupMeet).not.toHaveBeenCalled();
		expect(text()).not.toContain('Reading your last two weeks.');
		expect(text()).toContain('Your server writes a page for each day after it ends.');
		expect(buttons('Open Virtues')).toHaveLength(1);

		await vi.advanceTimersByTimeAsync(20_000);
		expect(api.getSetupMeet).not.toHaveBeenCalled();
	});

	it('stops at the first read that says the server has no setup pass', async () => {
		api.getSetupMeet.mockRejectedValue(new api.ApiError(404, 'not_found'));
		open();
		await settle();
		expect(api.getSetupMeet).toHaveBeenCalledTimes(1);
		expect(text()).not.toContain('Reading your last two weeks.');
		expect(text()).toContain('Your server writes a page for each day after it ends.');

		await vi.advanceTimersByTimeAsync(20_000);
		expect(api.getSetupMeet).toHaveBeenCalledTimes(1);
	});

	it('says the wallet ran out when that stopped the pass, instead of showing an empty page', async () => {
		api.getSetupMeet.mockResolvedValue({
			pass: { state: 'done', started_at: '2026-11-23T09:00:00Z', stopped_for_wallet: true },
			days: [],
			findings: [],
			suggestions: { ordinary: [], sensitive: [] },
		});
		open();
		await settle();
		expect(text()).toContain('Your wallet ran out, so your server stopped writing your days.');
		expect(text()).not.toContain('Your server writes a page for each day after it ends.');
	});

	it('reads once and does not wait when the pass could not start', async () => {
		api.startSetupPass.mockRejectedValue(new Error('400: AI is not connected'));
		api.getSetupMeet.mockResolvedValue({
			pass: { state: 'not_started', started_at: null },
			days: [],
			findings: [],
			suggestions: { ordinary: [], sensitive: [] },
		});
		open();
		await settle();
		expect(api.getSetupMeet).toHaveBeenCalledTimes(1);
		expect(text()).not.toContain('Reading your last two weeks.');
		expect(text()).toContain('Your server writes a page for each day after it ends.');

		await vi.advanceTimersByTimeAsync(20_000);
		expect(api.getSetupMeet).toHaveBeenCalledTimes(1);
	});

	it('says in one quiet line that the rest of the days come later when the setup limit stopped the pass', async () => {
		const limited = done({ pass: { state: 'done', started_at: '2026-11-23T09:00:00Z', stopped_at_limit: true } });
		limited.days = limited.days.filter((d) => d.state === 'written');
		api.getSetupMeet.mockResolvedValue(limited);
		open();
		await settle();

		const line = 'Your server writes more of your last two weeks later, one day at a time.';
		const quiet = [...target.querySelectorAll('#meet-days ~ .setup-quiet')];
		expect(quiet.map((p) => p.textContent)).toEqual([line]);
		expect(text()).toContain('A long lunch with David Okafor');
		expect(text()).not.toContain('Your server writes a page for each day after it ends.');
		// No amount, count or alarm.
		expect(text()).not.toMatch(/\$|limit|spen[dt]|%|\b\d+ (days|pages|dollars)\b/i);

		// With no day written, the line stands alone under the heading.
		api.getSetupMeet.mockResolvedValue({ ...limited, days: [] });
		unmount(mounted!);
		open();
		await settle();
		expect(text()).toContain(line);
		expect(text()).not.toContain('Your server writes a page for each day after it ends.');
	});

	it('says nothing about the setup limit when the pass did not reach it', async () => {
		api.getSetupMeet.mockResolvedValue(
			done({ pass: { state: 'done', started_at: '2026-11-23T09:00:00Z', stopped_at_limit: false } }),
		);
		open();
		await settle();
		expect(text()).not.toContain('more of your last two weeks');
	});

	it('has its own short page when the pass is done and found nothing', async () => {
		api.getSetupMeet.mockResolvedValue(
			done({ days: [], findings: [], suggestions: { ordinary: [], sensitive: [] } }),
		);
		open();
		await settle();
		expect(target.querySelector('h1')?.textContent).toBe('Welcome home, Nick.');
		expect(text()).toContain('Your server is receiving your messages.');
		expect(text()).toContain('Your server has your chats from ChatGPT and Hermes Agent.');
		expect(text()).toContain('Your server writes a page for each day after it ends.');
		expect(text()).not.toContain('Your last two weeks');
		expect(buttons('Open Virtues')).toHaveLength(1);
	});

	it('frames only what can be acted on: a day with a page, a thread, never a finding', async () => {
		const unlinked = running();
		unlinked.days.push({
			date: '2026-11-19',
			state: 'written',
			title: 'A quiet Thursday',
			abstract: null,
			route: null,
		});
		api.getSetupMeet.mockResolvedValue(unlinked);
		open();
		await settle();

		// Each card is the app's Card, inside the link or the article it acts for.
		const cards = [...target.querySelectorAll('.meet-card')];
		expect(cards.every((c) => c.classList.contains('v-card'))).toBe(true);
		expect(cards.map((c) => c.parentElement?.tagName)).toEqual(['A', 'ARTICLE', 'ARTICLE']);
		// The day with no page is its words alone, not a link.
		expect(text()).toContain('A quiet Thursday');
		expect([...target.querySelectorAll('a')].some((a) => a.textContent?.includes('A quiet Thursday'))).toBe(false);
		expect(target.querySelector('.meet-finding')?.classList.contains('meet-card')).toBe(false);
	});

	it('holds a choice still while the server answers it', async () => {
		let answer!: () => void;
		api.acceptThreadSuggestion.mockReturnValue(new Promise<void>((r) => (answer = r)));
		open();
		await settle();

		buttons('Start this thread')[0].click();
		flushSync();
		const card = target.querySelector('article.meet-thread')!;
		const [start, notNow] = [...card.querySelectorAll('button')];
		expect(start.disabled).toBe(true);
		expect(start.getAttribute('aria-busy')).toBe('true');
		expect(notNow.disabled).toBe(true);

		answer();
		await settle();
		expect(card.querySelector('[role="status"]')?.textContent).toBe("Started. It's in Threads.");
	});

	it('goes on into the app through onenter, from a link or Open Virtues', async () => {
		const onenter = open();
		await settle();
		target.querySelector<HTMLAnchorElement>('a[href="/day/day_2026-11-20"]')!.click();
		expect(onenter).toHaveBeenCalledWith('/day/day_2026-11-20');
		buttons('Open Virtues')[0].click();
		expect(onenter).toHaveBeenCalledWith('/chat');
	});

	it('opens the letter page through onenter while that page exists', async () => {
		defaultPages.findDefaultPage.mockResolvedValue({ key: 'founders_letter', page_id: 'page_letter', title: 'A note from us' });
		const onenter = open();
		await settle();
		buttons('A note from us')[0].click();
		expect(onenter).toHaveBeenCalledWith('/page/page_letter');
	});

	it('has no letter button once the letter page is gone', async () => {
		defaultPages.findDefaultPage.mockResolvedValue(null);
		open();
		await settle();
		expect(buttons('A note from us')).toHaveLength(0);
	});
});
