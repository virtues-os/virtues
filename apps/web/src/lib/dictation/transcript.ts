/**
 * Puts together the words of one dictation session from the parts the
 * transcription stream sends. Models differ in which parts they send:
 *
 * - `transcript-delta`: words that will not change, added to the end.
 * - `transcript-partial`: words still being revised. With no `startSecond`
 *   it is the unsettled end of the text and replaces the last one. With a
 *   `startSecond` it is one stretch of the audio, replaced by a later
 *   partial for the same stretch.
 * - `transcript-final`: a finished stretch, which replaces the deltas and
 *   partials that led up to it.
 * - `finish`: the end of the stream, with the whole text.
 */

export interface StreamPart {
	type: string;
	text?: string;
	delta?: string;
	startSecond?: number;
}

export interface Transcript {
	/** Take in one part. True when the text may have changed. */
	add(part: StreamPart): boolean;
	/** Everything heard so far. */
	text(): string;
}

export function transcript(): Transcript {
	const finals: string[] = [];
	let settled = '';
	let unsettled = '';
	const stretches = new Map<number, string>();
	let whole: string | null = null;

	return {
		add(part) {
			switch (part.type) {
				case 'transcript-delta': {
					const delta = part.delta ?? '';
					settled += delta;
					// The words just settled are still at the front of the last
					// partial until the next one arrives. Take them off, or they
					// show twice.
					if (delta && unsettled.startsWith(delta)) unsettled = unsettled.slice(delta.length);
					return true;
				}
				case 'transcript-partial':
					if (typeof part.startSecond === 'number') stretches.set(part.startSecond, part.text ?? '');
					else unsettled = part.text ?? '';
					return true;
				case 'transcript-final':
					finals.push(part.text ?? '');
					settled = '';
					unsettled = '';
					stretches.clear();
					return true;
				case 'finish':
					if (part.text?.trim()) whole = part.text;
					return true;
				default:
					return false;
			}
		},
		text() {
			if (whole !== null) return tidy(whole);
			const ordered = [...stretches.entries()].sort((a, b) => a[0] - b[0]).map(([, text]) => text);
			return tidy([...finals, settled + unsettled, ...ordered].join(' '));
		},
	};
}

function tidy(text: string): string {
	return text.replace(/\s+/g, ' ').trim();
}
