/**
 * The iPhone app's voice transport. The audio plugin (`VoiceSession.swift`)
 * opens the gateway's socket, reads the microphone from the recorder's tap,
 * plays the model's voice on the recorder's engine, and sends what happens
 * back over a channel in the shape of `TransportEvent`. The transport only
 * forwards. A session's requests to your server also go through the app
 * (`postViaPhone`), over the app's own connection.
 */

import { ApiError } from '$lib/api/client';
import { isIOS, isTauri } from '$lib/utils/platform';
import { shellSupports } from '$lib/tauri/bridge';
import { VoiceError } from './session';
import type { TransportEvent, VoiceSession, VoiceTransport } from './transport';

/** The surface that added `plugin:audio|voice_open` and its siblings. */
export const PHONE_VOICE_SURFACE = 27;

/** Whether this phone app has the voice commands. */
export async function canTalkOnPhone(): Promise<boolean> {
	if (!isTauri || !isIOS) return false;
	return shellSupports(PHONE_VOICE_SURFACE);
}

/** The surface from which the phone plays a session's close sound itself (`VoiceCue.swift`). */
export const PHONE_CLOSE_SOUND_SURFACE = 29;

/**
 * Whether this phone app plays the sound that ends a session. The page's own
 * audio starts only after a press, which a session opened by "Hey Virtues"
 * never has, so the phone plays it and the page stays silent.
 */
export async function phonePlaysCloseSound(): Promise<boolean> {
	if (!isTauri || !isIOS) return false;
	return shellSupports(PHONE_CLOSE_SOUND_SURFACE);
}

/**
 * Whether this phone app sends a voice session's requests itself
 * (`voice_request`). The page's own `fetch` stops getting answers soon after
 * the phone is locked, and "Hey Virtues" has to work there.
 */
export async function phoneSendsVoiceRequests(): Promise<boolean> {
	if (!isTauri || !isIOS) return false;
	return shellSupports(PHONE_CLOSE_SOUND_SURFACE);
}

/**
 * POST one of a voice session's requests through the phone app. Answers and
 * fails as `request` in `$lib/api/client` does: the parsed body, or an
 * `ApiError` with the status. A request the app could not send rejects with
 * the app's sentence.
 */
export async function postViaPhone<T>(path: string, body: unknown, signal?: AbortSignal): Promise<T> {
	signal?.throwIfAborted();
	const { invoke } = await import('@tauri-apps/api/core');
	const sent = invoke<{ status: number; body: unknown }>('voice_request', { path, body });
	const answer = await (signal
		? Promise.race([
				sent,
				new Promise<never>((_, reject) =>
					signal.addEventListener('abort', () => reject(signal.reason), { once: true }),
				),
			])
		: sent);
	if (answer.status < 200 || answer.status >= 300) {
		const parsed = answer.body as { error?: string; message?: string } | null;
		throw new ApiError(answer.status, parsed?.error || parsed?.message || `HTTP ${answer.status}`, answer.body);
	}
	return answer.body as T;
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

		tell(instructions: string) {
			fireAndForget('voice_tell', { text: instructions });
		},

		// TODO(2026-12-09): migrate to a `voice_mute` command in VoiceSession.swift
		// that stops sending the recorder's tap frames. Until then the phone keeps
		// sending while muted, and live mode's Mute is hidden on the phone.
		setMuted() {},

		// TODO(2026-12-09): migrate to a `voice_update` command in
		// VoiceSession.swift that sends `session-update` with new instructions.
		// Until then the phone's session keeps the "Looking at:" line it opened with.
		updateInstructions() {},

		// Also called for a transport that never opened, when the session could
		// not start: the phone then knows a wake it greeted got no session.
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
