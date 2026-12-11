/**
 * Suggestions from your server, for the Inbox's Triage section. Each is one
 * change, most of them for one project; accepting does it, "Not now" sets
 * it aside for good, and Delete also takes its words off your server. The server's gate decides what is suggested
 * (`api::suggestions`).
 */
import { toast } from 'svelte-sonner';
import { acceptSuggestion, answerSuggestion, deleteSuggestion, dismissSuggestion, listSuggestions, type Suggestion } from '$lib/api/client';
import { deleteWithUndo } from '$lib/utils/toasts';
import { suggestionEnded } from '$lib/inbox/reason-ends';
import { projectStore } from '$lib/stores/project.svelte';

class SuggestionsStore {
	items = $state<Suggestion[]>([]);
	loaded = $state(false);

	async load(): Promise<void> {
		try {
			// One you did not take in time is not kept on any screen (`suggestionEnded`).
			const now = new Date();
			this.items = (await listSuggestions()).filter((s) => !this.#deleting.has(s.id) && !suggestionEnded(s, now));
		} catch (e) {
			// A server older than suggestions has no route, and a failed read
			// keeps the last list. The Inbox still shows everything else.
			console.warn('[suggestions] could not read the list:', e);
		} finally {
			this.loaded = true;
		}
	}

	/** Accept. The suggestion leaves at once and comes back if the save fails. */
	async accept(s: Suggestion): Promise<void> {
		const before = this.items;
		this.items = before.filter((x) => x.id !== s.id);
		try {
			await acceptSuggestion(s.id);
			if (s.kind !== 'task') void projectStore.load();
			toast(DONE[s.kind], { description: s.project_name ?? undefined });
		} catch (e) {
			console.error('[suggestions] accept failed:', e);
			this.putBack(s, before);
			toast.error("Your server couldn't do that", { description: 'The suggestion is still here. Try again' });
		}
	}

	/**
	 * Answer a question about a name: who it means, or null for someone else.
	 * The question leaves at once and comes back if the save fails.
	 */
	async answer(s: Suggestion, personId: string | null): Promise<void> {
		const before = this.items;
		this.items = before.filter((x) => x.id !== s.id);
		try {
			await answerSuggestion(s.id, personId);
			toast(personId ? 'Your server will remember who that is' : 'Your server won\'t ask about this again');
		} catch (e) {
			console.error('[suggestions] answer failed:', e);
			this.putBack(s, before);
			toast.error("Your server couldn't save that", { description: 'The question is still here. Try again' });
		}
	}

	/** Not now. Your server does not make it again. */
	async setAside(s: Suggestion): Promise<void> {
		const before = this.items;
		this.items = before.filter((x) => x.id !== s.id);
		try {
			await dismissSuggestion(s.id);
		} catch (e) {
			console.error('[suggestions] set aside failed:', e);
			this.putBack(s, before);
			toast.error("Your server couldn't save that", { description: 'The suggestion is still here. Try again' });
		}
	}

	/**
	 * Suggestions taken out of the list ahead of a delete. A reload leaves
	 * them out until the delete is sent or undone.
	 */
	#deleting = new Set<string>();

	/**
	 * Delete it. It leaves at once, and the delete goes to your server when
	 * the toast's Undo has passed. Your server keeps only what stops it
	 * suggesting the same thing again.
	 */
	remove(s: Suggestion): void {
		let before = this.items;
		deleteWithUndo({
			description: s.sentence,
			hide: () => {
				before = this.items;
				this.#deleting.add(s.id);
				this.items = this.items.filter((x) => x.id !== s.id);
			},
			unhide: () => {
				this.#deleting.delete(s.id);
				this.putBack(s, before);
			},
			send: () => deleteSuggestion(s.id).then(() => this.#deleting.delete(s.id)),
		});
	}

	/**
	 * A save that failed puts back only its own suggestion, in its old place,
	 * so another change made meanwhile is kept.
	 */
	private putBack(s: Suggestion, before: Suggestion[]) {
		if (this.items.some((x) => x.id === s.id)) return;
		const order = new Map(before.map((x, i) => [x.id, i]));
		this.items = [...this.items, s].sort((a, b) => (order.get(a.id) ?? 0) - (order.get(b.id) ?? 0));
	}
}

/** What the toast says once a suggestion is done. */
const DONE: Record<Suggestion['kind'], string> = {
	task: 'Task added',
	who: 'Saved',
	description: 'Your server will stop adding those',
};

export const suggestionsStore = new SuggestionsStore();
