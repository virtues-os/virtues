/**
 * The projects your server suggests, for the Inbox. Setup shows the same
 * suggestions on its last step. The Inbox lists the ones Setup shows
 * openly. The ones Setup keeps closed are left to Setup.
 */
import { toast } from 'svelte-sonner';
import { acceptProjectSuggestion, deleteProjectSuggestion, dismissProjectSuggestion, listProjectSuggestions, type ProjectSuggestion } from '$lib/api/client';
import { deleteWithUndo } from '$lib/utils/toasts';
import { projectStore } from '$lib/stores/project.svelte';
import { windowShellStore } from '$lib/stores/window-shell.svelte';

class ProjectSuggestionsStore {
	items = $state<ProjectSuggestion[]>([]);
	loaded = $state(false);

	async load(): Promise<void> {
		try {
			this.items = (await listProjectSuggestions()).filter((s) => !this.#deleting.has(s.id));
		} catch (e) {
			// A failed read keeps the last list. The Inbox still shows everything else.
			console.warn('[project-suggestions] could not read the list:', e);
		} finally {
			this.loaded = true;
		}
	}

	/** Start the project. The suggestion leaves at once and comes back if the save fails. */
	async start(s: ProjectSuggestion): Promise<void> {
		const before = this.items;
		this.items = before.filter((x) => x.id !== s.id);
		try {
			const made = await acceptProjectSuggestion(s.id);
			void projectStore.load();
			toast('Project started', {
				description: s.name,
				action: { label: 'Open', onClick: () => windowShellStore.openTabFromRoute(made.route, { label: s.name, focusExisting: true }) },
			});
		} catch (e) {
			console.error('[project-suggestions] start failed:', e);
			this.putBack(s, before);
			toast.error("Your server couldn't start that project", { description: 'The suggestion is still here. Try again' });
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
	remove(s: ProjectSuggestion): void {
		let before = this.items;
		deleteWithUndo({
			description: s.name,
			hide: () => {
				before = this.items;
				this.#deleting.add(s.id);
				this.items = this.items.filter((x) => x.id !== s.id);
			},
			unhide: () => {
				this.#deleting.delete(s.id);
				this.putBack(s, before);
			},
			send: () => deleteProjectSuggestion(s.id).then(() => this.#deleting.delete(s.id)),
		});
	}

	/**
	 * A save that failed puts back only its own suggestion, in its old place,
	 * so another change made meanwhile is kept.
	 */
	private putBack(s: ProjectSuggestion, before: ProjectSuggestion[]) {
		if (this.items.some((x) => x.id === s.id)) return;
		const order = new Map(before.map((x, i) => [x.id, i]));
		this.items = [...this.items, s].sort((a, b) => (order.get(a.id) ?? 0) - (order.get(b.id) ?? 0));
	}

	/** Set the suggestion aside. Your server does not make it again. */
	async setAside(s: ProjectSuggestion): Promise<void> {
		const before = this.items;
		this.items = before.filter((x) => x.id !== s.id);
		try {
			await dismissProjectSuggestion(s.id);
			toast('Set aside', { description: "Your server won't suggest it again" });
		} catch (e) {
			console.error('[project-suggestions] set aside failed:', e);
			this.putBack(s, before);
			toast.error("Your server couldn't save that", { description: 'The suggestion is still here. Try again' });
		}
	}
}

export const projectSuggestionsStore = new ProjectSuggestionsStore();
