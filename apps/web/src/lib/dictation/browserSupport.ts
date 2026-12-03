/**
 * Whether a browser tab can dictate, and the browser's recognizer. Kept apart
 * from `browser.ts` so the composer can ask before first paint and load the
 * listening code only when the mic is pressed.
 */

import { isTauri } from '$lib/utils/platform';

/** The part of the Web Speech API used here. TypeScript's DOM types leave it out. */
export interface Recognition extends EventTarget {
	continuous: boolean;
	interimResults: boolean;
	lang: string;
	start(): void;
	stop(): void;
	abort(): void;
}

export function recognizer(): (new () => Recognition) | null {
	if (typeof window === 'undefined' || isTauri) return null;
	const w = window as unknown as { SpeechRecognition?: new () => Recognition; webkitSpeechRecognition?: new () => Recognition };
	return w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null;
}

/** Whether this browser tab can dictate. Firefox, for one, cannot. */
export function canDictateInBrowser(): boolean {
	return recognizer() !== null;
}
