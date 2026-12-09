/**
 * Which transport a voice session uses here, and whether this device can
 * talk at all. The iPhone app plays and records through its own audio
 * plugin (`native.ts`), which shares the microphone with the recorder and
 * keeps AirPods on the route. Everywhere else the browser's Web Audio does
 * it (`browser.ts`). Both load only when a session starts.
 */

import { isIOS } from '$lib/utils/platform';
import type { VoiceTransport } from './transport';

/** Whether a session can start here. On the iPhone app, only a build with
 * the voice commands can. */
export async function canTalk(): Promise<boolean> {
	if (typeof window === 'undefined') return false;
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
