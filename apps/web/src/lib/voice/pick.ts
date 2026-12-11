/**
 * Which transport a voice session uses here, and whether this device can
 * talk at all. The iPhone app plays and records through its own audio
 * plugin (`native.ts`), which shares the microphone with the recorder and
 * keeps AirPods on the route. Everywhere else the browser's Web Audio does
 * it (`browser.ts`). Both load only when a session starts.
 */

import { boxApiVersion } from '$lib/boxApi';
import { isIOS } from '$lib/utils/platform';
import type { VoiceTransport } from './transport';

/** The server API version with the voice routes (`virtues-core/src/api_version.rs`). */
const VOICE_MIN_API = 26;

/** Whether a session can start here. On the iPhone app, only a build with
 * the voice commands can. */
export async function canTalk(): Promise<boolean> {
	if (typeof window === 'undefined') return false;
	// A server older than the voice routes would only answer "update". One
	// that could not be asked is not counted as old: a blip at load would
	// otherwise hide voice for the whole page.
	const api = await boxApiVersion();
	if (api !== null && api < VOICE_MIN_API) return false;
	if (isIOS) {
		const { canTalkOnPhone } = await import('./native');
		return canTalkOnPhone();
	}
	return (
		window.isSecureContext &&
		typeof navigator.mediaDevices?.getUserMedia === 'function' &&
		typeof AudioWorkletNode === 'function' &&
		typeof WebSocket === 'function'
	);
}

export async function pickTransport(): Promise<VoiceTransport> {
	if (isIOS) return (await import('./native')).default();
	const { createBrowserTransport } = await import('./browser');
	return createBrowserTransport();
}
