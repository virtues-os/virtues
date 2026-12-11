/**
 * transcript.ts - a recorded conversation's words as speaker turns.
 *
 * Two kinds of tag reach `data_communication_transcription.text`. The phone's
 * recorder writes "[Speaker]:", "[Speaker 2]:" and so on: it tells voices apart
 * and does not say who they are. A meeting source (skills/src/meeting.rs) writes
 * the name its vendor gave each speaker, "[Priya Raman]:". Both put one tag at
 * every change of speaker, at the start of a line or inline.
 */

export type Turn = {
	/** The tag's words, or null for words before any tag. */
	speaker: string | null;
	text: string;
};

/** A tag: up to 60 characters in square brackets, then a colon. */
const TAG = /\[([^\[\]\n]{1,60})\]:\s*/g;

/** The recorder's tags carry no name, only a number. */
const UNNAMED = /^Speaker(?: \d+)?$/;

/** A chunk's turns, in order, each with the tag it followed. */
export function taggedTurns(text: string | null): Turn[] {
	const s = text ?? "";
	const turns: Turn[] = [];
	let speaker: string | null = null;
	let from = 0;
	for (const m of s.matchAll(TAG)) {
		push(turns, speaker, s.slice(from, m.index));
		speaker = canonical(m[1].trim());
		from = m.index + m[0].length;
	}
	push(turns, speaker, s.slice(from));
	return turns;
}

function push(turns: Turn[], speaker: string | null, raw: string) {
	const text = raw.trim();
	if (text) turns.push({ speaker, text });
}

/** A chunk's turns as text alone, with the tags dropped. */
export function speakerTurns(text: string | null): string[] {
	return taggedTurns(text).map((t) => t.text);
}

/** The recorder writes its first voice as "[Speaker]" or "[Speaker 1]"; both are Speaker 1. */
function canonical(tag: string): string {
	return tag === "Speaker" ? "Speaker 1" : tag;
}

/** Whether a tag is the recorder's numbered voice rather than a person's name. */
export function isUnnamed(speaker: string): boolean {
	return UNNAMED.test(speaker);
}

export type SpeakerShare = { speaker: string; words: number; share: number };

/** Each speaker's words, and their share of all tagged words, in the order they first spoke. */
export function wordShares(turns: Turn[]): SpeakerShare[] {
	const words = new Map<string, number>();
	for (const t of turns) {
		if (!t.speaker) continue;
		words.set(t.speaker, (words.get(t.speaker) ?? 0) + t.text.split(/\s+/).filter(Boolean).length);
	}
	const total = [...words.values()].reduce((a, b) => a + b, 0);
	return [...words].map(([speaker, n]) => ({ speaker, words: n, share: total ? n / total : 0 }));
}
