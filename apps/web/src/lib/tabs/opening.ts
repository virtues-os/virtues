/**
 * Where a new thing or a modified click opens, and what closing a strip tab
 * does, in one place, so the sidebar mode and tabs on top (the top strip)
 * follow one table:
 *
 * | What | Sidebar shown | Tabs on top |
 * |---|---|---|
 * | A click on a link | This view | This tab |
 * | ⌘-click | Open beside | A new tab, after this one |
 * | ⌥⌘-click | Open beside | Open beside |
 * | ⌘-click on a web link | Default browser | A new tab (Mac app) |
 * | A new tab (+, ⌘T) | The new web page, else a new chat | The same, in a new tab |
 */
import { windowShellStore } from '$lib/stores/window-shell.svelte';
import { webPages } from '$lib/stores/webPages.svelte';

/**
 * Whether a click asks for somewhere other than this view: ⌘ on a Mac,
 * Ctrl elsewhere.
 */
export function wantsElsewhere(e: MouseEvent | KeyboardEvent): boolean {
	return e.metaKey || e.ctrlKey;
}

/**
 * Open `route` where a ⌘-click or ⌥⌘-click asks: a new tab in tabs on top,
 * beside otherwise, and always beside with ⌥. Returns false, and does
 * nothing, for a plain click, which the caller opens in this view.
 */
export function openFromClick(e: MouseEvent | KeyboardEvent, route: string, label?: string): boolean {
	if (!wantsElsewhere(e)) return false;
	if (windowShellStore.tabsOn && !e.altKey) windowShellStore.openTab(route, { label });
	else windowShellStore.openBeside(route, { label });
	return true;
}

/**
 * ⌘-click on a link to the web in tabs on top, in the Mac app: the page
 * opens as a new tab. Returns false, and does nothing, everywhere else,
 * where ⌘-click opens the default browser. Shift-click always does.
 */
export function openWebFromClick(e: MouseEvent, url: string): boolean {
	if (!windowShellStore.tabsOn || !webPages.available || !wantsElsewhere(e) || e.shiftKey) return false;
	webPages.openNew(url);
	return true;
}

/**
 * Close a strip tab: its ×, its menu, ⌘W. A web page it showed is suspended
 * at once, so ⇧⌘T can bring it back with its Back list. A door or pin
 * doesn't close.
 */
export function closeStripTab(id = windowShellStore.selectedTabId): void {
	if (!id) return;
	const front = windowShellStore.stripTabs.find((t) => t.id === id && !t.home)?.front;
	if (!front) return;
	windowShellStore.closeMainTab(id);
	const page = front.route.match(/^\/web\/([^/?#]+)/)?.[1];
	if (page && !windowShellStore.getAllTabs().some((t) => t.route === front.route)) webPages.suspend(page);
}

/**
 * The new tab page: in the Mac app the new web page, whose box takes a
 * question or an address; elsewhere a new chat. In tabs on top it opens as
 * a new tab, with the sidebar shown in the main view.
 */
export function openNewTab(): void {
	if (webPages.available) webPages.openNew();
	else void windowShellStore.newChat('main');
}
