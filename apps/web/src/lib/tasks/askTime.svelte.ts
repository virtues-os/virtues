/**
 * Asking your server to read a day or time the app's own reader could not.
 *
 * The reader in `due.ts` runs as you type and reads the common forms with no
 * model. A phrase it cannot read ("the Thursday after Thanksgiving") can be
 * sent to your server, once, when you ask: `POST /api/tasks/read-time` makes
 * one model call and answers with a day, a time when the phrase gave one, or
 * nothing. The field shows what was read for you to accept; nothing is saved
 * until you do.
 *
 * `TimeAsk` is one field's asks. An answer belongs to the exact text that
 * was asked about, so editing the text sets it aside, and typing the same
 * text again finds the answer without a second call.
 */
import { apiSend } from '$lib/api/client';
import { boxApiVersion } from '$lib/boxApi';

/** The route came with API 9; an older server cannot be asked. */
const ASK_MIN_API = 9;

/** What your server read: a day alone is the deadline, a time the planned time (API 12). */
export interface TimeRead {
	due_on: string | null;
	planned_at: string | null;
}

export type AskState =
	| { is: 'idle' }
	| { is: 'asking' }
	| { is: 'read'; read: TimeRead }
	/** Your server answered that the phrase is not a day or a time. */
	| { is: 'unread' }
	/** The ask itself failed; `why` is your server's sentence when it gave one. */
	| { is: 'failed'; why: string | null };

const IDLE: AskState = { is: 'idle' };

export class TimeAsk {
	/** Your server can be asked. */
	canAsk = $state(false);
	/** How each text asked about stands, by the text. */
	#asks = $state<Record<string, AskState>>({});

	constructor() {
		void boxApiVersion().then((v) => (this.canAsk = (v ?? 0) >= ASK_MIN_API));
	}

	/** How the ask stands for this text: idle unless this exact text was asked about. */
	for(text: string): AskState {
		return this.#asks[text.trim()] ?? IDLE;
	}

	/** Ask about this text, unless it is being asked or already has an answer. A failed ask can be made again. */
	async ask(text: string): Promise<void> {
		const phrase = text.trim();
		const stands = this.#asks[phrase]?.is;
		if (!phrase || !this.canAsk || (stands && stands !== 'failed')) return;
		this.#asks[phrase] = { is: 'asking' };
		try {
			// Servers on API 9 to 11 call the planned time `due_at`.
			const got = await apiSend<{ read: (TimeRead & { due_at?: string | null }) | null }>('POST', '/tasks/read-time', {
				text: phrase,
			});
			const r = got.read;
			this.#asks[phrase] = r
				? { is: 'read', read: { due_on: r.due_on, planned_at: r.planned_at ?? r.due_at ?? null } }
				: { is: 'unread' };
		} catch (e) {
			console.error('[askTime] reading a phrase failed:', e);
			this.#asks[phrase] = { is: 'failed', why: e instanceof Error && e.message ? e.message : null };
		}
	}
}
