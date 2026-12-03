/**
 * The projects your server suggests, for the Inbox. Setup shows the same
 * suggestions on its last step. The Inbox lists the ones Setup shows
 * openly. The ones Setup keeps closed are left to Setup.
 */
import { toast } from 'svelte-sonner';
import { acceptProjectSuggestion, dismissProjectSuggestion, listProjectSuggestions, type ProjectSuggestion } from '$lib/api/client';
import { projectStore } from '$lib/stores/project.svelte';
import { windowShellStore } from '$lib/stores/window-shell.svelte';

class ProjectSuggestionsStore {
	items = $state<ProjectSuggestion[]>([]);
	loaded = $state(false);

	async load(): Promise<void> {
		try {
			this.items = await listProjectSuggestions();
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
