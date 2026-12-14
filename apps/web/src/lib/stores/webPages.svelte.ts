/**
 * The open web pages in the Mac app. Each one is a main item at
 * `/web/<id>`, listed in the sidebar's Recents (`sidebar/recents`) and shown
 * by `WebPageView`. The Swift core owns the pages themselves
 * (`tauri/webPages`); this store keeps what the app draws: address, title,
 * whether it can go back, and the prompts and downloads waiting on the
 * person. agents/plan/mac-browser-plan.md, slice 1.
 *
 * The list is kept in this computer's storage, so open pages are still in
 * Recents after the app restarts. A page the core has not made since the
 * restart is made and loaded when it is next shown.
 */
import {
	onWebPageEvent,
	takeOpenedLinks,
	webPage,
	type WebExtension,
	type WebHistoryItem,
	type WebPageEvent,
} from '$lib/tauri/webPages';
import { windowShellStore } from '$lib/stores/window-shell.svelte';
import { siteOf } from '$lib/utils/webAddress';
import { webKeep } from '$lib/stores/webKeep.svelte';

const STORAGE_KEY = 'virtues-web-pages';
/** Whether extensions are on in this app: 'on', or absent for off. */
const EXTENSIONS_KEY = 'virtues-web-extensions';
/** Set once this window has started, so a reload does not open another page. */
const LAUNCHED_KEY = 'virtues-web-launched';
/** The most pages kept in the list. Older ones close. */
const MAX_PAGES = 60;
/** A page's color as the core sends it: `#rrggbb`, or "" for none. */
const HEX_COLOR = /^#[0-9a-f]{6}$/i;
/**
 * How long a page keeps its color after its site changes or it names none.
 * The next page's color usually arrives within it, so two colored sites
 * fade from one to the other with no flash of the card's paper between.
 */
const COLOR_HOLD_MS = 400;

export interface WebPage {
	id: string;
	url: string;
	title: string;
	loading: boolean;
	back: boolean;
	forward: boolean;
	/** When it was last on screen, or opened, in ms. Recents sorts by it. */
	seenAt: number;
	/** Why the last load failed, until the next one starts. */
	error: string | null;
	/** The address that failed to open, which Try again opens. */
	errorUrl: string | null;
	/** Whether a load has finished since the page was made, so a failed
	 *  load has a page under its message. */
	loaded: boolean;
	/** The page's own icon, as a PNG data address the core sends after a
	 *  load, or null until it has. Its tab and row show it in place of the globe. */
	icon: string | null;
	/** The color the page names for itself (its `theme-color`), as `#rrggbb`,
	 *  or null when it names none. Its tab and header take it (`tabs/pageTint`). */
	color: string | null;
}

/**
 * What a page's row asks or says: a site's question (`kind` camera,
 * microphone, or both), an offer to save a password you sent (`save`,
 * `update`), or a message about a fill (`notice`).
 */
export interface WebPrompt {
	rid: string;
	id: string;
	site: string;
	kind: string;
	username?: string;
	message?: string;
}

export interface WebDownload {
	name: string;
	path: string | null;
	state: 'started' | 'done' | 'failed';
	error: string | null;
	/** Bytes so far, and in all; `total` is 0 when the site does not say. */
	received: number;
	total: number;
}

/** The most downloads the header's menu lists. */
const MAX_DOWNLOADS = 6;
/** How long the address says "Link copied" after ⇧⌘C, in ms. */
const COPIED_MS = 1200;

/** A new page's id. */
function newId(): string {
	return `w-${crypto.randomUUID()}`;
}

