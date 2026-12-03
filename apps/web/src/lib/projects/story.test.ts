import { describe, expect, it } from 'vitest';
import { parseStory, plain, sentencesOf } from './story';

const TEXT = [
	'Your talk is set for 2:30 PM on March 3 [source](/record/content_document/doc_change). A room is booked [source](/record/content_document/doc_inn).',
	'## Accepting the invitation',
	'On February 3 the conference asked you for a talk, and you accepted [source](/record/content_document/doc_invite).',
	'## Preparing',
	'A dry run with Maya was on your calendar [source](/record/calendar_event/ev_dry) [source](/conversation/msess_2). It ran long.\nYou cut the pricing section [source](/conversation/msess_2).',
].join('\n\n');

describe('parseStory', () => {
	it('reads the abstract, then each section with its paragraphs', () => {
		const story = parseStory(TEXT);
		expect(story.abstract.map(plain)).toEqual(['Your talk is set for 2:30 PM on March 3. A room is booked.']);
		expect(story.sections.map((s) => s.heading)).toEqual(['Accepting the invitation', 'Preparing']);
		expect(story.sections[1].paragraphs).toHaveLength(1);
	});

	it('gives each sentence the records it rests on', () => {
		const [first, second] = parseStory(TEXT).abstract[0];
		expect(first).toEqual({ text: 'Your talk is set for 2:30 PM on March 3.', sources: ['/record/content_document/doc_change'] });
		expect(second.sources).toEqual(['/record/content_document/doc_inn']);
	});

	it('keeps two records on one sentence, and shows a sentence with none as written', () => {
		const sentences = parseStory(TEXT).sections[1].paragraphs[0];
		expect(sentences).toEqual([
			{ text: 'A dry run with Maya was on your calendar.', sources: ['/record/calendar_event/ev_dry', '/conversation/msess_2'] },
			{ text: 'It ran long. You cut the pricing section.', sources: ['/conversation/msess_2'] },
		]);
	});

	it('reads text with no sources at all', () => {
		expect(sentencesOf('You wrote this yourself. It has two sentences.')).toEqual([
			{ text: 'You wrote this yourself. It has two sentences.', sources: [] },
		]);
		expect(parseStory('').abstract).toEqual([]);
	});
});
