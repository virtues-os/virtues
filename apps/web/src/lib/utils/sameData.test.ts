import { describe, expect, it } from 'vitest';
import { sameData } from './sameData';

describe('sameData', () => {
	it('is true for equal data in new objects and false for any change', () => {
		const a = [{ id: 'p1', title: 'Moving', tags: ['home'] }];
		expect(sameData(a, [{ id: 'p1', title: 'Moving', tags: ['home'] }])).toBe(true);
		expect(sameData(a, [{ id: 'p1', title: 'Moving house', tags: ['home'] }])).toBe(false);
		expect(sameData(a, [])).toBe(false);
		expect(sameData(null, null)).toBe(true);
	});
});
