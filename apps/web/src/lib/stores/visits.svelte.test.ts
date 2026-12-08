// Which routes count as a visit, and to what. The ids here are invented.
import { describe, expect, it } from 'vitest';
import { pickQuery, pickWeight, visitOf } from './visits.svelte';

describe('visitOf', () => {
	it('reads every kind search finds', () => {
		expect(visitOf('/chat/c1')).toEqual({ kind: 'chat', id: 'c1' });
		expect(visitOf('/person/person_nick')).toEqual({ kind: 'person', id: 'person_nick' });
		expect(visitOf('/org/o1')).toEqual({ kind: 'org', id: 'o1' });
		expect(visitOf('/object/t1')).toEqual({ kind: 'object', id: 't1' });
		expect(visitOf('/day/day_2026-03-04')).toEqual({ kind: 'day', id: 'day_2026-03-04' });
		expect(visitOf('/bookmark/b1')).toEqual({ kind: 'bookmark', id: 'b1' });
		expect(visitOf('/photo/p1?x=1')).toEqual({ kind: 'photo', id: 'p1' });
		expect(visitOf('/record/data_calendar_event/e1')).toEqual({ kind: 'record', id: 'data_calendar_event/e1' });
		expect(visitOf('/site/tea-log')).toEqual({ kind: 'skill', id: 'tea-log' });
	});

	it('keeps no visit for lists and years', () => {
		expect(visitOf('/bookmarks')).toBeNull();
		expect(visitOf('/day')).toBeNull();
		expect(visitOf('/year/2026')).toBeNull();
		expect(visitOf('/recents')).toBeNull();
	});
});

describe('picks', () => {
	it('keep the typed text the way the box does', () => {
		expect(pickQuery('  Maya   Chen ')).toBe('maya chen');
	});

	it('weigh the same text fully and a shorter or longer one by half', () => {
		expect(pickWeight('ma', 'ma')).toBe(1);
		expect(pickWeight('maya', 'ma')).toBe(0.5);
		expect(pickWeight('ma', 'may')).toBe(0.5);
		expect(pickWeight('ma', 'no')).toBe(0);
		expect(pickWeight('ma', '')).toBe(0);
	});
});
