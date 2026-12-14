/**
 * Reading your last week: the days in order, a written day's title under
 * it, the status line, and the week's true counts.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import type { SetupMeet, SetupReadingKind } from '$lib/api/client';

// The counts jump to their totals, as they do under reduced motion.
vi.mock('$lib/stores/motion.svelte', () => ({ reducedMotion: () => true }));

const { default: MeetWait } = await import('./MeetWait.svelte');

const none: SetupReadingKind = { count: 0, minutes: [] };
const kind = (count: number, minutes: number[]): SetupReadingKind => ({ count, minutes });

function meet(over: { days?: SetupMeet['days']; reading?: boolean } = {}): SetupMeet {
	const days: SetupMeet['days'] = over.days ?? [
		{ date: '2026-12-08', state: 'writing', title: null, abstract: null, route: null },
		{ date: '2026-12-07', state: 'written', title: 'A full day at the studio', abstract: null, route: '/day/2026-12-07' },
		{ date: '2026-12-06', state: 'written', title: 'Seed orders and an early night', abstract: null, route: '/day/2026-12-06' },
	];
	return {
		pass: { state: 'running', started_at: '2026-12-09T09:00:00Z' },
		days,
		findings: [],
		suggestions: { ordinary: [] },
		wall: {
			coming_up: [],
			places: [],
			people: [],
			photos: [],
			sources: [],
			reading:
				over.reading === false
					? undefined
					: [
							{ date: '2026-12-06', messages: kind(1200, [540, 600]), events: kind(1, [780]), places: none, heart: kind(1, [420]) },
							{ date: '2026-12-07', messages: kind(642, [610]), events: none, places: kind(3, [480, 720, 1140]), heart: none },
							{ date: '2026-12-08', messages: none, events: none, places: none, heart: none },
						],
		},
	};
}

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? '').replace(/\s+/g, ' ');

function open(m: SetupMeet | null) {
	mounted = mount(MeetWait, { target, props: { meet: m, onleave: vi.fn() } });
	flushSync();
}

/** One animation frame, for the counts. */
async function frame() {
	await new Promise((r) => requestAnimationFrame(() => r(null)));
	flushSync();
}

beforeEach(() => {
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

describe('MeetWait, reading your last week', () => {
	it('lays the days out oldest first, with a title under each written day only', () => {
		open(meet());
		const names = [...target.querySelectorAll('.week-names li')].map((li) => li.textContent?.trim());
		expect(names).toEqual(['Sun 6', 'Mon 7', 'Tue 8']);
		const titles = [...target.querySelectorAll('.week-titles li')].map((li) => li.textContent?.trim());
		expect(titles).toEqual(['Seed orders and an early night', 'A full day at the studio', '']);
	});

	it('says which day is written and which is next', () => {
		open(meet());
		expect(text()).toContain('Monday is written. Tuesday is next.');
	});

	it('says the week is written once every day is', () => {
		open(
			meet({
				days: [
					{ date: '2026-12-07', state: 'written', title: 'A full day at the studio', abstract: null, route: null },
					{ date: '2026-12-06', state: 'written', title: 'Seed orders and an early night', abstract: null, route: null },
				],
			}),
		);
		expect(text()).toContain('Your week is written.');
	});

	it('counts the whole week, not the dots it was sent, and leaves out kinds with none', async () => {
		open(meet());
		await frame();
		expect(text()).toContain('1,842 messages');
		expect(text()).toContain('1 event');
		expect(text()).toContain('3 places');
		expect(text()).toContain('1 heart reading');
		expect(text()).not.toContain('0 ');
	});

	it('draws the days with no counts for a server older than the reading', async () => {
		open(meet({ reading: false }));
		await frame();
		expect(target.querySelectorAll('.week-names li')).toHaveLength(3);
		expect(target.querySelector('.counts')).toBeNull();
		expect(text()).not.toContain('Each dot is something');
	});

	it('keeps the way out', () => {
		open(meet());
		expect(text()).toContain('Your server keeps going if you leave.');
		expect([...target.querySelectorAll('button')].some((b) => b.textContent?.trim() === 'Open Virtues now')).toBe(true);
	});
});
