/**
 * The New thread dialog: one for the whole app, opened from the Threads
 * door, the sidebar, the New menu and a thing's page. A thing's page opens
 * it with the thing the thread will sit under; a caller can also say where
 * to open the thread once it is made, and what to do with it then (`onMade`:
 * the Add to thread menu files the chat or page it was opened from).
 */
type Open = (route: string, label: string) => void;
type Made = (thread: Project) => void | Promise<void>;
import type { Project } from '$lib/api/client';

class NewThreadStore {
	isOpen = $state(false);
	/** The thing the new thread starts under, from the page that opened the dialog. */
	under = $state<string | null>(null);
	/** How to show the new thread; a new tab when unset. */
	onOpen: Open | null = null;
	/** What to do with the thread once it is made. */
	onMade: Made | null = null;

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

export const newThreadDialog = new NewThreadStore();
