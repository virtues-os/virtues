/**
 * The gateway's normalized realtime events, as `browser.ts` sends and reads
 * them. Kept apart from the audio code so it can be tested without a browser.
 * The frames are the ones the voice spike measured against the gateway on
 * 2026-12-09 (`agents/plan/voice-agent-plan.md`).
 */

import type { VoiceSession } from './transport';

/** The gateway's names for its realtime stream. They change together, if ever. */
export const SUBPROTOCOL = 'ai-gateway-realtime.v1';
export const AUTH_SUBPROTOCOL_PREFIX = 'ai-gateway-auth.';

/**
 * How long a pause ends your turn. Long enough for a breath in the middle of
 * a sentence, short enough that the answer starts promptly.
 */
const END_OF_TURN_SILENCE_MS = 600;

/** How much audio one `input-audio-append` carries. */
export const CHUNK_MS = 40;

/** The first frame: everything the session needs, from your server's answer. */
export function sessionUpdate(session: VoiceSession): string {
	const format = { type: 'audio/pcm', rate: session.sample_rate };
	return JSON.stringify({
		type: 'session-update',
		config: {
			instructions: session.instructions,
			voice: session.voice,
			tools: session.tools,
			inputAudioFormat: format,
			outputAudioFormat: format,
			inputAudioTranscription: {},
			outputAudioTranscription: {},
			turnDetection: { type: 'server-vad', silenceDurationMs: END_OF_TURN_SILENCE_MS },
		},
	});
}

export function audioAppend(samples: Int16Array): string {
	return JSON.stringify({ type: 'input-audio-append', audio: int16ToBase64(samples) });
}

/** A tool's answer, and the request for the model to go on from it. */
export function toolOutput(callId: string, name: string, output: string): string[] {
	return [
		JSON.stringify({ type: 'conversation-item-create', item: { type: 'function-call-output', callId, name, output } }),
		JSON.stringify({ type: 'response-create' }),
	];
}

/**
 * Ask the model to say something it was not asked for in this turn: a reply
 * that arrived after it said it was still working. Sent as a response's own
 * instructions, the frame the spike's greeting used, so the model says it in
 * its voice and what it says joins the conversation.
 */
export function tellFrame(instructions: string): string {
	return JSON.stringify({ type: 'response-create', options: { instructions } });
}

/**
 * A late reply as news to pass on. Sent bare, a reply such as "Move it to
 * Friday" would reach the model as an instruction to act on. `reply` is the
 * words to say and `notes` the written answer, as `ask_virtues` returns
 * them; with no `reply`, the model picks what matters out of the notes.
 */
export function tellInstructions(reply: string, notes?: string): string {
	const arrived = 'The answer to the earlier request has just arrived. ';
	if (!reply && notes) {
		return (
			arrived +
			'These are your notes on it. Tell the person the one thing in them that answers the request, in one or two short sentences. Do not read them out:\n\n' +
			notes
		);
	}
	return (
		arrived +
		'Tell the person this, as it is or shorter:\n\n' +
		reply +
		(notes ? '\n\nYour fuller notes, for follow-up questions only. Do not read them out:\n\n' + notes : '')
	);
}

/** A server event, narrowed to the fields this code reads. */
export type ServerEvent =
	| { type: 'session-updated' }
	| { type: 'speech-started' }
	| { type: 'input-transcription-completed'; transcript: string }
	| { type: 'audio-delta'; delta: string }
	| { type: 'transcript-delta'; who: 'you' | 'assistant'; delta: string }
	| { type: 'audio-transcript-done'; transcript: string }
	| { type: 'function-call-arguments-done'; callId: string; name: string; arguments: string }
	| { type: 'response-done' }
	| { type: 'error'; message: string }
	| { type: 'other' };

/** Read one text frame. Anything unreadable or unknown is `other`. */
export function parseServerEvent(data: string): ServerEvent {
	let ev: Record<string, unknown>;
	try {
		ev = JSON.parse(data);
	} catch {
		return { type: 'other' };
	}
	if (!ev || typeof ev !== 'object') return { type: 'other' };
	const text = (key: string) => (typeof ev[key] === 'string' ? (ev[key] as string) : '');
	switch (ev.type) {
		case 'session-updated':
		case 'speech-started':
		case 'response-done':
			return { type: ev.type };
		case 'input-transcription-completed':
		case 'audio-transcript-done':
			return { type: ev.type, transcript: text('transcript') };
		// The gateway has sent both names for the same thing.
		case 'audio-delta':
		case 'audio-chunk':
			return { type: 'audio-delta', delta: text('delta') };
		// Pieces of both transcripts as they stream, before the `-done` and
		// `-completed` events carry the whole line.
		case 'audio-transcript-delta':
			return { type: 'transcript-delta', who: 'assistant', delta: text('delta') };
		case 'input-transcription-delta':
			return { type: 'transcript-delta', who: 'you', delta: text('delta') };
		case 'function-call-arguments-done':
			return { type: ev.type, callId: text('callId'), name: text('name'), arguments: text('arguments') };
		case 'error':
			return { type: 'error', message: text('message') };
		default:
			return { type: 'other' };
	}
}

/**
 * Cuts the microphone's 16-bit samples into equal chunks of `size`, fed any
 * length at a time. The remainder waits for the next feed.
 */
export function chunker(size: number): (samples: Int16Array) => Int16Array[] {
	let pending = new Int16Array(size);
	let filled = 0;
	return (samples) => {
		const out: Int16Array[] = [];
		let read = 0;
		while (read < samples.length) {
			const take = Math.min(samples.length - read, size - filled);
			pending.set(samples.subarray(read, read + take), filled);
			filled += take;
			read += take;
			if (filled === size) {
				out.push(pending);
				pending = new Int16Array(size);
				filled = 0;
			}
		}
		return out;
	};
}

export function int16ToBase64(samples: Int16Array): string {
	const bytes = new Uint8Array(samples.buffer, samples.byteOffset, samples.byteLength);
	let binary = '';
	for (let i = 0; i < bytes.length; i += 0x8000) {
		binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
	}
	return btoa(binary);
}

/**
 * How loud a stretch of samples is, 0 to 1: the root mean square, scaled so
 * ordinary speech reaches about 0.6 and a shout tops out at 1.
 */
export function loudness(samples: Float32Array): number {
	if (samples.length === 0) return 0;
	let sum = 0;
	for (let i = 0; i < samples.length; i++) sum += samples[i] * samples[i];
	return Math.min(1, Math.sqrt(sum / samples.length) * SPEECH_GAIN);
}
/** Speech sits around 0.05 to 0.15 RMS; this maps it to the middle of 0 to 1. */
const SPEECH_GAIN = 6;

/** The model's audio, 16-bit little-endian, as samples between -1 and 1. */
export function base64ToFloat32(data: string): Float32Array {
	const binary = atob(data);
	const view = new DataView(new ArrayBuffer(binary.length - (binary.length % 2)));
	for (let i = 0; i < view.byteLength; i++) view.setUint8(i, binary.charCodeAt(i));
	const out = new Float32Array(view.byteLength / 2);
	for (let i = 0; i < out.length; i++) out[i] = view.getInt16(i * 2, true) / 0x8000;
	return out;
}
