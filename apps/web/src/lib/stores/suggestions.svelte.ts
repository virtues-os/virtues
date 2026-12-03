/**
 * Suggestions from your server, for the Inbox's Triage section. Each is one
 * change, most of them for one project; accepting does it, and "Not now" sets
 * it aside for good. The server's gate decides what is suggested
 * (`api::suggestions`).
 */
import { toast } from 'svelte-sonner';
import { acceptSuggestion, answerSuggestion, dismissSuggestion, listSuggestions, type Suggestion } from '$lib/api/client';
import { projectStore } from '$lib/stores/project.svelte';

class SuggestionsStore {
	items = $state<Suggestion[]>([]);
	loaded = $state(false);

	async load(): Promise<void> {
		try {
			this.items = await listSuggestions();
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
	file: 'Filed in the project',
	archive: 'Project archived',
	who: 'Saved',
};

export const suggestionsStore = new SuggestionsStore();
