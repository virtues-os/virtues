/**
 * The answer's page in the app (/welcome), against an invented setup pass:
 * each answer draws what it is for, and Keep makes a project.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import type { SetupMeet } from '$lib/api/client';
import type { AnswerPage } from './answerPage';

const api = vi.hoisted(() => ({
	ApiError: class ApiError extends Error {
		constructor(
			readonly status: number,
			message: string,
		) {
			super(message);
		}
	},
	acceptProjectSuggestion: vi.fn(),
}));
vi.mock('$lib/api/client', () => api);

const { default: MeetHome } = await import('./MeetHome.svelte');

function meet(over: Partial<SetupMeet> = {}): SetupMeet {
	return {
		pass: { state: 'done', started_at: '2026-11-23T09:00:00Z' },
		days: [
			{ date: '2026-11-22', state: 'writing', title: null, abstract: null, route: null },
			{ date: '2026-11-21', state: 'written', title: 'Seed orders and an early night', abstract: '', route: '/day/day_2026-11-21' },
			{ date: '2026-11-20', state: 'written', title: 'A long run before work', abstract: 'You ran the river path at seven.', route: '/day/day_2026-11-20' },
		],
		findings: [
			{
				id: 'f1',
				sentence: 'You sleep longer on nights after a day without meetings.',
				method: 'Hours asleep after days with and without calendar events, over the last two months.',
				chart: { kind: 'bars', unit: 'hours', series: [{ label: 'No meetings', value: 7.6 }, { label: 'Meetings', value: 6.4 }] },
			},
		],
		suggestions: {
			ordinary: [
				{ id: 's1', name: 'Half marathon training', brief: 'Saturday long runs.', evidence: [{ text: 'your messages with David', route: null }] },
				{ id: 's2', name: 'The garden', brief: 'Seed orders and weekend planting.', evidence: [] },
			],
		},
		wall: {
			coming_up: [],
			places: [],
			people: [],
			photos: [],
			sources: [
				{ id: 'messages', label: 'Messages', state: 'read', progress: 1 },
				{ id: 'health', label: 'Health', state: 'reading', progress: 0.4 },
			],
			sleep: {
				nights: Array.from({ length: 7 }, (_, i) => ({ date: `2026-11-${16 + i}`, hours: 6.9 + (i % 3) * 0.3 })),
				usual: { low: 6.8, high: 7.6 },
			},
		},
		compose: {
			state: 'done',
			first_read: null,
			quote: null,
			tasks: { s1: [{ id: 'k1', title: 'Book the race', from_route: '/mail/m1', from_label: 'Mail · Nov 18' }] },
			discoveries: [{ id: 'd1', title: 'A first swim of the year', line: 'You swam at the beach on Saturday.', routes: ['/day/day_2026-11-21'] }],
		},
		...over,
	};
}

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? '').replace(/\s+/g, ' ');
const button = (label: string) => [...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === label);

function open(page: AnswerPage, m = meet()) {
	const onopen = vi.fn();
	const onkept = vi.fn();
	mounted = mount(MeetHome, { target, props: { meet: m, page, name: 'Sol', onopen, onkept } });
	flushSync();
	return { onopen, onkept };
}

beforeEach(() => {
	vi.clearAllMocks();
	api.acceptProjectSuggestion.mockResolvedValue({ project_id: 'p1', route: '/project/p1' });
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

describe('MeetHome, the answer\'s page in the app', () => {
	it('writes a day in full, and the rest of the week beside it', () => {
		const { onopen } = open('days');
		// No reading and no first read: the newest day written.
		expect(target.querySelector('h2')?.textContent).toBe('Seed orders and an early night');
		const week = [...target.querySelectorAll('.home-week li')].map((li) => li.textContent?.replace(/\s+/g, ' ').trim());
		expect(week).toEqual(['Sunday Writing now', 'Friday A long run before work']);
		target.querySelector<HTMLAnchorElement>('a[href="/day/day_2026-11-20"]')!.click();
		expect(onopen).toHaveBeenCalledWith('/day/day_2026-11-20');
	});

	it('shows the quantified self each night beside their usual range, and the findings', () => {
		open('numbers');
		expect(target.querySelectorAll('.home-sleep-chart rect.night')).toHaveLength(7);
		expect(text()).toContain('Last night, within your usual range');
		expect(text()).toContain('7.6 hours');
	});

	it('shows insights with how each was worked out, then what else was noticed', () => {
		open('insights');
		expect(text()).toContain('Hours asleep after days with and without calendar events, over the last two months.');
		expect(text()).toContain('Also noticed');
		expect(text()).toContain('A first swim of the year');
	});

	it('lists the projects found with their first task, and Keep makes one a project', async () => {
		const { onkept } = open('threads');
		expect([...target.querySelectorAll('.home-project-name')].map((n) => n.textContent)).toEqual([
			'Half marathon training',
			'The garden',
		]);
		expect(text()).toContain('Next · Book the race');
		expect(text()).toContain('From your messages with David');
		button('Keep')!.click();
		await Promise.resolve();
		await Promise.resolve();
		flushSync();
		expect(api.acceptProjectSuggestion).toHaveBeenCalledWith('s1', ['k1']);
		expect(onkept).toHaveBeenCalled();
		expect(button('Kept')).toBeDefined();
	});

	it('says when a project could not be kept, and offers Keep again', async () => {
		api.acceptProjectSuggestion.mockRejectedValue(new Error('offline'));
		open('threads');
		button('Keep')!.click();
		await Promise.resolve();
		await Promise.resolve();
		flushSync();
		expect(text()).toContain("Your server couldn't start this project. Try again.");
		expect([...target.querySelectorAll('button')].filter((b) => b.textContent?.trim() === 'Keep')).toHaveLength(2);
	});

	it('shows what your server has read for someone who came for their data', () => {
		open('ownership');
		const rows = [...target.querySelectorAll('.home-source')].map((li) => li.textContent?.replace(/\s+/g, ' ').trim());
		expect(rows).toEqual(['Messages Read through', 'Health Reading']);
	});
});
