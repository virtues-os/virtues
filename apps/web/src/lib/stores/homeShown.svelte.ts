/**
 * Which visible tabs are showing home: a new chat's headline and composer.
 * ChatView reports it; the shell reads it to show the picture in the main
 * card (SplitContainer) and to keep the main header to Back and Forward
 * (ActionToolbar).
 *
 * It replaces `:has(.tab-slot[data-active] .page-container.home)` rules on
 * the shell. Those re-matched across the whole window whenever a tab
 * switch changed `data-active`, which made every switch restyle the shell.
 */
import { SvelteSet } from 'svelte/reactivity';

class HomeShown {
	#ids = new SvelteSet<string>();

	/** Say whether tab `tabId` is visible and showing home. */
	set(tabId: string, on: boolean): void {
		if (on) this.#ids.add(tabId);
		else this.#ids.delete(tabId);
	}

	/** Whether tab `tabId` is visible and showing home. */
	has(tabId: string | null | undefined): boolean {
		return !!tabId && this.#ids.has(tabId);
	}
}

export const homeShown = new HomeShown();
