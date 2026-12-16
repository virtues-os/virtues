/**
 * The days list beside a day page: how it loads. Several things ask for more
 * days at once (the list opening, the day it opens on, a scroll, a pane
 * taller than the list), and each of them waits for the load that is out
 * before it asks again. One that asked again without waiting would run as
 * microtasks only, your server's answer could never be read, and the page
 * would stop.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

vi.mock('$lib/wiki/api', () => ({ listYears: vi.fn(), listDays: vi.fn(), searchDays: vi.fn() }));

const { default: DaysList } = await import('./DaysList.svelte');
const { listYears, listDays } = await import('$lib/wiki/api');

const TODAY = '2031-03-10';
const YESTERDAY = '2031-03-09';

/** The days the server has, newest first. */
const SERVER_DAYS = [
	{ date: '2031-03-09', article: 'A walk to the harbor.' },
	{ date: '2031-03-07', article: null },
	{ date: '2031-01-20', article: 'Snow on the pier.' },
	{ date: '2030-11-02', article: 'The first page.' },
];

/** A load the server has not answered yet. */
type Ask = { start: string; end: string; answer: () => void };
let asks: Ask[] = [];
/** Loads out at once, at most. */
let mostOut = 0;

/** More reads of the list's height than any real load needs: the list is asking without waiting. */
const SPIN_READS = 200;
let heightReads = 0;
let spun = false;
/** The list's height. At 0 it is shorter than its pane, so it keeps loading to the first day. */
let listHeight = 0;

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;

beforeEach(() => {
	vi.useFakeTimers({ toFake: ['Date'] });
	vi.setSystemTime(new Date(2031, 2, 10, 12));
	asks = [];
	mostOut = 0;
	heightReads = 0;
	spun = false;
	listHeight = 0;
	let out = 0;
	vi.mocked(listYears).mockReset();
	vi.mocked(listYears).mockResolvedValue([
		{ year: 2031, days_recorded: 3 },
		{ year: 2030, days_recorded: 1 },
	] as never);
	vi.mocked(listDays).mockReset();
	vi.mocked(listDays).mockImplementation(
		(start, end) =>
			new Promise((resolve) => {
				mostOut = Math.max(mostOut, ++out);
				asks.push({
					start: start!,
					end: end!,
					answer: () => {
						out--;
						resolve(SERVER_DAYS.filter((d) => d.date >= start! && d.date <= end!) as never);
					},
				});
			}),
	);
	// happy-dom lays nothing out, so the test sets the list's height. Counting
	// the reads catches a list that asks again without waiting, and the throw
	// ends its loop so the test fails instead of hanging.
	Object.defineProperty(HTMLElement.prototype, 'scrollHeight', {
		configurable: true,
		get() {
			if (++heightReads > SPIN_READS) {
				spun = true;
				throw new Error('the days list asked again without waiting for its load');
			}
			return listHeight;
		},
	});
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	delete (HTMLElement.prototype as { scrollHeight?: number }).scrollHeight;
	vi.useRealTimers();
	document.body.replaceChildren();
});

/** Let everything that can run without the server run. */
const settle = () => new Promise<void>((r) => setTimeout(r, 0));

/** Answer each load as it comes, until the list asks for no more. */
async function answerAll() {
	await settle();
	let next = 0;
	while (next < asks.length && !spun) {
		asks[next++].answer();
		await settle();
	}
}

function open(current: string | null) {
	mounted = mount(DaysList, { target, props: { current, onOpen: () => {} } });
	flushSync();
}

const row = (date: string) => target.querySelector<HTMLElement>(`[data-row="${date}"]`);

describe('DaysList loading', () => {
	it('opens on yesterday while the first days are still loading', async () => {
		open(YESTERDAY);
		// The years have answered and the first days have not.
		await settle();
		expect(spun).toBe(false);
		expect(asks).toHaveLength(1);
		expect(asks[0]).toMatchObject({ start: '2031-02-23', end: TODAY });

		await answerAll();
		expect(spun).toBe(false);
		expect(mostOut).toBe(1);
		expect(row(YESTERDAY)?.getAttribute('aria-current')).toBe('page');
		// It filled back to the first day the server has.
		expect(row('2030-11-02')).not.toBeNull();
		expect(asks[asks.length - 1].start).toBe('2030-01-01');
	});

	it('waits for the load that is out when the list is scrolled', async () => {
		open(TODAY);
		await settle();
		expect(asks).toHaveLength(1);
		target.querySelector('.body')!.dispatchEvent(new Event('scroll'));
		target.querySelector('.body')!.dispatchEvent(new Event('scroll'));
		await settle();
		expect(spun).toBe(false);
		expect(asks).toHaveLength(1);

		await answerAll();
		expect(spun).toBe(false);
		expect(mostOut).toBe(1);
		expect(row('2030-11-02')).not.toBeNull();
	});

	it('loads down to a day opened from elsewhere, after the load that is out', async () => {
		// The list is taller than its pane, so only the open day asks for more.
		listHeight = 10_000;
		const props = $state({ current: TODAY as string | null, onOpen: () => {} });
		mounted = mount(DaysList, { target, props });
		flushSync();
		await settle();
		expect(asks).toHaveLength(1);

		// The page's own arrows moved to a day older than the first season reaches.
		props.current = '2030-11-02';
		flushSync();
		await settle();
		expect(asks).toHaveLength(1);

		await answerAll();
		expect(spun).toBe(false);
		expect(mostOut).toBe(1);
		expect(asks).toHaveLength(2);
		expect(asks[1]).toMatchObject({ start: '2030-10-19', end: '2030-12-08' });
		expect(row('2030-11-02')?.getAttribute('aria-current')).toBe('page');
	});
});
