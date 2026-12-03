/**
 * The New project dialog: one for the whole app, opened from the Projects
 * door, the sidebar, the New menu and an object's page. A subject's page
 * opens it with that subject as the project's first link; a caller can also
 * say where to open the project once it is made, and what to do with it then
 * (`onMade`: the Add to project menu files the chat or page it was opened
 * from).
 */
type Open = (route: string, label: string) => void;
type Made = (project: Project) => void | Promise<void>;
import type { Project } from '$lib/api/client';

class NewProjectStore {
	isOpen = $state(false);
	/** The ref url of the subject the new project starts linked to, from the page that opened the dialog. */
	under = $state<string | null>(null);
	/** How to show the new project; a new tab when unset. */
	onOpen: Open | null = null;
	/** What to do with the project once it is made. */
	onMade: Made | null = null;
	/**
	 * The project just made with Smart folder on and only a name. Its page
	 * opens Smart folder's setup once, then clears this.
	 */
	setUpSmartFolderFor = $state<string | null>(null);

	open(opts: { under?: string | null; onOpen?: Open; onMade?: Made } = {}) {
		this.under = opts.under ?? null;
		this.onOpen = opts.onOpen ?? null;
		this.onMade = opts.onMade ?? null;
		this.isOpen = true;
	}

	close() {
		this.isOpen = false;
	}
}

export const newProjectDialog = new NewProjectStore();
