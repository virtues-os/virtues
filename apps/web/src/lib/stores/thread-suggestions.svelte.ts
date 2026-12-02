/**
 * The threads your server suggests, for the Inbox. Setup shows the same
 * suggestions on its last step. The Inbox lists the ones Setup shows
 * openly. The ones Setup keeps closed are left to Setup.
 */
import { toast } from 'svelte-sonner';
import { acceptThreadSuggestion, dismissThreadSuggestion, listThreadSuggestions, type ThreadSuggestion } from '$lib/api/client';
import { projectStore } from '$lib/stores/project.svelte';
import { windowShellStore } from '$lib/stores/window-shell.svelte';

class ThreadSuggestionsStore {
	items = $state<ThreadSuggestion[]>([]);
	loaded = $state(false);

	async load(): Promise<void> {
		try {
			this.items = await listThreadSuggestions();
		} catch (e) {
			// A failed read keeps the last list. The Inbox still shows everything else.
			console.warn('[thread-suggestions] could not read the list:', e);
		} finally {
			this.loaded = true;
		}
	}

	/** Start the thread. The suggestion leaves at once and comes back if the save fails. */
	async start(s: ThreadSuggestion): Promise<void> {
		const before = this.items;
		this.items = before.filter((x) => x.id !== s.id);
		try {
			const made = await acceptThreadSuggestion(s.id);
			void projectStore.load();
			toast('Project started', {
				description: s.name,
				action: { label: 'Open', onClick: () => windowShellStore.openTabFromRoute(made.route, { label: s.name, focusExisting: true }) },
			});
		} catch (e) {
			console.error('[thread-suggestions] start failed:', e);
			this.putBack(s, before);
			toast.error("Your server couldn't start that project", { description: 'The suggestion is still here. Try again' });
		}
	}

	/**
	 * A save that failed puts back only its own suggestion, in its old place,
	 * so another change made meanwhile is kept.
	 */
	private putBack(s: ThreadSuggestion, before: ThreadSuggestion[]) {
		if (this.items.some((x) => x.id === s.id)) return;
		const order = new Map(before.map((x, i) => [x.id, i]));
		this.items = [...this.items, s].sort((a, b) => (order.get(a.id) ?? 0) - (order.get(b.id) ?? 0));
	}

	/** Set the suggestion aside. Your server does not make it again. */
	async setAside(s: ThreadSuggestion): Promise<void> {
		const before = this.items;
		this.items = before.filter((x) => x.id !== s.id);
		try {
			await dismissThreadSuggestion(s.id);
			toast('Set aside', { description: "Your server won't suggest it again" });
		} catch (e) {
			console.error('[thread-suggestions] set aside failed:', e);
			this.putBack(s, before);
			toast.error("Your server couldn't save that", { description: 'The suggestion is still here. Try again' });
		}
	}
}

export const threadSuggestionsStore = new ThreadSuggestionsStore();
