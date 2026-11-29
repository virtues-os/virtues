import { describe, expect, it } from 'vitest';
import { readCapture } from './capture';

// A Wednesday.
const NOW = new Date(2026, 2, 11, 9, 0);

describe('the capture line', () => {
	it('drops the words before a to-do and reads the day off the end', () => {
		expect(readCapture('i need to do laundry next week', NOW)).toEqual({ title: 'Do laundry', due_on: '2026-03-16', planned_at: null });
		expect(readCapture('Remember to call the tile shop tomorrow 5pm', NOW)).toMatchObject({ title: 'Call the tile shop', due_on: null, planned_at: new Date(2026, 2, 12, 17).toISOString() });
		expect(readCapture('we should clean the gutters this weekend', NOW)).toMatchObject({ title: 'Clean the gutters', due_on: '2026-03-14' });
		expect(readCapture('Call the dentist tomorrow.', NOW)).toMatchObject({ title: 'Call the dentist', due_on: '2026-03-12' });
		expect(readCapture('clean the garage next weekend', NOW)).toMatchObject({ title: 'Clean the garage', due_on: '2026-03-21' });
	});

	it('keeps a plain line as it was typed, with a capital', () => {
		expect(readCapture('buy seed trays', NOW)).toEqual({ title: 'Buy seed trays', due_on: null, planned_at: null });
		expect(readCapture('  Oil the hinges.  ', NOW)).toEqual({ title: 'Oil the hinges', due_on: null, planned_at: null });
	});

	it('leaves the words in when nothing else would be left', () => {
		expect(readCapture('i need to', NOW).title).toBe('I need to');
	});
});
