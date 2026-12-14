import { describe, expect, it } from 'vitest';
import { kindGlyph, kindIcon } from './iconHelpers';

describe('kindGlyph', () => {
	it("gives each kind Recents lists the glyph of its door", () => {
		expect(kindGlyph('/chat/c-1')).toBe('chats');
		expect(kindGlyph('/page/p-1')).toBe('pages');
		expect(kindGlyph('/project/t-1')).toBe('projects');
		expect(kindGlyph('/site/garden')).toBe('skills');
		expect(kindGlyph('/skill/garden')).toBe('skills');
	});

	it('gives a web page the globe, open in the app or as an address', () => {
		expect(kindGlyph('/web/w-1')).toBe('wiki');
		expect(kindGlyph('https://example.com/a')).toBe('wiki');
	});

	it('falls back to the page glyph', () => {
		expect(kindGlyph('/somewhere/else')).toBe('pages');
		expect(kindIcon('/chat/c-1')).toBe('atlas:chats');
	});
});
