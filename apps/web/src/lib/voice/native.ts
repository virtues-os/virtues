/**
 * The iPhone app's voice transport. The audio plugin (`VoiceSession.swift`)
 * opens the gateway's socket, reads the microphone from the recorder's tap,
 * plays the model's voice on the recorder's engine, and sends what happens
 * back over a channel in the shape of `TransportEvent`. This file only
 * forwards: it never talks to your server.
 */

import { isIOS, isTauri } from '$lib/utils/platform';
import { shellSupports } from '$lib/tauri/bridge';
import { VoiceError } from './session';
import type { TransportEvent, VoiceSession, VoiceTransport } from './transport';
import { tellInstructions } from './wire';

/** The surface that added `plugin:audio|voice_open` and its siblings. */
export const PHONE_VOICE_SURFACE = 27;

/** Whether this phone app has the voice commands. */
export async function canTalkOnPhone(): Promise<boolean> {
	if (!isTauri || !isIOS) return false;
	return shellSupports(PHONE_VOICE_SURFACE);
}

export default function createNativeTransport(): VoiceTransport {
	let emitTo: ((event: TransportEvent) => void) | null = null;
	let ended = false;

	/** Pass an event on, and nothing after the first `ended`. */
	const forward = (event: TransportEvent) => {
		if (ended) return;
		if (event.type === 'ended') ended = true;
		emitTo?.(event);
	};

	const call = async (cmd: string, args?: Record<string, unknown>) => {
		const { invoke } = await import('@tauri-apps/api/core');
		await invoke(`plugin:audio|${cmd}`, args);
	};

	const fireAndForget = (cmd: string, args?: Record<string, unknown>) => {
		if (ended) return;
		call(cmd, args).catch((e) => console.error(`[voice] ${cmd} failed:`, e));
	};

	return {
		canMute: false,
		async open(session: VoiceSession, emit: (event: TransportEvent) => void) {
			if (!(await canTalkOnPhone())) {
				throw new VoiceError('To talk, update the Virtues app.');
			}
			emitTo = emit;
			ended = false;
			const { invoke, Channel } = await import('@tauri-apps/api/core');
			const onEvent = new Channel<TransportEvent>();
			onEvent.onmessage = forward;
			try {
				await invoke('plugin:audio|voice_open', { session, onEvent });
			} catch (e) {
				ended = true;
				// The plugin rejects with a sentence the page can show.
				throw typeof e === 'string' && e.trim() ? new VoiceError(e) : e;
			}
		},

		toolResult(callId: string, name: string, output: string) {
			fireAndForget('voice_tool_result', { callId, name, output });
		},

		tell(text: string) {
			fireAndForget('voice_tell', { text: tellInstructions(text) });
		},

		// TODO(2026-12-09): migrate to a `voice_mute` command in VoiceSession.swift
		// that stops sending the recorder's tap frames. Until then the phone keeps
		// sending while muted, and live mode's Mute is hidden on the phone.
		setMuted() {},

		// TODO(2026-12-09): migrate to a `voice_update` command in
		// VoiceSession.swift that sends `session-update` with new instructions.
		// Until then the phone's session keeps the "Looking at:" line it opened with.
		updateInstructions() {},

		close() {
			if (ended) return;
			call('voice_close').catch((e) => {
				console.error('[voice] voice_close failed:', e);
				// The phone did not answer, so no `ended` will come from it.
				forward({ type: 'ended', reason: 'closed' });
			});
		}
	};
}
