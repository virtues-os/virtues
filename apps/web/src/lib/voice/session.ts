/**
 * One voice session: you talk to your assistant out loud in a chat.
 *
 * The session asks your server for a token and the voice model's
 * instructions (`POST /api/voice/session`), opens a transport (`pick.ts`)
 * that streams the microphone to the voice model and plays its voice, and
 * answers the model's two tools. `ask_virtues` goes to your server as an
 * ordinary chat turn in this chat (`POST /api/voice/ask`). When that answers
 * "working", the session holds `POST /api/voice/wait` until the turn ends,
 * and the model says the reply. `end_session` closes the session once the
 * goodbye has played.
 *
 * Plain TypeScript with its dependencies passed in, so the rules can be
 * tested without a browser. `voice.svelte.ts` holds the one session the app
 * runs and its state for the composer.
 */

import type { TransportEvent, VoicePhase, VoiceSession, VoiceTransport } from './transport';

/** What `/api/voice/ask` and `/api/voice/wait` answer. */
export interface VoiceReply {
	status: 'done' | 'working' | 'failed';
	reply: string;
}

export interface SessionDeps {
	/** `POST /api/voice/session`. Rejects with a sentence (`VoiceError`) or anything else. */
	start(body: { chat_id: string; timezone: string; voice?: string }): Promise<VoiceSession>;
	ask(body: { chat_id: string; request: string; timezone: string }): Promise<VoiceReply>;
	wait(body: { chat_id: string }): Promise<VoiceReply>;
	transport(): Promise<VoiceTransport>;
	/** A turn in this chat began or ended, so a chat on screen can read it again. */
	onTurn?(chatId: string, ended: boolean): void;
}

/** What the composer shows. `idle` before a session and after it ends. */
export interface VoiceState {
	phase: VoicePhase | 'idle';
	chatId: string | null;
	/** What you said last, from the voice model's transcription. */
	heard: string;
	/** What the assistant said last. */
	said: string;
	/** Why the last session could not start or stopped, as a sentence. */
	error: string | null;
}

/** A failure with a sentence to show as it is. */
export class VoiceError extends Error {}

/** A session ends after this long without speech from either side (decision 7). */
export const IDLE_MS = 8_000;
/** And after this long in all. */
export const LONGEST_MS = 10 * 60_000;
/** After `end_session`, how long the goodbye may play before the session closes anyway. */
export const GOODBYE_MS = 6_000;
/** And how long it may take to start. */
const GOODBYE_GRACE_MS = 1_500;
/** A wait that fails without an answer is tried again after this long, a few times. */
const WAIT_RETRY_MS = 2_000;
const WAIT_TRIES = 3;

export const NOT_STARTED = "Voice didn't start. Try again in a moment.";
const OLD_SERVER = 'Update your server to talk to your assistant here.';
const STOPPED = 'Voice stopped. Start it again to keep talking.';
const TOO_LONG = 'Voice ends after 10 minutes. Start it again to keep talking.';
const NOT_REACHED = "Your server didn't answer. The request may still be in the chat.";

/** Whatever a dependency threw, as a sentence for the person. */
export function sentenceFor(e: unknown, fallback = NOT_STARTED): string {
	if (e instanceof VoiceError) return e.message;
	// The iPhone app's plugin rejects with its own sentence, as a string.
	if (typeof e === 'string' && e.trim()) return e;
	const status = (e as { status?: unknown } | null)?.status;
	if (status === 404) return OLD_SERVER;
	const body = (e as { body?: { error?: unknown } } | null)?.body;
	if (typeof body?.error === 'string') return body.error;
	return fallback;
}

export interface VoiceController {
	readonly state: VoiceState;
	/** Start talking in `chatId`. Ends any session already running. */
	start(chatId: string, timezone: string, voice?: string): Promise<void>;
	/** End the session now. */
	end(): void;
}

