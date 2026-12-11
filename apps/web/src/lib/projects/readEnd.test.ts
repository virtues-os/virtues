import { describe, expect, it } from 'vitest';
import { readEnd } from './readEnd';

const NOW = new Date(2030, 4, 15, 9, 0); // May 15, 2030

function read(s: string) {
	const r = readEnd(s, NOW);
	return r ? { ...r.target, words: s.slice(...r.mark) } : null;
}

describe('readEnd', () => {
	it('reads a month after a leading word as that month, this year or next', () => {
		expect(read('Training for the lakeside half in March. Three runs a week.')).toEqual({ on: '2031-03-01', span: 'month', words: 'March' });
		expect(read('Paint the porch by the end of June')).toEqual({ on: '2030-06-01', span: 'month', words: 'June' });
		expect(read('Finish the shelves before May')).toEqual({ on: '2030-05-01', span: 'month', words: 'May' });
	});

	it('uses a year as written', () => {
		expect(read('Learn to sail by August 2032')).toEqual({ on: '2032-08-01', span: 'month', words: 'August 2032' });
		expect(read('Move by Sept 3, 2031')).toEqual({ on: '2031-09-03', span: 'day', words: 'Sept 3, 2031' });
	});

	it('reads a month and day as the next time that day comes round', () => {
		expect(read('Nick turns forty on June 12')).toEqual({ on: '2030-06-12', span: 'day', words: 'June 12' });
		expect(read('The recital is Feb 2nd')).toEqual({ on: '2031-02-02', span: 'day', words: 'Feb 2nd' });
	});

	it('leaves a month name with no leading word alone', () => {
		expect(read('I may run more this year')).toBeNull();
		expect(read('A garden for March flowers')).toBeNull();
		expect(read('Kitchen remodel')).toBeNull();
	});
});
