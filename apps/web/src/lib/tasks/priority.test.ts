import { describe, expect, it } from 'vitest';
import { findPriority, priorityLabel } from './priority';

describe('findPriority', () => {
	it('finds a priority and where it sits', () => {
		const text = 'Pick up dry cleaning tomorrow, low priority';
		expect(findPriority(text)).toEqual({ priority: 'low', start: 31, end: text.length });
	});

	it('reads "urgent" as high and "no rush" as low', () => {
		expect(findPriority('Call the bank, urgent, before friday')?.priority).toBe('high');
		expect(findPriority('Renew the passport, no rush')?.priority).toBe('low');
	});

	it('finds nothing in a word that only starts like one', () => {
		expect(findPriority('Prioritize the garden plan')).toBeNull();
	});
});

describe('priorityLabel', () => {
	it('says the word with "priority"', () => {
		expect(priorityLabel('medium')).toBe('Medium priority');
	});
});
