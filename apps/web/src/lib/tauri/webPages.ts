/**
 * Web pages as main items, in the Mac app: the calls to the Swift core that
 * owns the pages (src-tauri/browser-core, src-tauri/src/web_pages.rs) and its
 * events. agents/plan/mac-browser-plan.md, slice 1.
 *
 * Every command goes through one queue, so they reach the core in the order
 * they were made: the shell runs each call as its own task, and a page shown
 * just before another is hidden must not be hidden after it. Where each page
 * sits is sent newest-only, since each place replaces the one before.
 */
import { isIOS, isMacOS, isTauri } from '$lib/utils/platform';
import { shellSupports } from './bridge';
import { latestOnly } from './latestOnly';

/** The surface that added `web_page` (lib.rs `COMMAND_SURFACE_VERSION`). */
export const WEB_PAGES_SURFACE = 30;

export async function canWebPages(): Promise<boolean> {
	if (!isMacOS || isIOS || !isTauri) return false;
	return shellSupports(WEB_PAGES_SURFACE);
}

export type WebPageCommand =
	| {
			cmd: 'show';
			id: string;
			url: string;
			x: number;
			y: number;
			w: number;
			h: number;
			r?: number;
			/** The corners `r` rounds; all four when left out. */
			corners?: WebCorner[];
			focus?: boolean;
	  }
	| { cmd: 'hide'; id?: string }
	| { cmd: 'freeze'; id: string }
	| { cmd: 'close'; id: string }
	| { cmd: 'suspend'; id: string }
	| { cmd: 'go'; id: string; url: string }
	| { cmd: 'back' | 'forward' | 'reload' | 'stop' | 'focus' | 'find_clear' | 'history'; id: string }
	| { cmd: 'go_index'; id: string; index: number }
	| { cmd: 'find'; id: string; text: string; backwards?: boolean }
	| { cmd: 'permission_answer'; rid: string; allow: boolean }
	| { cmd: 'login_save' | 'login_dismiss'; rid: string }
	| { cmd: 'capture'; id: string }
	| { cmd: 'default_browser' | 'make_default_browser' | 'extensions_list' }
	| { cmd: 'extensions_on'; on: boolean }
	| { cmd: 'extension_add'; address: string }
	| { cmd: 'extension_remove'; ext: string }
	| { cmd: 'extension_press'; ext: string; x: number; y: number; w: number; h: number }
	| { cmd: 'reveal'; path: string };

export type WebPageEvent =
	| { type: 'ready' }
	| { type: 'page'; id: string; url: string; title: string; loading: boolean; back: boolean; forward: boolean }
	| { type: 'progress'; id: string; p: number }
	| { type: 'history'; id: string; back: WebHistoryItem[]; forward: WebHistoryItem[] }
	| { type: 'visit'; id: string; url: string; title: string; at: number }
	| { type: 'icon'; id: string; url: string; icon: string }
	| { type: 'color'; id: string; url: string; color: string }
	| { type: 'opened'; id: string; opener: string; url: string; background: boolean }
	| { type: 'closed'; id: string }
	| { type: 'frozen'; id: string; image: string }
	| { type: 'nav_error'; id: string; url: string; error: string }
	| { type: 'find'; id: string; text: string; found: boolean }
	| { type: 'permission'; rid: string; id: string; site: string; kind: string }
	| { type: 'login_offer'; rid: string; id: string; site: string; username: string; update: boolean }
	| { type: 'fill_failed'; id: string; message: string }
	| { type: 'captured'; id: string; url: string; title: string; text: string; t: number | null }
	| { type: 'suspended'; id: string }
	| { type: 'open_urls' }
	| { type: 'default_browser'; is: boolean }
	| { type: 'extensions'; on: boolean; list: WebExtension[]; unavailable?: boolean }
	| { type: 'extension_error'; message: string }
	| {
			type: 'download';
			state: 'started' | 'progress' | 'done' | 'failed';
			name: string;
			path?: string;
			error?: string;
			/** Bytes so far, and in all (0 when the site does not say). */
			received?: number;
			total?: number;
	  }
	| { type: 'popup_window'; id: string; opener: string; url: string }
	| { type: 'popup_closed'; id: string }
	| { type: 'shortcut'; key: string; shift: boolean; alt: boolean; ctrl: boolean }
	| { type: 'error'; message: string };

