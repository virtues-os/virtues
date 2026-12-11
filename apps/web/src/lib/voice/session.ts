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
 * While a request is with your server, the session reads the steps the
 * chat turn takes (`POST /api/voice/steps`), so live mode can light one ring
 * per step. It keeps the last few caption lines from both transcripts.
 *
 * Plain TypeScript with its dependencies passed in, so the rules can be
 * tested without a browser. `voice.svelte.ts` holds the one session the app
 * runs and its state for live mode.
 */

import type { TransportEvent, VoicePhase, VoiceSession, VoiceTransport } from './transport';
import { tellInstructions } from './wire';

/** What `/api/voice/ask` and `/api/voice/wait` answer. */
export interface VoiceReply {
	status: 'done' | 'working' | 'failed';
	/** The words to say. Empty when your server could not write them. */
	reply: string;
	/** The written answer, for follow-up questions. Never read out. */
	notes?: string;
	/** The reply's row in the chat, for `done` and `working`. */
	message_id?: string;
}

/** One finished spoken line, as a chat row keeps it. */
export interface SpokenLine {
	who: 'you' | 'assistant';
	text: string;
}

/** What a spoken request carries besides the request: what you said and what led up to it. */
export interface SpokenContext {
	/** What you said last, the chat row's text. */
	words?: string;
	/** The finished lines since the previous request, both sides. */
	lines: SpokenLine[];
}

/**
 * Split the lines since the previous request into what you said last (your
 * lines after the assistant last spoke) and the whole stretch, which the
 * chat row keeps collapsed.
 */
export function spokenContext(lines: SpokenLine[]): SpokenContext {
	let start = lines.length;
	while (start > 0 && lines[start - 1].who === 'you') start--;
	const words = lines
		.slice(start)
		.map((line) => line.text)
		.join(' ')
		.trim();
	return { ...(words ? { words } : {}), lines };
}

export interface SessionDeps {
	/** `POST /api/voice/session`. Rejects with a sentence (`VoiceError`) or anything else. */
	start(body: { chat_id: string; timezone: string; voice?: string }): Promise<VoiceSession>;
	/** `signal` aborts when the session ends or the request passes its deadline. */
	ask(
		body: { chat_id: string; request: string; timezone: string; page?: LookedAtPage } & SpokenContext,
		signal: AbortSignal,
	): Promise<VoiceReply>;
	wait(body: { chat_id: string }, signal: AbortSignal): Promise<VoiceReply>;
	/** `POST /api/voice/steps`: the tool calls of the turn running in the chat. */
	steps?(body: { chat_id: string }): Promise<{ steps: VoiceStep[]; done: boolean }>;
	/**
	 * `POST /api/voice/transcript`: when a session ends, what was said after
	 * its last request, kept under that request's reply (`after`).
	 */
	transcript?(body: { chat_id: string; lines: SpokenLine[]; after?: string }): Promise<unknown>;
	transport(): Promise<VoiceTransport>;
	/** The levels, about 30 times a second. Kept out of `state`, which changes far less often. */
	onLevel?(mic: number, out: number): void;
	/** A turn in this chat began or ended, so a chat on screen can read it again. */
	onTurn?(chatId: string, ended: boolean): void;
}

/** One tool call of the turn a spoken request started, as `/api/voice/steps` reports it. */
export interface VoiceStep {
	id: string;
	tool: string;
	input: Record<string, unknown> | null;
	state: 'running' | 'done' | 'failed';
}

/** A page open in the app, sent with a spoken request so the turn can read and edit it. */
export interface LookedAtPage {
	page_id: string;
	page_title?: string;
}

/**
 * What you have open in the app. `line` ends the voice model's instructions
 * ("Looking at: task "Order the cake""), and `page` goes with each request
 * while a page is open.
 */
export interface LookingAt {
	line: string | null;
	page: LookedAtPage | null;
}

/** The instructions with the "Looking at:" line last, when there is one. */
export function withLookingAt(instructions: string, line: string | null): string {
	return line ? `${instructions}\n\n${line}` : instructions;
}