export function createVoiceController(deps: SessionDeps, onChange: (state: VoiceState) => void): VoiceController {
	const state: VoiceState = { phase: 'idle', chatId: null, heard: '', said: '', error: null };
	const changed = () => onChange({ ...state });

	// Each start gets a number; anything from an older session is ignored.
	let current = 0;
	let transport: VoiceTransport | null = null;
	let heard: VoicePhase = 'connecting';
	let asking = 0;
	let waiting = false;
	let ending = false;
	let idle: ReturnType<typeof setTimeout> | undefined;
	let limit: ReturnType<typeof setTimeout> | undefined;
	let goodbye: ReturnType<typeof setTimeout> | undefined;

	/** What the bar shows: speaking wins, then a request on its way to your server. */
	function phase(): VoicePhase {
		if (heard === 'speaking' || heard === 'connecting' || heard === 'ended') return heard;
		return asking > 0 ? 'thinking' : heard;
	}

	/**
	 * Restart the silence clock. It runs only while the session is listening
	 * with nothing outstanding: a request on its way or a reply being waited
	 * for keeps the session open, since you asked to be told.
	 */
	function rearmIdle(id: number) {
		clearTimeout(idle);
		if (phase() !== 'listening' || waiting || ending) return;
		idle = setTimeout(() => finish(id, 'idle'), IDLE_MS);
	}

	function finish(id: number, reason: 'closed' | 'idle' | 'limit' | 'error', message?: string) {
		if (id !== current || state.phase === 'idle') return;
		current++;
		clearTimeout(idle);
		clearTimeout(limit);
		clearTimeout(goodbye);
		const t = transport;
		transport = null;
		t?.close();
		state.phase = 'idle';
		state.error = reason === 'error' ? (message ?? STOPPED) : reason === 'limit' ? TOO_LONG : null;
		changed();
	}

	function setPhase(id: number, next: VoicePhase) {
		heard = next;
		const shown = phase();
		if (state.phase !== shown) {
			state.phase = shown;
			changed();
		}
		// The goodbye has finished playing.
		if (ending && next === 'listening') finish(id, 'closed');
		else rearmIdle(id);
	}

	async function askVirtues(id: number, chatId: string, timezone: string, callId: string, name: string, args: string) {
		let request = '';
		try {
			const parsed = JSON.parse(args) as { request?: unknown };
			if (typeof parsed.request === 'string') request = parsed.request;
		} catch {
			// The model sent arguments that are not JSON: the server answers that
			// the request was empty, and the model asks again.
		}
		asking++;
		setPhase(id, heard);
		deps.onTurn?.(chatId, false);
		let reply: VoiceReply;
		try {
			reply = await deps.ask({ chat_id: chatId, request, timezone });
		} catch {
			reply = { status: 'failed', reply: NOT_REACHED };
		}
		asking--;
		if (id !== current) return;
		transport?.toolResult(callId, name, JSON.stringify(reply));
		if (reply.status === 'working') void waitForReply(id, chatId);
		else deps.onTurn?.(chatId, true);
		setPhase(id, heard);
	}

	/** Hold `/api/voice/wait` until the turn ends, then have the model say the reply. */
	async function waitForReply(id: number, chatId: string) {
		if (waiting) return;
		waiting = true;
		rearmIdle(id);
		let failures = 0;
		while (id === current) {
			let reply: VoiceReply;
			try {
				reply = await deps.wait({ chat_id: chatId });
			} catch {
				// Your server keeps the reply for a moment and then sends it as a
				// notice, so giving up here loses nothing.
				if (++failures >= WAIT_TRIES) break;
				await new Promise((r) => setTimeout(r, WAIT_RETRY_MS));
				continue;
			}
			failures = 0;
			if (reply.status === 'working') continue;
			if (id !== current) return;
			transport?.tell(reply.reply);
			deps.onTurn?.(chatId, true);
			break;
		}
		if (id !== current) return;
		waiting = false;
		rearmIdle(id);
	}

	function onEvent(id: number, chatId: string, timezone: string, event: TransportEvent) {
		if (id !== current) return;
		switch (event.type) {
			case 'phase':
				setPhase(id, event.phase);
				return;
			case 'heard':
				state.heard = event.text;
				changed();
				rearmIdle(id);
				return;
			case 'said':
				state.said = event.text;
				changed();
				rearmIdle(id);
				return;
			case 'tool':
				if (event.name === 'ask_virtues') {
					void askVirtues(id, chatId, timezone, event.callId, event.name, event.args);
				} else if (event.name === 'end_session') {
					// The goodbye comes in the same response as the call, so the
					// call gets no answer: one would make the model speak again.
					ending = true;
					clearTimeout(idle);
					goodbye = setTimeout(() => finish(id, 'closed'), GOODBYE_MS);
					// A goodbye that has already played, or never came, leaves
					// nothing to wait for.
					setTimeout(() => {
						if (heard !== 'speaking') finish(id, 'closed');
					}, GOODBYE_GRACE_MS);
				} else {
					transport?.toolResult(event.callId, event.name, JSON.stringify({ error: 'There is no such tool.' }));
				}
				return;
			case 'ended':
				finish(id, event.reason, event.reason === 'error' ? (event.message ?? STOPPED) : undefined);
				return;
		}
	}

	return {
		get state() {
			return { ...state };
		},
		async start(chatId, timezone, voice) {
			if (state.phase !== 'idle') finish(current, 'closed');
			const id = ++current;
			heard = 'connecting';
			asking = 0;
			waiting = false;
			ending = false;
			Object.assign(state, { phase: 'connecting', chatId, heard: '', said: '', error: null });
			changed();
			let session: VoiceSession;
			let opened: VoiceTransport;
			try {
				[session, opened] = await Promise.all([
					deps.start({ chat_id: chatId, timezone, ...(voice ? { voice } : {}) }),
					deps.transport(),
				]);
			} catch (e) {
				if (id === current) finish(id, 'error', sentenceFor(e));
				return;
			}
			if (id !== current) return;
			transport = opened;
			try {
				await opened.open(session, (event) => onEvent(id, session.chat_id, timezone, event));
			} catch (e) {
				if (id === current) finish(id, 'error', sentenceFor(e));
				else opened.close();
				return;
			}
			if (id !== current) {
				opened.close();
				return;
			}
			limit = setTimeout(() => finish(id, 'limit'), LONGEST_MS);
			rearmIdle(id);
		},
		end() {
			finish(current, 'closed');
		},
	};
}
