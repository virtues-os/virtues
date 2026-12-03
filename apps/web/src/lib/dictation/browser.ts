/**
 * Dictation in a browser tab. The Mac and phone apps have their own
 * (`$lib/tauri/dictation`, `startPhoneDictation`); this is for a tab.
 *
 * The tab records the microphone and streams the audio to the Vercel AI
 * Gateway's transcription WebSocket, which returns words while you talk. Your
 * server gives the tab a single-use token for one session
 * (`POST /api/dictation/token`); the audio itself goes from the browser to
 * the gateway and on to the model's provider, with zero data retention
 * pinned into the token. `agents/build/privacy-boundary.md` lists it.
 */

import { ApiError, request } from '$lib/api/client';
import captureWorkletUrl from './captureWorklet.js?url';
import { resampler } from './pcm';
import { transcript, type StreamPart } from './transcript';

/** What the server answers with: where to stream, and the token that opens it. */
interface Session {
	token: string;
	url: string;
	sample_rate: number;
}

/** The gateway's names for its transcription stream. They change together, if ever. */
const SUBPROTOCOL = 'ai-gateway-transcription.v1';
const AUTH_SUBPROTOCOL_PREFIX = 'ai-gateway-auth.';
const START_FRAME = 'transcription-stream.start';
const AUDIO_DONE_FRAME = 'transcription-stream.audio-done';

/** A session ends itself after this long, so a mic left on does not stream for hours. */
const LONGEST_SESSION_MS = 5 * 60 * 1000;
/** How long to wait for the last words after the mic stops. */
const LAST_WORDS_MS = 3000;

const NOT_STARTED = "Dictation didn't start. Try again in a moment.";
const MIC_FAILURES: Record<string, string> = {
	NotAllowedError: 'Your browser blocked the microphone. Allow it for this site, then try again.',
	SecurityError: 'Your browser blocked the microphone. Allow it for this site, then try again.',
	NotFoundError: 'No microphone was found. Connect one, then try again.',
	NotReadableError: "Your microphone couldn't be opened. Close other apps using it, then try again.",
};

let stopCurrent: (() => void) | null = null;

/**
 * Listen until `stopBrowserDictation`, or until the stream ends on its own.
 * `onWords` gets everything heard so far each time it changes, and once more
 * with `final` true when the session is over. Resolves null once the stream
 * is open, or a sentence saying why it could not start.
 */
export async function startBrowserDictation(
	onWords: (text: string | null, final: boolean) => void,
): Promise<string | null> {
	stopCurrent?.();
	// A press of the mic while this session is still starting ends it as soon
	// as it has started.
	let stopAsked = false;
	const stopEarly = () => {
		stopAsked = true;
	};
	stopCurrent = stopEarly;
	const stoppedEarly = () => {
		if (stopCurrent === stopEarly) stopCurrent = null;
		onWords(null, true);
		return null;
	};

	// The microphone first: if the browser refuses it, no token is spent.
	let mic: MediaStream;
	try {
		mic = await navigator.mediaDevices.getUserMedia({
			audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true },
		});
	} catch (e) {
		if (stopCurrent === stopEarly) stopCurrent = null;
		return MIC_FAILURES[(e as DOMException)?.name] ?? NOT_STARTED;
	}

	// Recording starts now. What is said while the token is on its way waits
	// in `early`, and what is said while the stream opens waits in `unsent`.
	let audio: AudioContext | null = null;
	let socket: WebSocket | null = null;
	const unsent: Int16Array<ArrayBuffer>[] = [];
	const releaseMic = () => {
		for (const track of mic.getTracks()) track.stop();
		void audio?.close().catch(() => {});
		audio = null;
	};
	const send = (samples: Int16Array<ArrayBuffer>) => {
		if (socket?.readyState === WebSocket.OPEN) socket.send(samples);
		else unsent.push(samples);
	};

	let session: Session;
	try {
		audio = new AudioContext();
		// A context made after the permission prompt can start suspended.
		void audio.resume().catch(() => {});
		await audio.audioWorklet.addModule(captureWorkletUrl);
		const capture = new AudioWorkletNode(audio, 'virtues-dictation-capture', {
			numberOfOutputs: 0,
			channelCount: 1,
			channelCountMode: 'explicit',
		});
		const early: Float32Array[] = [];
		capture.port.onmessage = (e: MessageEvent<Float32Array>) => early.push(e.data);
		audio.createMediaStreamSource(mic).connect(capture);
		session = await request<Session>('/api/dictation/token', { method: 'POST' });
		const resample = resampler(audio.sampleRate, session.sample_rate);
		capture.port.onmessage = (e: MessageEvent<Float32Array>) => send(resample(e.data));
		for (const block of early) send(resample(block));
	} catch (e) {
		releaseMic();
		if (stopCurrent === stopEarly) stopCurrent = null;
		if (e instanceof ApiError) {
			if (e.status === 404) return 'Update your server to dictate here.';
			const sentence = (e.body as { error?: unknown } | undefined)?.error;
			if (typeof sentence === 'string') return sentence;
		}
		return NOT_STARTED;
	}

	if (stopAsked) {
		releaseMic();
		return stoppedEarly();
	}

	return new Promise((resolve) => {
		const heard = transcript();
		let opened = false;
		let over = false;
		let lastWords: ReturnType<typeof setTimeout> | undefined;
		const tooLong = setTimeout(() => stop(), LONGEST_SESSION_MS);

		/** The session is over: say so once, with the last text if there is one. */
		const end = () => {
			if (over) return;
			over = true;
			clearTimeout(tooLong);
			clearTimeout(lastWords);
			releaseMic();
			if (stopCurrent === stop) stopCurrent = null;
			if (socket && socket.readyState <= WebSocket.OPEN) socket.close(1000);
			if (!opened) resolve(NOT_STARTED);
			else onWords(heard.text() || null, true);
		};
		/** Stop recording, and wait a moment for the words still on their way. */
		function stop() {
			if (over) return;
			releaseMic();
			if (socket?.readyState === WebSocket.OPEN) {
				socket.send(JSON.stringify({ type: AUDIO_DONE_FRAME }));
				lastWords ??= setTimeout(end, LAST_WORDS_MS);
			} else {
				end();
			}
		}
		stopCurrent = stop;

		socket = new WebSocket(session.url, [SUBPROTOCOL, AUTH_SUBPROTOCOL_PREFIX + session.token]);
		socket.onopen = () => {
			socket?.send(
				JSON.stringify({ type: START_FRAME, inputAudioFormat: { type: 'audio/pcm', rate: session.sample_rate } }),
			);
			for (const samples of unsent.splice(0)) socket?.send(samples);
			opened = true;
			resolve(null);
		};
		socket.onmessage = (e) => {
			if (over || typeof e.data !== 'string') return;
			let part: StreamPart;
			try {
				part = JSON.parse(e.data) as StreamPart;
			} catch {
				return;
			}
			if (part.type === 'error') return end();
			if (heard.add(part)) onWords(heard.text(), false);
			if (part.type === 'finish') end();
		};
		socket.onerror = end;
		socket.onclose = end;
	});
}

/** Stop listening. The last words follow through `onWords`. */
export function stopBrowserDictation(): void {
	stopCurrent?.();
}