/** One caption line. `final` once the transcript of that line is complete. */
export interface CaptionLine {
	who: 'you' | 'assistant';
	text: string;
	final: boolean;
}

/** What live mode shows. `idle` before a session and after it ends. */
export interface VoiceState {
	phase: VoicePhase | 'idle';
	chatId: string | null;
	/** What you said last, from the voice model's transcription. */
	heard: string;
	/** What the assistant said last. */
	said: string;
	/** The last few caption lines, oldest first. */
	lines: CaptionLine[];
	/** Who said each finished line of the session, in order: the row it ends in. */
	spoken: ('you' | 'assistant')[];
	/** The steps of the request with your server now, or of the last one. */
	steps: VoiceStep[];
	muted: boolean;
	/** Whether this device can mute (`VoiceTransport.canMute`). */
	canMute: boolean;
	/** Why the last session could not start or stopped, as a sentence. */
	error: string | null;
}

/** A failure with a sentence to show as it is. */
export class VoiceError extends Error {}

/**
 * After this long without speech from either side, the assistant asks
 * whether you are still there (decision 7). A session follows you around the
 * app and keeps running with the phone locked, so it has to outlast a look
 * at another page or a pause in the conversation.
 */
export const IDLE_MS = 30_000;
/** After the check-in, this long more without speech and the assistant says goodbye. */
export const CHECK_IN_MS = 15_000;
const CHECK_IN =
	'It has been quiet for a while. Ask, in a few words, whether the person is still there. Do not mention any task or request.';
const SIGN_OFF = 'Nobody answered. Say a short goodbye in a few words. The conversation is ending.';
/** And after this long in all. */
export const LONGEST_MS = 10 * 60_000;
/** After `end_session`, how long the goodbye may play before the session closes anyway. */
export const GOODBYE_MS = 6_000;
/** And how long it may take to start. */
const GOODBYE_GRACE_MS = 1_500;
/**
 * How long `/ask` and `/wait` may take before the session gives up on them:
 * a little longer than your server holds each (20 and 25 seconds).
 */
export const ASK_DEADLINE_MS = 30_000;
export const WAIT_DEADLINE_MS = 35_000;
/**
 * Once you start talking, the silence clock gives you this long to finish:
 * your words arrive only when you stop.
 */
const TALKING_MS = 2 * IDLE_MS;
/** A wait that fails without an answer is tried again after this long, a few times. */
const WAIT_RETRY_MS = 2_000;
const WAIT_TRIES = 3;
/** How often the steps of a request are read while your server works on it. */
export const STEPS_MS = 600;
/** How many caption lines are kept. Live mode shows the last three or so. */
const CAPTION_LINES = 6;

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
	/**
	 * Start talking in `chatId`. Ends any session already running. With
	 * `within`, a session your server takes longer than that many
	 * milliseconds to give is not opened: whoever asked has stopped waiting.
	 */
	start(chatId: string, timezone: string, voice?: string, within?: number): Promise<void>;
	/** End the session now. */
	end(): void;
	/** Stop sending the microphone, or start again. */
	setMuted(muted: boolean): void;
	/** What you have open now. Sent to the voice model when its line changes. */
	lookAt(looking: LookingAt): void;
}

/**
 * Add a piece of a transcript to the lines: it joins the open line of the
 * same speaker, or starts one.
 */
export function addCaption(lines: CaptionLine[], who: CaptionLine['who'], delta: string): CaptionLine[] {
	const last = lines[lines.length - 1];
	if (last && last.who === who && !last.final) {
		return [...lines.slice(0, -1), { ...last, text: last.text + delta }];
	}
	return [...lines, { who, text: delta.trimStart(), final: false }].slice(-CAPTION_LINES);
}

/**
 * Finish a line with its whole transcript. It replaces the speaker's open
 * line when there is one, so a transport that streamed the pieces and one
 * that sends only the whole line end the same.
 */
