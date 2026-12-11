/**
 * The contract between a voice session's logic and the thing that moves its
 * audio. `session.ts` asks your server for a session, dispatches the voice
 * model's tool calls to `POST /api/voice/ask` and `/wait`, and keeps the
 * state live mode shows. A transport opens the gateway's realtime
 * WebSocket with the session's token, streams the microphone, plays the
 * model's voice, and reports what happens.
 *
 * Two transports: `browser.ts` (Web Audio and a browser WebSocket, on the Mac
 * and in a browser tab) and `native.ts` (the iPhone app's audio plugin, which
 * shares the microphone with the recorder). Neither talks to your server.
 *
 * Audio both ways is 16-bit little-endian mono PCM at `session.sample_rate`.
 * The wire is the gateway's normalized realtime events (`session-update`,
 * `input-audio-append`, `conversation-item-create`, `response-create`;
 * `session-updated`, `speech-started`, `input-transcription-completed`,
 * `audio-delta`, `audio-transcript-delta`, `audio-transcript-done`,
 * `function-call-arguments-done`, `response-done`). See
 * `agents/plan/voice-agent-plan.md`.
 */

/** A failure with a sentence to show as it is. */
export class VoiceError extends Error {}

export const NOT_STARTED = "Voice didn't start. Try again in a moment.";

/** What `POST /api/voice/session` answers. */
export interface VoiceSession {
	token: string;
	url: string;
	model: string;
	sample_rate: number;
	voice: string;
	instructions: string;
	/** The gateway's normalized function tools, sent as they are. */
	tools: unknown[];
	chat_id: string;
}

export type VoicePhase = 'connecting' | 'listening' | 'thinking' | 'speaking' | 'ended';

export type TransportEvent =
	/** The session is configured (`session-updated`) or the phase changed. */
	| { type: 'phase'; phase: VoicePhase }
	/** What the owner said, from the model's input transcription. */
	| { type: 'heard'; text: string }
	/** What the assistant said, from the model's output transcript. */
	| { type: 'said'; text: string }
	/**
	 * A piece of a transcript as it streams, before its `heard` or `said`.
	 * A transport that has no pieces sends only the finished line.
	 */
	| { type: 'caption'; who: 'you' | 'assistant'; delta: string }
	/**
	 * How loud the microphone and the assistant's voice are right now, each
	 * 0 to 1, about 30 times a second. Live mode's dots follow it. A transport
	 * without levels sends none, and the dots move by phase alone.
	 */
	| { type: 'level'; mic: number; out: number }
	/** The model called a tool. `args` is the raw JSON string. */
	| { type: 'tool'; callId: string; name: string; args: string }
	/** You started talking. Your words arrive as `heard` once you stop. */
	| { type: 'speech' }
	/** The session is over: closed by either side, or failed. */
	| { type: 'ended'; reason: 'closed' | 'idle' | 'limit' | 'error'; message?: string };

export interface VoiceTransport {
	/**
	 * Open the socket, send `session-update` with the session's instructions,
	 * voice, tools, audio formats, both transcriptions and server VAD, then
	 * stream the microphone. Resolves once the socket is open; failures after
	 * that arrive as an `ended` event.
	 */
	open(session: VoiceSession, emit: (event: TransportEvent) => void): Promise<void>;
	/** Answer a tool call: `conversation-item-create` with the output, then `response-create`. */
	toolResult(callId: string, name: string, output: string): void;
	/**
	 * Have the model say something it was not asked for in this turn, such as a
	 * reply that arrived after "still working" or the check-in after a quiet
	 * stretch: one `response-create` whose `options.instructions` are
	 * `instructions` as given. The session writes them. This is the frame slice
	 * 0 and the browser transport tested live; a user-side item was never tried.
	 */
	tell(instructions: string): void;
	/** Whether `setMuted` works here. Live mode offers Mute only when it does. */
	readonly canMute: boolean;
	/** Stop sending the microphone, or start again. The socket stays open. */
	setMuted(muted: boolean): void;
	/**
	 * Replace the session's instructions mid-session: `session-update` again
	 * with the rest of the config as `open` sent it. The session uses it to
	 * keep the "Looking at:" line current as you move around the app.
	 */
	updateInstructions(instructions: string): void;
	/** Stop the microphone and playback and close the socket. Emits `ended` once. */
	close(): void;
}
