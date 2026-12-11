import { describe, expect, it } from 'vitest';
import { dayPeek, firstParagraph, firstSentence, personPeek } from './peek';

const NOW = new Date(2026, 11, 1, 15, 0);

describe('the card beside the @ menu', () => {
	it('reads the first paragraph of prose, past a heading and a list', () => {
		const md = '# Tuesday\n\n- a list item\n\nRain until **noon**. A quiet [walk](/place/place_1) by the river.\n\nLater text.';
		expect(firstParagraph(md)).toBe('Rain until noon. A quiet walk by the river.');
	});

	it('takes the next sentence when the first is short', () => {
		expect(firstSentence('Rain until noon. A quiet walk by the river. Then dinner.')).toBe('Rain until noon. A quiet walk by the river.');
		expect(firstSentence('A long walk along the river after work, then an early night at home. Later, reading.')).toBe(
			'A long walk along the river after work, then an early night at home.',
		);
		expect(firstSentence('No sentence end')).toBe('No sentence end');
	});

	it('says when you last and first messaged a person, and has no card without either', () => {
		const gloss = {
			id: 'person_1',
			date: '2026-12-02',
			relationship: 'Brother-in-law',
			first_message_on: '2019-03-04',
			first_message_in_group: false,
			last_message_before_on: '2026-11-28',
			window_days: 31,
			days_in_window: 0,
			direct_messages_in_window: 0,
			group_messages_in_window: 0,
		};
		expect(personPeek(gloss, NOW)?.facts).toEqual(['Last message Saturday', 'First message March 2019']);
		expect(personPeek({ ...gloss, first_message_on: null, last_message_before_on: null }, NOW)).toBeNull();
	});

	it("draws a day's hours from its moments, and has no card for an empty day", () => {
		const sky = {
			date: '2026-12-01',
			zone: 'UTC',
			now_hour: 15,
			weather: null,
			moments: [
				{ id: 'm1', kind: 'sleep' as const, start_hour: -1, end_hour: 7, label: 'Sleep', place_id: null, planned: false, url: null, links: [], novelty: null },
				{ id: 'm2', kind: 'event' as const, start_hour: 19, end_hour: 21, label: 'Dinner', place_id: null, planned: true, url: null, links: [], novelty: null },
			],
		};
		const peek = dayPeek(null, sky);
		expect(peek?.spans).toEqual([
			{ from: 0, to: 7, tone: 'sleep', planned: false },
			{ from: 19, to: 21, tone: 'plan', planned: true },
		]);
		expect(peek?.nowHour).toBe(15);
		expect(dayPeek(null, { ...sky, moments: [] })).toBeNull();
	});
});