export function finishCaption(lines: CaptionLine[], who: CaptionLine['who'], text: string): CaptionLine[] {
	for (let i = lines.length - 1; i >= 0; i--) {
		if (lines[i].who === who && !lines[i].final) {
			return lines.map((line, j) => (j === i ? { who, text, final: true } : line));
		}
	}
	return [...lines, { who, text, final: true }].slice(-CAPTION_LINES);
}

export function createVoiceController(deps: SessionDeps, onChange: (state: VoiceState) => void): VoiceController {
	const state: VoiceState = {
		phase: 'idle',
		chatId: null,
		heard: '',
		said: '',
		lines: [],
		spoken: [],
		steps: [],
		muted: false,
		canMute: false,
		error: null,
	};
	const changed = () => onChange({ ...state });

	// Each start gets a number; anything from an older session is ignored.
	let current = 0;
	let transport: VoiceTransport | null = null;
	let looking: LookingAt = { line: null, page: null };
	/** The open session's instructions without the "Looking at:" line, once it is configured. */
	let base: string | null = null;
	let heard: VoicePhase = 'connecting';
	let asking = 0;
	let waiting = false;
	let ending = false;
	/** Aborts the open session's requests to your server when it ends. */
	let requests = new AbortController();
	/** Instructions that arrived while someone was speaking: sent once the line is free. */
	let pendingTell: string | null = null;
	/** The assistant asked whether you are still there and nobody has spoken since. */
	let checkedIn = false;
	/** The goodbye after an unanswered check-in is playing. Speech cancels it. */
	let signingOff = false;
	/** Finished spoken lines since the session's last request, for the chat to keep. */
	let spoken: SpokenLine[] = [];
	/** The reply row of the session's last request. */
	let lastReply: string | undefined;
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
		idle = setTimeout(() => quiet(id), checkedIn ? CHECK_IN_MS : IDLE_MS);
	}

	/**
	 * A quiet stretch ran out. The first time, the assistant asks whether you
	 * are still there; after that, it says goodbye and the session ends. Your
	 * code keeps the clock, and the model only says the line.
	 */
	function quiet(id: number) {
		if (id !== current) return;
		if (!checkedIn) {
			checkedIn = true;
			say(CHECK_IN);
			rearmIdle(id);
			return;
		}
		signingOff = true;
		say(SIGN_OFF);
		endAfterGoodbye(id, 'idle');
	}

	/**
	 * Close once the goodbye has played: when the assistant goes back to
	 * listening, or after `GOODBYE_MS` at most. A goodbye that has already
	 * played, or never came, leaves nothing to wait for.
	 */
	function endAfterGoodbye(id: number, reason: 'closed' | 'idle') {
		ending = true;
		endReason = reason;
		clearTimeout(idle);
		goodbye = setTimeout(() => finish(id, reason), GOODBYE_MS);
		setTimeout(() => {
			if (id === current && ending && heard !== 'speaking') finish(id, reason);
		}, GOODBYE_GRACE_MS);
	}
	let endReason: 'closed' | 'idle' = 'closed';

	function finish(id: number, reason: 'closed' | 'idle' | 'limit' | 'error', message?: string) {
		if (id !== current || state.phase === 'idle') return;
		current++;
		keepTranscript();
		clearTimeout(idle);
		clearTimeout(limit);
		clearTimeout(goodbye);
		requests.abort();
		pendingTell = null;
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
		if (ending && next === 'listening') finish(id, endReason);
		else {
			if (next === 'listening' && pendingTell !== null) {
				const text = pendingTell;
				pendingTell = null;
				transport?.tell(text);
			}
			rearmIdle(id);
		}
	}

	/**
	 * Say a late reply. While a response plays, a second one could be refused,
	 * so the reply waits for the line to be free.
	 */
	function say(instructions: string) {
		if (heard === 'speaking') pendingTell = instructions;
		else transport?.tell(instructions);
	}

	/**
	 * You said something: the check-in is answered, and a goodbye after an
	 * unanswered one is called off.
	 */
	function youSpoke(id: number) {
		checkedIn = false;
		if (signingOff) {
			signingOff = false;
			ending = false;
			clearTimeout(goodbye);
			rearmIdle(id);
		}
	}

	/**
	 * Hand what was said after the last request to your server, which keeps
	 * it in the chat. A session that made no request and heard nothing from
	 * you leaves no chat behind.
	 */
	function keepTranscript() {
		const chatId = state.chatId;
		const lines = spoken;
		const after = lastReply;
		spoken = [];
		if (!chatId || !deps.transcript || lines.length === 0) return;
		if (!after && !lines.some((line) => line.who === 'you')) return;
		deps
			.transcript({ chat_id: chatId, lines, ...(after ? { after } : {}) })
			.then(() => deps.onTurn?.(chatId, true))
			.catch(() => {
				// The spoken lines are lost; the requests and replies are already in the chat.
			});
	}

	/** One request to your server, ended by the session's end or `ms`, whichever comes first. */
	async function withDeadline<T>(ms: number, send: (signal: AbortSignal) => Promise<T>): Promise<T> {
		const one = new AbortController();
		const stop = () => one.abort();
		const timer = setTimeout(stop, ms);
		const session = requests.signal;
		session.addEventListener('abort', stop);
		try {
			return await send(one.signal);
		} finally {
			clearTimeout(timer);
			session.removeEventListener('abort', stop);
		}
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
		state.steps = [];
		setPhase(id, heard);
		deps.onTurn?.(chatId, false);
		void readSteps(id, chatId);
		let reply: VoiceReply;
		const said = spokenContext(spoken);
		spoken = [];
		try {
			const body = { chat_id: chatId, request, timezone, ...(looking.page ? { page: looking.page } : {}), ...said };
			reply = await withDeadline(ASK_DEADLINE_MS, (signal) => deps.ask(body, signal));
		} catch {
			reply = { status: 'failed', reply: NOT_REACHED };
		}
		// A newer session reset the count when it started.
		if (id !== current) return;
		asking--;
		if (reply.message_id) lastReply = reply.message_id;
		transport?.toolResult(callId, name, JSON.stringify(reply));
		if (reply.status === 'working') void waitForReply(id, chatId);
		else deps.onTurn?.(chatId, true);
		setPhase(id, heard);
	}

	/**
	 * Read the turn's steps while your server works on a request. The turn
	 * leaves the server's list when it ends, so an empty answer then means
	 * every step it had has finished: the steps already shown are kept.
	 */
	async function readSteps(id: number, chatId: string) {
		if (!deps.steps) return;
		while (id === current && (asking > 0 || waiting)) {
			try {
				const answer = await deps.steps({ chat_id: chatId });
				if (id !== current) return;
				if (answer.steps.length > 0) {
					state.steps = answer.steps;
					changed();
				} else if (answer.done && state.steps.some((step) => step.state === 'running')) {
					state.steps = state.steps.map((step) => (step.state === 'running' ? { ...step, state: 'done' } : step));
					changed();
				}
			} catch {
				// A missed read leaves the rings as they were; the next one catches up.
			}
			await new Promise((r) => setTimeout(r, STEPS_MS));
		}
		if (id === current && state.steps.some((step) => step.state === 'running')) {
			state.steps = state.steps.map((step) => (step.state === 'running' ? { ...step, state: 'done' } : step));
			changed();
		}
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
				reply = await withDeadline(WAIT_DEADLINE_MS, (signal) => deps.wait({ chat_id: chatId }, signal));
			} catch {
				if (id !== current) return;
				// Your server keeps the reply for a moment and then sends it as a
				// notice, so giving up here loses nothing.
				if (++failures >= WAIT_TRIES) break;
				await new Promise((r) => setTimeout(r, WAIT_RETRY_MS));
				continue;
			}
			failures = 0;
			if (reply.status === 'working') continue;
			if (id !== current) return;
			say(tellInstructions(reply.reply, reply.notes));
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
				youSpoke(id);
				spoken.push({ who: 'you', text: event.text });
				state.heard = event.text;
				state.lines = finishCaption(state.lines, 'you', event.text);
				state.spoken = [...state.spoken, 'you'];
				changed();
				rearmIdle(id);
				return;
			case 'said':
				spoken.push({ who: 'assistant', text: event.text });
				state.said = event.text;
				state.lines = finishCaption(state.lines, 'assistant', event.text);
				state.spoken = [...state.spoken, 'assistant'];
				changed();
				rearmIdle(id);
				return;
			case 'caption':
				state.lines = addCaption(state.lines, event.who, event.delta);
				changed();
				return;
			case 'level':
				deps.onLevel?.(event.mic, event.out);
				return;
			case 'speech':
				youSpoke(id);
				if (waiting || ending || asking > 0) return;
				clearTimeout(idle);
				idle = setTimeout(() => quiet(id), TALKING_MS);
				return;
			case 'tool':
				if (event.name === 'ask_virtues') {
					void askVirtues(id, chatId, timezone, event.callId, event.name, event.args);
				} else if (event.name === 'end_session') {
					// The goodbye comes in the same response as the call, so the
					// call gets no answer: one would make the model speak again.
					signingOff = false;
					endAfterGoodbye(id, 'closed');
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
		async start(chatId, timezone, voice, within) {
			if (state.phase !== 'idle') finish(current, 'closed');
			const id = ++current;
			const began = Date.now();
			heard = 'connecting';
			base = null;
			asking = 0;
			waiting = false;
			ending = false;
			requests = new AbortController();
			pendingTell = null;
			checkedIn = false;
			signingOff = false;
			endReason = 'closed';
			spoken = [];
			lastReply = undefined;
			Object.assign(state, {
				phase: 'connecting',
				chatId,
				heard: '',
				said: '',
				lines: [],
				spoken: [],
				steps: [],
				muted: false,
				canMute: false,
				error: null,
			});
			changed();
			let session: VoiceSession;
			let opened: VoiceTransport;
			const opening = deps.transport();
			// The device may already have answered a wake out loud, so it is
			// told when the session never starts.
			let told = false;
			const closeUnopened = () => {
				if (told) return;
				told = true;
				opening.then((unused) => unused.close()).catch(() => {});
			};
			// Whoever asked with `within` has stopped waiting by then, so this
			// ends without an error to read.
			const late =
				within === undefined
					? undefined
					: setTimeout(() => {
							if (id !== current) return;
							closeUnopened();
							finish(id, 'closed');
						}, within);
			try {
				[session, opened] = await Promise.all([
					deps.start({ chat_id: chatId, timezone, ...(voice ? { voice } : {}) }),
					opening,
				]);
			} catch (e) {
				clearTimeout(late);
				closeUnopened();
				if (id === current) finish(id, 'error', sentenceFor(e));
				return;
			}
			clearTimeout(late);
			if (id !== current) return;
			// A page that was suspended runs its timers late, so the clock is
			// read as well.
			if (within !== undefined && Date.now() - began > within) {
				closeUnopened();
				finish(id, 'closed');
				return;
			}
			transport = opened;
			state.canMute = opened.canMute;
			changed();
			try {
				const sent = looking.line;
				await opened.open({ ...session, instructions: withLookingAt(session.instructions, sent) }, (event) =>
					onEvent(id, session.chat_id, timezone, event),
				);
				if (id === current) {
					base = session.instructions;
					// You may have moved while the socket opened.
					if (looking.line !== sent) opened.updateInstructions(withLookingAt(base, looking.line));
				}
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
		lookAt(next) {
			const moved = next.line !== looking.line;
			looking = next;
			if (moved && base !== null && state.phase !== 'idle') transport?.updateInstructions(withLookingAt(base, next.line));
		},
		setMuted(muted) {
			if (state.phase === 'idle' || !state.canMute) return;
			transport?.setMuted(muted);
			state.muted = muted;
			changed();
		},
	};
}
