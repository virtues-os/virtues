/**
 * The Inbox door's dot: your server raised something in the Inbox since
 * you last opened it (agents/plan/sidebar-new-chat-plan.md, step 7).
 *
 * It counts what your server raised: what it noticed, what it asks, the
 * projects and changes it suggests, and the messages that wait on you. It
 * leaves out your own tasks, which you wrote and need no news of, and what
 * your server needs to keep running, which the Mac and phone already
 * notify and which costs a scan of every stream to read.
 *
 * Your server keeps the keys that showed at your last look
 * (`GET /api/inbox/seen`). Opening the Inbox replaces them with what shows
 * then. Before your first look there is no record, and what shows is
 * taken as seen, so an update lights nothing. The dot never shows a count.
 */
import { getInboxSeen, putInboxSeen } from '$lib/api/client';
import { buildItems, changeItem, questionItem, suggestionItem, waitingItem } from '$lib/inbox/items';
import { notesStore } from './notes.svelte';
import { questionsStore } from './questions.svelte';
import { projectSuggestionsStore } from './project-suggestions.svelte';
import { suggestionsStore } from './suggestions.svelte';
import { waitingStore } from './waiting.svelte';

/** How often the sidebar reads the lists again while the window is in front. */
const REFRESH_MS = 5 * 60_000;

class InboxDotStore {
	/** The keys seen at the last look; null before the first; undefined until read. */
	private seen = $state<ReadonlySet<string> | null | undefined>(undefined);
	private timer: ReturnType<typeof setInterval> | null = null;

	/** The keys of your server's Inbox items now, made by the Inbox's own row builders. */
	readonly keys = $derived(
		[
			...buildItems({ tasks: [], notes: notesStore.items, attention: [], active: new Set() }),
			...questionsStore.items.map(questionItem),
			...projectSuggestionsStore.items.map(suggestionItem),
			...suggestionsStore.items.map(changeItem),
			...waitingStore.items.map((w) => waitingItem(w, new Set())),
		].map((it) => it.key),
	);

	private readonly ready = $derived(
		notesStore.loaded && questionsStore.loaded && projectSuggestionsStore.loaded && suggestionsStore.loaded && waitingStore.loaded,
	);

	readonly shown = $derived.by(() => {
		const seen = this.seen;
		if (!seen || !this.ready) return false;
		return this.keys.some((k) => !seen.has(k));
	});

	/** Read the lists and the last look now, then again every few minutes. */
	start(): void {
		if (this.timer) return;
		void this.refresh();
		this.timer = setInterval(() => {
			if (document.visibilityState === 'visible') void this.refresh();
		}, REFRESH_MS);
	}

	private async refresh(): Promise<void> {
		await Promise.all([
			notesStore.load(),
			questionsStore.load(),
			projectSuggestionsStore.load(),
			suggestionsStore.load(),
			waitingStore.load(),
			this.readSeen(),
		]);
		// No look on record yet: what shows now is the starting point.
		if (this.seen === null && this.ready) await this.markSeen();
	}

	private async readSeen(): Promise<void> {
		try {
			const last = await getInboxSeen();
			this.seen = last ? new Set(last.keys) : null;
		} catch {
			// absent-ok: a server below API 17 has no route, and without a
			// record the dot stays off rather than lighting for everything.
			this.seen = undefined;
		}
	}

	/** You are looking at the Inbox: what shows is seen. */
	async markSeen(): Promise<void> {
		// Not read yet, or a server too old to keep looks.
		if (!this.ready || this.seen === undefined) return;
		const keys = this.keys;
		const prev = this.seen;
		if (prev && keys.length === prev.size && keys.every((k) => prev.has(k))) return;
		this.seen = new Set(keys);
		try {
			await putInboxSeen(keys);
		} catch (e) {
			// The dot is off here either way; another device may show it until
			// a look reaches your server.
			console.warn('[inboxDot] could not record the look:', e);
		}
	}
}

export const inboxDot = new InboxDotStore();
