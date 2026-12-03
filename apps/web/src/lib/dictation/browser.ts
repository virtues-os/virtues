/**
 * Dictation in a browser tab, through the browser's own speech recognition
 * (the Web Speech API). The Mac and phone apps have their own
 * (`$lib/tauri/dictation`, `startPhoneDictation`); this is for a tab, where
 * neither exists.
 *
 * The browser decides where the audio is recognized. Chrome and Safari send
 * it to their makers' speech services, and it never reaches your server.
 * `agents/build/privacy-boundary.md` lists it.
 */

import { isTauri } from '$lib/utils/platform';

/** The part of the Web Speech API used here. TypeScript's DOM types leave it out. */
interface Recognition extends EventTarget {
	continuous: boolean;
	interimResults: boolean;
	lang: string;
	start(): void;
	stop(): void;
	abort(): void;
}
interface ResultEvent extends Event {
	results: ArrayLike<ArrayLike<{ transcript: string }>>;
}
interface ErrorEvent extends Event {
	error: string;
}

function recognizer(): (new () => Recognition) | null {
	if (typeof window === 'undefined' || isTauri) return null;
	const w = window as unknown as { SpeechRecognition?: new () => Recognition; webkitSpeechRecognition?: new () => Recognition };
	return w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null;
}

/** Whether this browser tab can dictate. Firefox, for one, cannot. */
export function canDictateInBrowser(): boolean {
	return recognizer() !== null;
}

const FAILURES: Record<string, string> = {
	'not-allowed': 'Your browser blocked the microphone. Allow it for this site, then try again.',
	'service-not-allowed': 'Your browser blocked the microphone. Allow it for this site, then try again.',
	'audio-capture': 'No microphone was found. Connect one, then try again.',
	network: "Your browser's speech service didn't respond. Check your connection, then try again.",
};

let current: Recognition | null = null;

/**
 * Listen until `stopBrowserDictation`, or until the browser ends the session
 * itself after a silence. `onWords` gets everything heard so far each time it
 * changes, and once more with `final` true when the session is over. Resolves
 * null once listening has started, or a sentence saying why it could not.
 */
export function startBrowserDictation(onWords: (text: string | null, final: boolean) => void): Promise<string | null> {
	const Recognizer = recognizer();
	if (!Recognizer) return Promise.resolve("This browser can't dictate.");
	current?.abort();
	const rec = new Recognizer();
	current = rec;
	rec.continuous = true;
	rec.interimResults = true;
	rec.lang = navigator.language || 'en-US';

	return new Promise((resolve) => {
		let started = false;
		rec.addEventListener('start', () => {
			started = true;
			resolve(null);
		});
		rec.addEventListener('result', (e) => {
			const { results } = e as ResultEvent;
			let text = '';
			for (let i = 0; i < results.length; i++) text += results[i][0].transcript;
			onWords(text.trim(), false);
		});
		rec.addEventListener('error', (e) => {
			const { error } = e as ErrorEvent;
			// Silence and our own stop are how a session ends, not failures.
			if (error === 'no-speech' || error === 'aborted') return;
			if (!started) resolve(FAILURES[error] ?? "Dictation didn't start. Try again in a moment.");
		});
		rec.addEventListener('end', () => {
			if (current === rec) current = null;
			if (!started) resolve("Dictation didn't start. Try again in a moment.");
			else onWords(null, true);
		});
		try {
			rec.start();
		} catch {
			resolve("Dictation didn't start. Try again in a moment.");
		}
	});
}

/** Stop listening. The last words follow through `onWords`. */
export function stopBrowserDictation(): void {
	current?.stop();
}
