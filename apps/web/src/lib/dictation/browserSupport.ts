/**
 * Whether a browser tab can dictate. Kept apart from `browser.ts` so the
 * composer can ask before first paint and load the listening code only when
 * the mic is pressed.
 */

import { isTauri } from '$lib/utils/platform';

/**
 * Whether this browser tab can dictate: it can record the microphone, which
 * a browser allows only on a page loaded over HTTPS or from this computer,
 * and it can run the audio code that reads the samples.
 */
export function canDictateInBrowser(): boolean {
	if (typeof window === 'undefined' || isTauri) return false;
	return (
		window.isSecureContext &&
		typeof navigator.mediaDevices?.getUserMedia === 'function' &&
		typeof AudioWorkletNode === 'function' &&
		typeof WebSocket === 'function'
	);
}
