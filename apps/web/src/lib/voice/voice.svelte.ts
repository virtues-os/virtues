/**
 * The app's one voice session, for the composer's voice button and live mode.
 * There is one microphone, so there is one session: starting in another
 * chat ends the one before. The rules are in `session.ts`.
 */

import { untrack } from 'svelte';
import { request } from '$lib/api/client';

/**
 * A JSON POST of one of a session's requests, which ends when `signal`
 * aborts. The iPhone app sends it itself where it can, because the page's
 * own requests stop getting answers soon after the phone is locked.
 */
async function post<T>(path: string, body: unknown, signal?: AbortSignal): Promise<T> {
	const { phoneSendsVoiceRequests, postViaPhone } = await import('./native');
	if (await phoneSendsVoiceRequests()) return postViaPhone<T>(path, body, signal);
	return request<T>(path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body), signal });
}
import { toast } from 'svelte-sonner';
import { playSound } from '$lib/utils/sounds';
import { pickTransport } from './pick';
import type { LookingAt, VoiceController, VoiceReply, VoiceState, VoiceStep } from './session';
import { NOT_STARTED, VoiceError, type VoiceSession } from './transport';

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

	/**
	 * The session's rules (`session.ts`) and the iPhone app's side
	 * (`native.ts`), loaded after the first paint: no page needs them until
	 * a session starts. `warm` loads them while the app
	 * is idle, so a start rarely waits.
	 */
	#controller: VoiceController | null = null;
	#loading: Promise<VoiceController> | null = null;
	/** What you have open, kept for a controller that has not loaded yet. */
	#looking: LookingAt | null = null;
	/** Counts starts and ends, so an end during the load cancels the start. */
	#asked = 0;

	#load(): Promise<VoiceController> {
		this.#loading ??= Promise.all([import('./session'), import('./native')]).then(async ([{ createVoiceController }, phone]) => {
			this.#phoneCloses = await phone.phonePlaysCloseSound().catch(() => false);
			const controller = this.#build(createVoiceController);
			if (this.#looking) controller.lookAt(this.#looking);
			this.#controller = controller;
			return controller;
		});
		// A failed load is tried again by the next start.
		this.#loading.catch(() => (this.#loading = null));
		return this.#loading;
	}

	/** Load the session's rules ahead of the first start. */
	warm(): void {
		void this.#load().catch(() => {});
	}

	#build(createVoiceController: typeof import('./session').createVoiceController): VoiceController {
		return createVoiceController(
			{
				async start(body) {
					const answer = await post<VoiceSession & { error?: string }>('/voice/session', body);
					if (!answer?.token) throw new VoiceError(answer?.error || NOT_STARTED);
					return answer;
				},
				ask: (body, signal) => post<VoiceReply>('/voice/ask', body, signal),
				wait: (body, signal) => post<VoiceReply>('/voice/wait', body, signal),
				steps: (body) => post<{ steps: VoiceStep[]; done: boolean }>('/voice/steps', body),
				transcript: (body) => post('/voice/transcript', body),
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
	}

	/** Set once a session has listened, so mic-off plays only for one that did. */
	#opened = false;
	/** The iPhone app plays the close sound itself, for every end. */
	#phoneCloses = false;

	constructor() {
		if (typeof window !== 'undefined') {
			const idle = (window as { requestIdleCallback?: (f: () => void, o?: { timeout: number }) => number }).requestIdleCallback;
			if (idle) idle(() => this.warm(), { timeout: 10_000 });
			else setTimeout(() => this.warm(), 2000);
		}
	}

	/**
	 * mic-off when a session that listened ends. It plays with Sounds off
	 * too, as mic-on does (`start`): the two tell you the microphone is on or
	 * off when your eyes may not be on the screen. Where the phone plays its
	 * own close sound, the page plays none.
	 */
	#cue(before: VoiceState['phase'], after: VoiceState['phase']): void {
		if (after === 'listening') {
			this.#opened = true;
		} else if ((after === 'ended' || after === 'idle') && before !== 'ended' && before !== 'idle') {
			if (this.#opened && !this.#phoneCloses) playSound('mic-off', { always: true });
			this.#opened = false;
		}
	}

	/** Whether a session is starting or running in `chatId`. */
	activeIn(chatId: string | null | undefined): boolean {
		return !!chatId && this.state.phase !== 'idle' && this.state.chatId === chatId;
	}

	/**
	 * Open a session in `chatId`. mic-on plays here, before the microphone
	 * opens, so the voice model never hears it as you talking. A session
	 * opened by "Hey Virtues" (`byWake`) skips it, since the phone's own tap
	 * and greeting already said it is listening. `within` is how long the
	 * wake waits for its session, in milliseconds.
	 */
	async start(chatId: string, byWake = false, within?: number): Promise<void> {
		if (!byWake) playSound('mic-on', { always: true });
		const asked = ++this.#asked;
		let controller: VoiceController;
		try {
			controller = await this.#load();
		} catch {
			toast.error(NOT_STARTED);
			return;
		}
		if (asked !== this.#asked) return;
		return controller.start(chatId, Intl.DateTimeFormat().resolvedOptions().timeZone, undefined, within);
	}

	end(): void {
		this.#asked += 1;
		this.#controller?.end();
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
		this.#looking = looking;
		this.#controller?.lookAt(looking);
	}

	setMuted(muted: boolean): void {
		this.#controller?.setMuted(muted);
	}
}

export const voice = new Voice();
