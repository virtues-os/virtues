/**
 * A project's story, read from its article's text into what the page draws:
 * an abstract, then sections, each a list of paragraphs of sentences. A
 * sentence carries the records it rests on, which the text holds as links
 * labelled `source` at the sentence's end:
 *
 *   A room was booked [source](/record/calendar_event/ev_1).
 *
 * A sentence you wrote yourself has no such link, and is shown as written.
 */

export interface StorySentence {
	text: string;
	/** The pages of the records it rests on. */
	sources: string[];
}

export interface StorySection {
	heading: string;
	paragraphs: StorySentence[][];
}

export interface ParsedStory {
	abstract: StorySentence[][];
	sections: StorySection[];
}

/** One or more source links in a row, then the sentence's closing mark. */
const SOURCES = /((?:\s*\[source\]\([^)\s]+\))+)([.!?:;,]?)/g;
const ONE_SOURCE = /\[source\]\(([^)\s]+)\)/g;

/** A paragraph's sentences. Text is cut after each run of source links, so each piece is one sentence and its records. */
export function sentencesOf(paragraph: string): StorySentence[] {
	const out: StorySentence[] = [];
	let from = 0;
	for (const m of paragraph.matchAll(SOURCES)) {
		const text = (paragraph.slice(from, m.index) + m[2]).trim();
		const sources = [...m[1].matchAll(ONE_SOURCE)].map((s) => s[1]);
		if (text) out.push({ text, sources: [...new Set(sources)] });
		from = m.index + m[0].length;
	}
	const rest = paragraph.slice(from).trim();
	if (rest) out.push({ text: rest, sources: [] });
	return out;
}

/** Read a story's text. */
export function parseStory(text: string): ParsedStory {
	const story: ParsedStory = { abstract: [], sections: [] };
	for (const block of text.split(/\n{2,}/)) {
		const b = block.trim();
		if (!b) continue;
		const heading = b.match(/^#{1,6}\s+(.*)$/);
		if (heading && !b.includes('\n')) {
			story.sections.push({ heading: heading[1].trim(), paragraphs: [] });
			continue;
		}
		const sentences = sentencesOf(b.replace(/\s*\n\s*/g, ' '));
		if (sentences.length === 0) continue;
		const section = story.sections[story.sections.length - 1];
		if (section) section.paragraphs.push(sentences);
		else story.abstract.push(sentences);
	}
	return story;
}

/** A paragraph as plain text, sources left out. */
export function plain(paragraph: StorySentence[]): string {
	return paragraph.map((s) => s.text).join(' ');
}