class WebPagesStore {
	pages = $state<Record<string, WebPage>>({});
	/** Web pages open in this app: the Mac app, once its shell says so (the app layout). */
	available = $state(false);
	prompts = $state<WebPrompt[]>([]);
	/** This session's downloads, newest first, in the header's menu until cleared. */
	downloads = $state<WebDownload[]>([]);
	/** How far each loading page has come, 0 to 1, as the core reports it. */
	progress = $state<Record<string, number>>({});
	/** The page whose link ⇧⌘C just copied, while its address says so. */
	copied = $state<string | null>(null);
	#copiedTimer: ReturnType<typeof setTimeout> | undefined;
	/** Each page's pending loss of its color (`COLOR_HOLD_MS`). */
	#colorTimers = new Map<string, ReturnType<typeof setTimeout>>();
	/** Answers to `history`, by page. */
	#historyWaits = new Map<string, (lists: { back: WebHistoryItem[]; forward: WebHistoryItem[] } | null) => void>();
	/** The last find result for each page. */
	found = $state<Record<string, boolean>>({});
	/** A picture of each frozen page, shown in its place while a menu is open over it. */
	frozen = $state<Record<string, string>>({});
	/** What each page with the find bar open is looking for. A closed bar has no entry. */
	finding = $state<Record<string, string>>({});
	/** A request to put the cursor in a page's address (`id`) or find field
	 *  (`find`); `n` changes with each request, so a repeat still lands. */
	cursor = $state<{ id: string; field: 'address' | 'find'; n: number } | null>(null);
	/** A page whose next `show` takes the keyboard: one just sent to its first address. */
	focusOnShow: string | null = null;
	/** The added extensions, and whether they are on (Settings → This Mac). */
	extensions = $state<{ on: boolean; list: WebExtension[]; unavailable: boolean }>({
		on: false,
		list: [],
		unavailable: false,
	});
	/** Why adding or starting an extension failed, until the next try. */
	extensionError = $state<string | null>(null);
	/** Whether this app opens web links, once the core has said. */
	isDefaultBrowser = $state<boolean | null>(null);
	/** What is typed in the address of a page with no address yet: its history list filters by it. */
	typed = $state<Record<string, string>>({});

	#started = false;
	/** Waiting for the core to say whether this app is the default browser, at launch. */
	#launching = false;

	start(): void {
		if (this.#started) return;
		this.#started = true;
		this.#load();
		void onWebPageEvent((e) => this.#event(e)).then(async () => {
			const links = await this.#takeOpened();
			// Launched as your default browser with no link to open, the app
			// starts on a new web page, its address field ready to type in.
			if (!links && !sessionStorage.getItem(LAUNCHED_KEY)) {
				this.#launching = true;
				void webPage({ cmd: 'default_browser' });
			}
			sessionStorage.setItem(LAUNCHED_KEY, '1');
			if (localStorage.getItem(EXTENSIONS_KEY) === 'on') void webPage({ cmd: 'extensions_on', on: true });
		});
	}

	/** Turn extensions on or off for pages opened from now on. */
	setExtensions(on: boolean): void {
		if (on) localStorage.setItem(EXTENSIONS_KEY, 'on');
		else localStorage.removeItem(EXTENSIONS_KEY);
		this.extensions.on = on;
		this.extensionError = null;
		void webPage({ cmd: 'extensions_on', on });
	}

	addExtension(address: string): void {
		this.extensionError = null;
		if (!this.extensions.on) this.setExtensions(true);
		void webPage({ cmd: 'extension_add', address });
	}

