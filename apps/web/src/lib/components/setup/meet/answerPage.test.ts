// @vitest-environment happy-dom
/**
 * Where Setup ends: the answer's page, the day to read first, and the
 * Welcome home cover that shows once.
 */

import { beforeEach, describe, expect, it } from 'vitest';
import type { SetupMeet, SetupReadingKind } from '$lib/api/client';
import { leadDay, markWelcomeHome, pageFor, routeFor, takeWelcomeHome, welcomeLine } from './answerPage';

const none: SetupReadingKind = { count: 0, minutes: [] };
const many = (count: number): SetupReadingKind => ({ count, minutes: [] });

function meet(over: Partial<SetupMeet> = {}): SetupMeet {
	return {
		pass: { state: 'done', started_at: '2026-11-23T09:00:00Z' },
		days: [
			{ date: '2026-11-22', state: 'written', title: 'A slow Sunday by the river', abstract: '', route: '/day/day_2026-11-22' },
			{ date: '2026-11-21', state: 'written', title: 'Dinner with David', abstract: '', route: '/day/day_2026-11-21' },
		],
		findings: [],
		wall: {
			coming_up: [],
			places: [],
			people: [],
			photos: [],
			sources: [],
			reading: [
				{ date: '2026-11-21', messages: many(300), events: many(2), places: many(4), heart: many(400) },
				{ date: '2026-11-22', messages: many(40), events: none, places: many(1), heart: many(200) },
			],
		},
		...over,
	};
}

beforeEach(() => sessionStorage.clear());

describe('answerPage', () => {
	it('reads first the day with the most records when the compose step chose none', () => {
		expect(leadDay(meet())?.route).toBe('/day/day_2026-11-21');
	});

	it('reads first the day the compose step chose', () => {
		const m = meet({
			compose: {
				state: 'done',
				first_read: { title: 'A slow Sunday by the river', route: '/day/day_2026-11-22', lede: 'You stayed in.' },
				quote: null,
				discoveries: [],
			},
		});
		expect(leadDay(m)?.route).toBe('/day/day_2026-11-22');
		expect(leadDay(m)?.date).toBe('2026-11-22');
	});

	it("opens a day page for days, and /welcome for any other answer that has something", () => {
		const m = meet({ wall: { ...meet().wall!, sources: [{ id: 'messages', label: 'Messages', state: 'read', progress: 1 }] } });
		expect(routeFor(m, null)).toBe('/day/day_2026-11-21');
		expect(routeFor(m, 'days')).toBe('/day/day_2026-11-21');
		expect(routeFor(m, 'ownership')).toBe('/welcome');
	});

	it('goes to the next page with something when the answer has nothing, and to chat with nothing at all', () => {
		expect(pageFor(meet(), 'insights')).toBe('days');
		expect(pageFor(meet(), 'threads'), 'the threads answer has no page of its own').toBe('days');
		const empty = meet({ days: [], wall: { ...meet().wall!, reading: [] } });
		expect(pageFor(empty, 'insights')).toBeNull();
		expect(routeFor(empty, 'insights')).toBe('/chat');
	});

	it('says the day it opens on in the cover', () => {
		expect(welcomeLine(meet(), 'days', 'Sol')).toBe('Sol read your last week and wrote it down. Here is Saturday.');
	});

	it('shows the cover once', () => {
		markWelcomeHome({ who: 'Nick', line: 'Sol read your last week.' });
		expect(takeWelcomeHome()).toEqual({ who: 'Nick', line: 'Sol read your last week.' });
		expect(takeWelcomeHome()).toBeNull();
	});
});