/** A corner of a page on screen: top left, top right, bottom right, bottom left. */
export type WebCorner = 'tl' | 'tr' | 'br' | 'bl';

/** A page in a web page's own Back or Forward list. */
export interface WebHistoryItem {
	url: string;
	title: string;
}

/** An added browser extension, as its button shows it on the page on screen. */
export interface WebExtension {
	id: string;
	name: string;
	/** The button's own label, when the extension sets one. */
	label?: string;
	badge: string;
	version?: string;
	/** Its icon, a PNG data address. */
	icon?: string;
	/** A newer version that asks for more, waiting for you to agree to it. */
	update?: string;
}

/** One page in the history: its address at its latest visit (unix ms). */
export interface WebVisit {
	url: string;
	title: string | null;
	at: number;
}

/** The pages visited on this Mac, newest first; `query` matches address or title. */
export async function listWebHistory(query: string, limit = 200): Promise<WebVisit[]> {
	if (!isTauri) return [];
	const { invoke } = await import('@tauri-apps/api/core');
	return invoke<WebVisit[]>('web_page', { cmd: { cmd: 'history_list', query, limit } });
}

/** Delete this Mac's history from `since` on, or all of it. Returns how many visits went. */
export async function clearLocalWebHistory(since: Date | null): Promise<number> {
	if (!isTauri) return 0;
	const { invoke } = await import('@tauri-apps/api/core');
	return invoke<number>('web_page', { cmd: { cmd: 'history_clear', since: since?.getTime() ?? null } });
}

/** The web links opened in the app as your default browser since the last call. */
export async function takeOpenedLinks(): Promise<string[]> {
	if (!isTauri) return [];
	const { invoke } = await import('@tauri-apps/api/core');
	return invoke<string[]>('web_page', { cmd: { cmd: 'take_opened' } });
}

let queue: Promise<void> = Promise.resolve();

async function send(command: WebPageCommand): Promise<void> {
	const { invoke } = await import('@tauri-apps/api/core');
	await invoke('web_page', { cmd: command });
}

/** Send one command, after every command sent before it. */
export function webPage(command: WebPageCommand): Promise<void> {
	const next = queue.then(() => send(command));
	queue = next.catch((e) => console.warn('[webPages] command failed', command.cmd, e));
	return next;
}

/** Each page's place, sent newest-only: a page in the main view and one
 *  beside it move on their own. */
const places = new Map<string, (command: WebPageCommand) => void>();
function place(id: string, command: WebPageCommand): void {
	let send = places.get(id);
	if (!send) {
		send = latestOnly<WebPageCommand>((c) => webPage(c), 'webPages');
		places.set(id, send);
	}
	send(command);
}

/** Pages on screen, as last placed. */
const onScreen = new Set<string>();

/** Show a page where it sits: only its newest place is sent. */
export function showWebPage(command: Extract<WebPageCommand, { cmd: 'show' }>): void {
	onScreen.add(command.id);
	place(command.id, command);
}

/** Swap the page `id` for a picture of itself (a `frozen` event), if it is
 *  on screen. The next `show` brings the page back. */
export function freezeWebPage(id: string): void {
	if (!onScreen.delete(id)) return;
	place(id, { cmd: 'freeze', id });
}

/** Hide the page `id`, if it is on screen. */
export function hideWebPage(id: string): void {
	if (!onScreen.delete(id)) return;
	place(id, { cmd: 'hide', id });
}

export async function onWebPageEvent(handler: (event: WebPageEvent) => void): Promise<() => void> {
	if (!isTauri) return () => {};
	const { listen } = await import('@tauri-apps/api/event');
	return listen<WebPageEvent>('web-page', (e) => handler(e.payload));
}