	/** Open the web links macOS sent while Virtues is your default browser. */
	async #takeOpened(): Promise<number> {
		const links = await takeOpenedLinks();
		for (const url of links) this.openNew(url);
		return links.length;
	}

	/** On launch as your default browser: show an empty web page, reusing one already in front. */
	#openOnLaunch(): void {
		const route = windowShellStore.focusedTab?.route ?? '';
		const id = route.startsWith('/web/') ? route.slice('/web/'.length) : '';
		if (id && this.pages[id] && !this.pages[id].url) this.focusAddress(id);
		else this.openNew();
	}

	route(id: string): string {
		return `/web/${id}`;
	}

	/**
	 * Open a new page in the main view, empty or at `url`, as a new tab in
	 * tabs on top. Returns its id.
	 */
	openNew(url = ''): string {
		const id = this.create(url);
		const label = url ? siteOf(url) : 'New web page';
		if (windowShellStore.tabsOn) windowShellStore.openTab(this.route(id), { label });
		else windowShellStore.open(this.route(id), { label, surface: 'main' });
		return id;
	}

	/** Open `url` as a page beside the main item, where a clicked link opens. */
	openBeside(url: string): string {
		const id = this.create(url);
		windowShellStore.openBeside(this.route(id), { label: siteOf(url) });
		return id;
	}

	/** A new page, empty or at `url`. Returns its id. */
	create(url = ''): string {
		const id = newId();
		this.pages[id] = {
			id,
			url,
			title: '',
			loading: false,
			back: false,
			forward: false,
			seenAt: Date.now(),
			error: null,
			errorUrl: null,
			loaded: false,
			icon: null,
			color: null,
		};
		this.#trim();
		this.#save();
		return id;
	}

	get(id: string | undefined | null): WebPage | undefined {
		return id ? this.pages[id] : undefined;
	}

	/** The icon of the page at a `/web/<id>` route, once the core has sent it. */
	iconOf(route: string): string | null {
		return this.get(webPageId(route))?.icon ?? null;
	}

	/** The color the page at a `/web/<id>` route names for itself, once the core has sent it. */
	colorOf(route: string): string | null {
		return this.get(webPageId(route))?.color ?? null;
	}

	/** The open pages, most recently seen first. */
	get list(): WebPage[] {
		return Object.values(this.pages).sort((a, b) => b.seenAt - a.seenAt);
	}

	seen(id: string): void {
		const page = this.pages[id];
		if (!page) return;
		page.seenAt = Date.now();
		this.#save();
	}

	focusAddress(id: string): void {
		this.cursor = { id, field: 'address', n: (this.cursor?.n ?? 0) + 1 };
	}

	openFind(id: string): void {
		this.finding[id] ??= '';
		this.cursor = { id, field: 'find', n: (this.cursor?.n ?? 0) + 1 };
	}

	/** Find the next match, or the previous one. */
	find(id: string, backwards = false): void {
		const text = this.finding[id];
		if (text) void webPage({ cmd: 'find', id, text, backwards });
	}

	closeFind(id: string): void {
		delete this.finding[id];
		void webPage({ cmd: 'find_clear', id });
		void webPage({ cmd: 'focus', id });
	}

	go(id: string, url: string): void {
		const page = this.pages[id];
		if (!page || !url) return;
		// A page with no address yet is made by its next `show`, which then
		// takes the keyboard.
		if (!page.url) this.focusOnShow = id;
		delete this.typed[id];
		page.url = url;
		page.error = null;
		page.errorUrl = null;
		this.#save();
		void webPage({ cmd: 'go', id, url });
	}

	/** Open again the address that failed, from its message on the page. */
	retry(id: string): void {
		const page = this.pages[id];
		const url = page?.errorUrl || page?.url;
		if (page && url) this.go(id, url);
	}

	/** Put a failed load's message away, showing the page that was open before it. */
	clearError(id: string): void {
		const page = this.pages[id];
		if (!page) return;
		page.error = null;
		page.errorUrl = null;
	}

	/**
	 * The page's own Back and Forward lists, nearest first, or null when the
	 * core does not answer (an older app).
	 */
	history(id: string): Promise<{ back: WebHistoryItem[]; forward: WebHistoryItem[] } | null> {
		this.#historyWaits.get(id)?.(null);
		return new Promise((resolve) => {
			const timer = setTimeout(() => done(null), 500);
			const done = (lists: { back: WebHistoryItem[]; forward: WebHistoryItem[] } | null) => {
				clearTimeout(timer);
				if (this.#historyWaits.get(id) === done) this.#historyWaits.delete(id);
				resolve(lists);
			};
			this.#historyWaits.set(id, done);
			void webPage({ cmd: 'history', id });
		});
	}

	/** Go `index` steps through the page's history: -1 is one back, 1 one forward. */
	goIndex(id: string, index: number): void {
		if (this.pages[id]?.url && index !== 0) void webPage({ cmd: 'go_index', id, index });
	}

	/** Copy the page's address, and have its address say so for a moment (⇧⌘C). */
	async copyLink(id: string): Promise<void> {
		const page = this.pages[id];
		if (!page?.url) return;
		try {
			// Loaded on the first copy: ⇧⌘C is rare, and the app's first paint pays for every import here.
			const { copyText } = await import('$lib/utils/clipboard');
			await copyText(page.url);
		} catch {
			return;
		}
		clearTimeout(this.#copiedTimer);
		this.copied = id;
		this.#copiedTimer = setTimeout(() => (this.copied = null), COPIED_MS);
	}

	clearDownloads(): void {
		this.downloads = this.downloads.filter((d) => d.state === 'started');
	}

	/** Back or forward in the page's own history. */
	step(id: string, dir: 'back' | 'forward'): void {
		if (this.pages[id]?.url) void webPage({ cmd: dir, id });
	}

	/**
	 * Put a page away as closing its tab in tabs on top does: the core keeps
	 * its address and Back list and lets its process go, and the page stays
	 * in the list, so reopening the tab (⇧⌘T) shows it where it was.
	 */
	suspend(id: string): void {
		if (this.pages[id]) void webPage({ cmd: 'suspend', id });
	}

	close(id: string): void {
		if (!this.pages[id]) return;
		this.#forget(id);
		void webPage({ cmd: 'close', id });
	}

	/**
	 * Drop a closed page, and take it out of the window's Back and Forward,
	 * so the item behind it comes to the front: for a page a link opened,
	 * the page that opened it.
	 */
	/** A new color takes over at once; losing one waits `COLOR_HOLD_MS`. */
	#setColor(id: string, color: string | null): void {
		clearTimeout(this.#colorTimers.get(id));
		this.#colorTimers.delete(id);
		const apply = () => {
			this.#colorTimers.delete(id);
			const page = this.pages[id];
			if (!page || page.color === color) return;
			page.color = color;
			this.#save();
		};
		if (color) apply();
		else this.#colorTimers.set(id, setTimeout(apply, COLOR_HOLD_MS));
	}

	#forget(id: string): void {
		clearTimeout(this.#colorTimers.get(id));
		this.#colorTimers.delete(id);
		delete this.pages[id];
		this.prompts = this.prompts.filter((p) => p.id !== id);
		this.#save();
		windowShellStore.closeTabsByRoute(this.route(id));
	}

	answer(rid: string, allow: boolean): void {
		const prompt = this.prompts.find((p) => p.rid === rid);
		this.prompts = this.prompts.filter((p) => p.rid !== rid);
		if (!prompt || prompt.kind === 'notice') return;
		// A password you sent is saved, or forgotten, by the app's Rust.
		if (prompt.kind === 'save' || prompt.kind === 'update') {
			void webPage({ cmd: allow ? 'login_save' : 'login_dismiss', rid });
		} else {
			void webPage({ cmd: 'permission_answer', rid, allow });
		}
	}

	/** The page whose row speaks for `id`: a sign-in window's opener, else itself. */
	#owner(id: string): string {
		return this.#popups[id] ?? id;
	}

	/** The page each open sign-in window came from. */
	#popups: Record<string, string> = {};

	#event(e: WebPageEvent): void {
		switch (e.type) {
			case 'page': {
				const page = this.pages[e.id];
				if (!page) return;
				// Another site's icon would be wrong: the globe shows until the new
				// one arrives. Its color goes a moment later, unless the new
				// site's comes first.
				if (e.url && siteOf(e.url) !== siteOf(page.url)) {
					page.icon = null;
					this.#setColor(e.id, null);
				}
				if (e.url) page.url = e.url;
				page.title = e.title;
				page.loading = e.loading;
				page.back = e.back;
				page.forward = e.forward;
				if (e.loading) {
					page.error = null;
					page.errorUrl = null;
				} else {
					delete this.progress[e.id];
				}
				this.#save();
				return;
			}
			case 'visit': {
				const page = this.pages[e.id];
				if (page) page.loaded = true;
				return;
			}
			case 'color': {
				const page = this.pages[e.id];
				// A color that arrives after the page went on to another site is dropped.
				if (!page || siteOf(e.url) !== siteOf(page.url)) return;
				this.#setColor(e.id, HEX_COLOR.test(e.color) ? e.color : null);
				return;
			}
			case 'icon': {
				const page = this.pages[e.id];
				// An icon that arrives after the page went on to another site is dropped.
				if (!page || siteOf(e.url) !== siteOf(page.url)) return;
				page.icon = e.icon;
				this.#save();
				return;
			}
			case 'progress':
				if (this.pages[e.id]?.loading) this.progress[e.id] = e.p;
				return;
			case 'history':
				this.#historyWaits.get(e.id)?.({ back: e.back, forward: e.forward });
				return;
			case 'opened': {
				this.pages[e.id] = {
					id: e.id,
					url: e.url,
					title: '',
					loading: true,
					back: false,
					forward: false,
					seenAt: Date.now(),
					error: null,
					errorUrl: null,
					loaded: false,
					icon: null,
					color: null,
				};
				this.#trim();
				this.#save();
				// A link that opens a new window becomes a page of its own, in
				// front. A ⌘-clicked link waits in Recents.
				if (!e.background) windowShellStore.open(this.route(e.id), { label: siteOf(e.url), surface: 'main' });
				return;
			}
			case 'closed':
				// A page that closed itself (`window.close()`).
				if (this.pages[e.id]) this.#forget(e.id);
				return;
			case 'nav_error': {
				const page = this.pages[e.id];
				if (!page) return;
				page.error = e.error;
				page.errorUrl = e.url || page.url;
				return;
			}
			case 'find':
				this.found[e.id] = e.found;
				return;
			case 'frozen':
				this.frozen[e.id] = e.image;
				return;
			case 'permission':
				this.prompts = [...this.prompts, { rid: e.rid, id: this.#owner(e.id), site: e.site, kind: e.kind }];
				return;
			case 'login_offer': {
				const id = this.#owner(e.id);
				// A newer offer for the page replaces one not yet answered.
				const old = this.prompts.filter((p) => p.id === id && (p.kind === 'save' || p.kind === 'update'));
				for (const p of old) void webPage({ cmd: 'login_dismiss', rid: p.rid });
				this.prompts = [
					...this.prompts.filter((p) => !old.includes(p)),
					{ rid: e.rid, id, site: e.site, kind: e.update ? 'update' : 'save', username: e.username },
				];
				return;
			}
			case 'fill_failed':
				this.prompts = [
					...this.prompts,
					{ rid: `n-${crypto.randomUUID()}`, id: this.#owner(e.id), site: '', kind: 'notice', message: e.message },
				];
				return;
			case 'open_urls':
				void this.#takeOpened();
				return;
			case 'extensions':
				this.extensions = { on: e.on, list: e.list, unavailable: !!e.unavailable };
				return;
			case 'extension_error':
				this.extensionError = e.message;
				return;
			case 'default_browser':
				this.isDefaultBrowser = e.is;
				if (this.#launching) {
					this.#launching = false;
					if (e.is) this.#openOnLaunch();
				}
				return;
			case 'captured':
				void webKeep.captured(e);
				return;
			case 'popup_window':
				this.#popups[e.id] = e.opener;
				return;
			case 'popup_closed':
				delete this.#popups[e.id];
				return;
			case 'download': {
				const path = e.path || null;
				const old = this.downloads.find((d) => (path ? d.path === path : d.name === e.name));
				const state = e.state === 'progress' ? 'started' : e.state;
				const received = e.received ?? old?.received ?? 0;
				const total = e.total || old?.total || 0;
				const next: WebDownload = {
					name: e.name || old?.name || '',
					path: path ?? old?.path ?? null,
					state,
					error: e.error ?? null,
					received: state === 'done' ? Math.max(received, total) : received,
					total,
				};
				if (old) Object.assign(old, next);
				else this.downloads = [next, ...this.downloads].slice(0, MAX_DOWNLOADS);
				return;
			}
			case 'shortcut':
				// A ⌘ key typed while a page had focus: the app handles it as if
				// it had been typed in the app.
				window.dispatchEvent(
					new KeyboardEvent('keydown', {
						key: e.key,
						metaKey: true,
						shiftKey: e.shift,
						altKey: e.alt,
						ctrlKey: e.ctrl,
						bubbles: true,
						cancelable: true,
					})
				);
				return;
		}
	}

	#load(): void {
		try {
			const raw = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '[]') as Array<Partial<WebPage>>;
			for (const p of raw) {
				if (!p.id || typeof p.url !== 'string') continue;
				this.pages[p.id] = {
					id: p.id,
					url: p.url,
					title: p.title ?? '',
					loading: false,
					back: false,
					forward: false,
					seenAt: p.seenAt ?? 0,
					error: null,
					errorUrl: null,
					loaded: false,
					icon: typeof p.icon === 'string' && p.icon.startsWith('data:image/') ? p.icon : null,
					color: typeof p.color === 'string' && HEX_COLOR.test(p.color) ? p.color : null,
				};
			}
		} catch {
			// Storage that does not parse starts the list empty.
		}
	}

	#save(): void {
		const rows = this.list.map(({ id, url, title, seenAt, icon, color }) => ({ id, url, title, seenAt, icon, color }));
		try {
			localStorage.setItem(STORAGE_KEY, JSON.stringify(rows));
		} catch {
			// Full or blocked storage: the list lives until the app restarts.
		}
	}

	/** Close the oldest pages past the cap. */
	#trim(): void {
		const extra = this.list.slice(MAX_PAGES);
		for (const page of extra) this.close(page.id);
	}
}

export const webPages = new WebPagesStore();

/** The page id in a `/web/<id>` route, or '' for any other route. */
export function webPageId(route: string): string {
	return route.match(/^\/web\/(w-[a-z0-9-]+)/)?.[1] ?? '';
}
