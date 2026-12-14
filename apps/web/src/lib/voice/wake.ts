/**
 * Talk back after "Hey Virtues" on the iPhone. The audio plugin hears the
 * name, checks it with Apple's on-device recognizer, and tells this page over
 * a channel (`WakeTalk.swift`). The page claims the wake and opens a live
 * voice session in a new chat, the same session the composer's voice button
 * opens. A page that is not running does not claim it, and the wake stays a
 * buzz with the request uploaded for spoken requests. A page iOS shut down on
 * a locked phone is loaded again by the wake, and the phone tells it about
 * the wake when it listens. With the app in the
 * background the page can claim a wake and then be suspended before its
 * request to your server goes out, so the phone waits a few seconds for the
 * session and then sends the request the same way.
 *
 * The greetings the phone plays when you pause after the name are written by
 * your server (`GET /api/voice/greetings`) and copied to the phone here.
 */

import { isIOS, isTauri } from '$lib/utils/platform';
import { shellSupports } from '$lib/tauri/bridge';
import { request } from '$lib/api/client';
import { generateHex16 } from '$lib/components/chat/state/chatRoute';
import type { AudioStatus } from '$lib/mobile/deviceTypes';
import { voice } from './voice.svelte';

/** The surface that added `plugin:audio|wake_listen` and its siblings. */
export const WAKE_TALK_SURFACE = 28;

/**
 * How long a wake waits for its session when the phone does not say. The
 * phone lets go of the wake at 6 seconds from when it heard the name
 * (`handOverSeconds` in `WakeTalk.swift`) and says in `ms` how much of that
 * is left, so the page stops first. A request that comes back later, as when
 * a suspended page wakes up minutes afterwards, must not open a microphone
 * nobody is expecting. An app older than `ms` tells the page up to 1.5
 * seconds after the name, which is what this allows for.
 */
export const WAKE_SESSION_MS = 4_000;

interface WakeEvent {
	type: 'wake';
	id: number;
	/** How long the page has to get a session, in milliseconds. */
	ms?: number;
}

interface Greetings {
	version: string;
	clips: { url: string }[];
}

/** Whether this phone app can answer a wake out loud. */
export async function canTalkBack(): Promise<boolean> {
	if (!isTauri || !isIOS) return false;
	return shellSupports(WAKE_TALK_SURFACE);
}

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
	const { invoke } = await import('@tauri-apps/api/core');
	return invoke<T>(`plugin:audio|${cmd}`, args);
}

/** Start hearing wakes. Returns a stop function for the app shell's mount. */
export function listenForWake(): () => void {
	let stopped = false;
	void (async () => {
		if (!(await canTalkBack()) || stopped) return;
		// A wake leaves a few seconds to open a session, so its rules load now.
		voice.warm();
		const { Channel } = await import('@tauri-apps/api/core');
		const onEvent = new Channel<WakeEvent>();
		onEvent.onmessage = (event) => {
			if (!stopped && event.type === 'wake') void answer(event.id, event.ms ?? WAKE_SESSION_MS);
		};
		await invoke('wake_listen', { onEvent });
		await syncGreetings();
	})().catch((e) => console.error('[wake] listening failed:', e));
	return () => {
		stopped = true;
	};
}

/** Claim the wake at once, then open a session in a new chat. */
async function answer(id: number, within: number): Promise<void> {
	if (voice.state.phase !== 'idle') return;
	try {
		await invoke('wake_claim', { id });
	} catch (e) {
		console.error('[wake] claim failed:', e);
		return;
	}
	await voice.start(`chat_${generateHex16()}`, true, within);
}

/**
 * Copy your server's greetings to the phone when it listens for the wake
 * phrase and the phone's copy is missing or out of date. The set changes
 * with the voice, the assistant's name and its style notes.
 */
export async function syncGreetings(): Promise<void> {
	try {
		const status = await invoke<AudioStatus>('status');
		if (!status.wakePhrase || status.wakeTalkBack === false) return;
		const set = await request<Greetings>('/voice/greetings');
		if (!set?.clips?.length || set.version === status.greetingsVersion) return;
		const clips = await Promise.all(
			set.clips.map(async (clip) => {
				// A clip is a file, not JSON, so it is fetched as one.
				const res = await fetch(clip.url);
				if (!res.ok) throw new Error(res.statusText);
				return toBase64(await res.arrayBuffer());
			}),
		);
		await invoke('set_greetings', { version: set.version, clips });
	} catch (e) {
		// Without greetings the assistant greets when the session opens.
		console.error('[wake] greetings were not copied:', e);
	}
}

function toBase64(buf: ArrayBuffer): string {
	const bytes = new Uint8Array(buf);
	let s = '';
	for (let i = 0; i < bytes.length; i += 0x8000) {
		s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
	}
	return btoa(s);
}
