import { describe, expect, it } from 'vitest';
import { eveningClose, laterDay, SETTLED_SAID } from './letter-settle';

const now = new Date(2026, 10, 24, 19, 0);

describe('laterDay', () => {
	it('moves a task due today or before to tomorrow', () => {
		expect(laterDay('2026-11-24', now)).toBe('2026-11-25');
		expect(laterDay('2026-11-20', now)).toBe('2026-11-25');
		expect(laterDay(null, now)).toBe('2026-11-25');
	});
	it('moves a task due later a week on', () => {
		expect(laterDay('2026-11-27', now)).toBe('2026-12-04');
	});
	it('says where it went', () => {
		expect(SETTLED_SAID.later('2026-11-25', now)).toBe('Moved to tomorrow');
		expect(SETTLED_SAID.later('2026-12-04', now)).toBe('Moved to next week');
	});
});

describe('eveningClose', () => {
	it('names what you settled and what is still open', () => {
		expect(eveningClose(['order the cake'], ['feed the starter', 'call Nick'])).toBe(
			'Settled here today: order the cake. Still open from today: feed the starter and call Nick. Tomorrow’s letter starts with them.',
		);
	});
	it('keeps a long list short', () => {
		expect(eveningClose([], ['a', 'b', 'c', 'd', 'e'])).toBe('Still open from today: a, b, c and the rest of today’s list. Tomorrow’s letter starts with them.');
	});
	it('says when nothing carries over', () => {
		expect(eveningClose(['order the cake'], [])).toBe('Settled here today: order the cake. Nothing from today carries into tomorrow’s letter.');
	});
});
