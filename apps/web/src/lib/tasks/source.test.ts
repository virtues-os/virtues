import { describe, expect, it } from 'vitest';
import { sourceLine, withSource, withoutSource } from './source';

describe("a task's source line", () => {
	const url = '/page/page_abc';

	it('follows what was written, and stands alone when nothing was', () => {
		expect(withSource('Buy the paper first.', url, 'Gift ideas')).toBe('Buy the paper first.\n\nFrom [Gift ideas](/page/page_abc)');
		expect(withSource(null, url, 'Gift ideas')).toBe('From [Gift ideas](/page/page_abc)');
		expect(withSource('Only this.', null)).toBe('Only this.');
	});

	it('comes off before a save, whatever the source was called when it was drawn', () => {
		const shown = withSource('Buy the paper first.', url);
		expect(withoutSource(shown, url).trim()).toBe('Buy the paper first.');
		expect(withoutSource(`Notes\n\n${sourceLine(url, 'A [bracketed] name')}`, url)).toBe('Notes');
		expect(withoutSource('From [Gift ideas](</page/page_abc>)', url)).toBe('');
	});

	it('is not added twice, and a link to somewhere else is left alone', () => {
		const once = withSource('Notes', url, 'Gift ideas');
		expect(withSource(once, url, 'Gift ideas')).toBe(once);
		const other = 'Notes\n\nFrom [a shop](https://example.com/paper)';
		expect(withoutSource(other, url)).toBe(other);
	});
});
