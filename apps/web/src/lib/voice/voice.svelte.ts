/**
 * The app's one voice session, for the composer's voice button and live mode.
 * There is one microphone, so there is one session: starting in another
 * chat ends the one before. The rules are in `session.ts`.
 */

import { untrack } from 'svelte';
import { apiSend, request } from '$lib/api/client';

/** A JSON POST that ends when `signal` aborts (`apiSend` takes no signal). */
function post<T>(path: string, body: unknown, signal: AbortSignal): Promise<T> {
	return request<T>(path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body), signal });
}
import { toast } from 'svelte-sonner';
import { playSound } from '$lib/utils/sounds';
import { pickTransport } from './pick';
import {
	VoiceError,
	createVoiceController,
	type LookingAt,
	type VoiceReply,
	type VoiceState,
	type VoiceStep,
} from './session';
import type { VoiceSession } from './transport';

/** A voice turn began or ended in a chat. `n` counts them, so the same turn twice still changes. */
export interface VoiceTurn {
	chatId: string;
	ended: boolean;
	n: number;
}

/**
 * The latest levels, 0 to 1. A plain object, read by live mode's draw loop
 * each frame: it changes 30 times a second, which reactive state would turn
 * into 30 renders.
 */
export const levels = { mic: 0, out: 0 };

const CAPTIONS_KEY = 'virtues.voice.captions';

/** What a live view says the session is doing, for screen readers and the small view. */
export const PHASE_WORDS: Record<VoiceState['phase'], string> = {
	connecting: 'Connecting',
	listening: 'Listening',
	thinking: 'Working on it',
	speaking: 'Speaking',
	ended: '',
	idle: '',
};

class Voice {
	state = $state<VoiceState>({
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
	});
	/** The latest voice turn, for a chat on screen to read again and follow. */
	turn = $state<VoiceTurn | null>(null);
	/**
	 * How many full live views are on screen now. The small view shows
	 * whenever a session runs and this is 0: you moved to another tab or page.
	 */
	#views = $state(0);
	/** Whether live mode shows captions, the full view and the small one alike. Kept on this device. */
	captions = $state(typeof localStorage === 'undefined' || localStorage.getItem(CAPTIONS_KEY) !== 'off');

	setCaptions(on: boolean): void {
		this.captions = on;
		localStorage.setItem(CAPTIONS_KEY, on ? 'on' : 'off');
	}

	#controller = createVoiceController(
		{
			async start(body) {
				const answer = await apiSend<VoiceSession & { error?: string }>('POST', '/voice/session', body);
				if (!answer?.token) throw new VoiceError(answer?.error || "Voice didn't start. Try again in a moment.");
				return answer;
			},
			ask: (body, signal) => post<VoiceReply>('/voice/ask', body, signal),
			wait: (body, signal) => post<VoiceReply>('/voice/wait', body, signal),
			steps: (body) => apiSend<{ steps: VoiceStep[]; done: boolean }>('POST', '/voice/steps', body),
			transcript: (body) => apiSend('POST', '/voice/transcript', body),
			transport: pickTransport,
			onLevel: (mic, out) => {
				levels.mic = mic;
				levels.out = out;
			},
			onTurn: (chatId, ended) => {
				this.turn = { chatId, ended, n: (this.turn?.n ?? 0) + 1 };
			},
		},
		(next) => {
			// Said once, as dictation says its failures.
			if (next.error && next.error !== this.state.error) toast.error(next.error);
			this.#cue(this.state.phase, next.phase);
			this.state = next;
		},
	);

	/** Set once a session has first listened, so its mic-on cue plays once. */
	#opened = false;
	/** The session was opened by "Hey Virtues", which the phone already answered with its own tap. */
	#byWake = false;

	/**
	 * The mic-on cue when a session first listens, and mic-off when it ends.
	 * They play with Sounds off too: they tell you the microphone is on or
	 * off when your eyes may not be on the screen. A session opened by the
	 * wake word skips mic-on, since the phone's tap and greeting already said
	 * it is listening.
	 */
	#cue(before: VoiceState['phase'], after: VoiceState['phase']): void {
		if (after === 'listening' && !this.#opened) {
			this.#opened = true;
			if (!this.#byWake) playSound('mic-on', { always: true });
		} else if ((after === 'ended' || after === 'idle') && before !== 'ended' && before !== 'idle') {
			if (this.#opened) playSound('mic-off', { always: true });
			this.#opened = false;
		}
	}

	/** Whether a session is starting or running in `chatId`. */
	activeIn(chatId: string | null | undefined): boolean {
		return !!chatId && this.state.phase !== 'idle' && this.state.chatId === chatId;
	}

	/** Open a session in `chatId`. `byWake` when "Hey Virtues" opened it. */
	start(chatId: string, byWake = false): Promise<void> {
		this.#byWake = byWake;
		return this.#controller.start(chatId, Intl.DateTimeFormat().resolvedOptions().timeZone);
	}

	end(): void {
		this.#controller.end();
	}

	/** Whether the session's full live view is on screen. */
	get onScreen(): boolean {
		return this.#views > 0;
	}

	/** Count a full live view as on screen until the returned function runs. Safe inside an effect. */
	show(): () => void {
		untrack(() => (this.#views += 1));
		let shown = true;
		return () => {
			if (!shown) return;
			shown = false;
			untrack(() => (this.#views -= 1));
		};
	}

	/** What you have open in the app, for the voice model and for spoken requests. */
	lookAt(looking: LookingAt): void {
		this.#controller.lookAt(looking);
	}

	setMuted(muted: boolean): void {
		this.#controller.setMuted(muted);
	}
}

export const voice = new Voice();
