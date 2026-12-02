/**
 * Time spent in the app on a thread, for its week (agents/plan/threads-plan.md,
 * decision 11).
 *
 * The clock runs while the focused tab belongs to a thread (its page, a chat
 * filed in it, or a page in its Folder), the window has focus and is shown,
 * and there was a key, click, scroll or touch in the last two minutes. Two
 * panes count once: only the focused tab counts. A page in two threads counts
 * for both. Spans are sent in batches every minute and when the window is
 * hidden; the server merges overlapping spans from two devices.
 *
 * Nothing here is shown to anyone as a number of its own: the week bars add
 * it to the time spent on each thread.
 */
import { recordThreadTime, type ThreadTimeSpan } from '$lib/api/client';
import { chatSessions } from '$lib/stores/chatSessions.svelte';
import { projectStore } from '$lib/stores/project.svelte';
import { windowShellStore } from '$lib/stores/window-shell.svelte';

/** Input this recent keeps the clock running. */
const IDLE_MS = 2 * 60 * 1000;
/** How often the clock checks, and the longest gap it will bridge. */
const TICK_MS = 15 * 1000;
/** How often spans are sent. */
const FLUSH_MS = 60 * 1000;

/** The threads the focused tab belongs to. */
function threadsOfRoute(route: string): string[] {
	const thread = route.match(/^\/project\/([^/?#]+)/);
	if (thread) return [thread[1]];
	const chat = route.match(/^\/chat\/([^/?#]+)/);
	if (chat) {
		const id = chatSessions.sessions.find((s) => s.conversation_id === chat[1])?.project_id;
		return id ? [id] : [];
	}
	const url = route.split(/[?#]/)[0];
	return projectStore.holding(url).map((t) => t.id);
}

/** A device id kept in this browser, so the server can tell two devices apart. */
function deviceId(): string {
	try {
		let id = localStorage.getItem('thread-time-device');
		if (!id) {
			id = crypto.randomUUID();
			localStorage.setItem('thread-time-device', id);
		}
		return id;
	} catch {
		return 'this-browser';
	}
}

let started = false;

/** Start counting. Call once, from the app's layout. Returns a stop. */
export function startThreadTime(): () => void {
	if (started) return () => {};
	started = true;
	const device = deviceId();
	let lastInput = Date.now();
	/** Open spans by thread: when each started and when it was last seen live. */
	const open = new Map<string, { from: number; seen: number }>();
	let pending: ThreadTimeSpan[] = [];

	const live = () => document.visibilityState === 'visible' && document.hasFocus() && Date.now() - lastInput < IDLE_MS;

	function close(thread: string) {
		const span = open.get(thread);
		open.delete(thread);
		if (!span || span.seen - span.from < 1000) return;
		pending.push({ project_id: thread, started_at: new Date(span.from).toISOString(), ended_at: new Date(span.seen).toISOString() });
	}

	function tick() {
		const now = Date.now();
		const threads = live() ? threadsOfRoute(windowShellStore.activeTab?.route ?? '') : [];
		for (const id of [...open.keys()]) {
			if (!threads.includes(id)) close(id);
		}
		for (const id of threads) {
			const span = open.get(id);
			if (span && now - span.seen <= TICK_MS * 2) span.seen = now;
			else {
				if (span) close(id);
				open.set(id, { from: now, seen: now });
			}
		}
	}

	async function flush() {
		for (const id of [...open.keys()]) {
			const span = open.get(id)!;
			// Send what has been counted so far and keep the span going.
			if (span.seen - span.from >= 1000) {
				pending.push({ project_id: id, started_at: new Date(span.from).toISOString(), ended_at: new Date(span.seen).toISOString() });
				open.set(id, { from: span.seen, seen: span.seen });
			}
		}
		if (pending.length === 0) return;
		const batch = pending;
		pending = [];
		try {
			await recordThreadTime(device, batch);
		} catch (e) {
			// Kept for the next send: a server that is briefly away loses nothing.
			console.error('[threadTime] sending time spent failed:', e);
			pending = [...batch, ...pending].slice(-500);
		}
	}

	const onInput = () => {
		lastInput = Date.now();
	};
	const onHide = () => {
		tick();
		if (document.visibilityState === 'hidden') {
			for (const id of [...open.keys()]) close(id);
			void flush();
		}
	};
	const events = ['keydown', 'pointerdown', 'wheel', 'touchstart'] as const;
	for (const e of events) window.addEventListener(e, onInput, { passive: true, capture: true });
	window.addEventListener('scroll', onInput, { passive: true, capture: true });
	document.addEventListener('visibilitychange', onHide);
	window.addEventListener('blur', tick);
	const ticker = setInterval(tick, TICK_MS);
	const sender = setInterval(() => void flush(), FLUSH_MS);

	return () => {
		for (const e of events) window.removeEventListener(e, onInput, { capture: true });
		window.removeEventListener('scroll', onInput, { capture: true });
		document.removeEventListener('visibilitychange', onHide);
		window.removeEventListener('blur', tick);
		clearInterval(ticker);
		clearInterval(sender);
		for (const id of [...open.keys()]) close(id);
		void flush();
		started = false;
	};
}
