/**
 * The app's one voice session, for the composer's voice button and bar.
 * There is one microphone, so there is one session: starting in another
 * chat ends the one before. The rules are in `session.ts`.
 */

import { apiSend } from '$lib/api/client';
import { toast } from 'svelte-sonner';
import { pickTransport } from './pick';
import { VoiceError, createVoiceController, type VoiceReply, type VoiceState } from './session';
import type { VoiceSession } from './transport';

/** A voice turn began or ended in a chat. `n` counts them, so the same turn twice still changes. */
export interface VoiceTurn {
	chatId: string;
	ended: boolean;
	n: number;
}

class Voice {
	state = $state<VoiceState>({ phase: 'idle', chatId: null, heard: '', said: '', error: null });
	/** The latest voice turn, for a chat on screen to read again and follow. */
	turn = $state<VoiceTurn | null>(null);

	#controller = createVoiceController(
		{
			async start(body) {
				const answer = await apiSend<VoiceSession & { error?: string }>('POST', '/voice/session', body);
				if (!answer?.token) throw new VoiceError(answer?.error || "Voice didn't start. Try again in a moment.");
				return answer;
			},
			ask: (body) => apiSend<VoiceReply>('POST', '/voice/ask', body),
			wait: (body) => apiSend<VoiceReply>('POST', '/voice/wait', body),
			transport: pickTransport,
			onTurn: (chatId, ended) => {
				this.turn = { chatId, ended, n: (this.turn?.n ?? 0) + 1 };
			},
		},
		(next) => {
			// Said once, as dictation says its failures.
			if (next.error && next.error !== this.state.error) toast.error(next.error);
			this.state = next;
		},
	);

	/** Whether a session is starting or running in `chatId`. */
	activeIn(chatId: string | null | undefined): boolean {
		return !!chatId && this.state.phase !== 'idle' && this.state.chatId === chatId;
	}

	start(chatId: string): Promise<void> {
		return this.#controller.start(chatId, Intl.DateTimeFormat().resolvedOptions().timeZone);
	}

	end(): void {
		this.#controller.end();
	}
}

export const voice = new Voice();
