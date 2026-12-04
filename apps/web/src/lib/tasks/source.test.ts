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

	it('comes off from the middle too, so text written under it does not store it', () => {
		const edited = `Notes\n\n${sourceLine(url, 'Gift ideas')}\n\nMore notes`;
		expect(withoutSource(edited, url)).toBe('Notes\n\nMore notes');
		expect(withSource(edited, url, 'Gift ideas')).toBe('Notes\n\nMore notes\n\nFrom [Gift ideas](/page/page_abc)');
		expect(withoutSource(`${sourceLine(url, 'Gift ideas')} and wrap it`, url)).toBe('and wrap it');
	});

	it('is a plain link when the source has no name, and that comes off too', () => {
		expect(sourceLine(url)).toBe('[Where this came from](/page/page_abc)');
		expect(withoutSource(withSource('Notes', url), url)).toBe('Notes');
	});

	it("comes off the editor's own spelling of the line, which escapes more of a name", () => {
		expect(withoutSource('Notes\n\nFrom [Q4\\_plan](/page/page_abc)', url)).toBe('Notes');
	});

	it('is not added twice, and a link to somewhere else is left alone', () => {
		const once = withSource('Notes', url, 'Gift ideas');
		expect(withSource(once, url, 'Gift ideas')).toBe(once);
		const other = 'Notes\n\nFrom [a shop](https://example.com/paper)';
		expect(withoutSource(other, url)).toBe(other);
	});
});
