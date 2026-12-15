/**
 * The home background: the setting, the installed styles, and the picture
 * they resolve to for today and the current appearance.
 *
 * The setting is stored on the server in `ui_preferences.background`, so
 * every device shows the same picture, and cached in localStorage with the
 * day's resolved picture so the first frame paints it without waiting on the
 * network. The rules for a setting are in lib/backgrounds/resolve.ts.
 *
 * Under a rotating setting the home control's arrows choose another picture
 * for the rest of the day (`ui_preferences.background_today`), and rotation
 * resumes the next day. What the arrows do is in lib/backgrounds/browse.ts,
 * which loads with the home control rather than at launch.
 *
 * A skill's view can be the background too (`view/<skill id>`). Home draws
 * it behind a new chat and it takes clicks (ChatView); the window's painting
 * shows nothing under it.
 */

import { backendUrl } from '$lib/config/backend';
import { getAssistantProfile, listSkills, request, updateUiPreferences } from '$lib/api/client';
import { hasView, isYours } from '$lib/skills/kind';
import { getTheme, isThemeDark } from '$lib/utils/theme';
import { BUILTIN_STYLES, DEFAULT_STYLE, WASH_STYLE, isBuiltin, isOffered, isStarter, starterFileUrl } from '$lib/backgrounds/builtin';
import {
	DIM_LUMINANCE,
	dayNumber,
	filesOf,
	find,
	focusPoint,
	formatAddress,
	isDrawn,
	parseSetting,
	pickForDay,
	inkOver,
	loopSources,
	pool,
	srcset,
	widen,
	widest,
	type Address,
	type Appearance,
	type AvailableStyle,
	type DrawnRenderer,
	type DownloadProgress,
	type LoopSource,
	type Picture,
	type SceneInk,
	type StyleManifest,
} from '$lib/backgrounds/resolve';

const SETTING_KEY = 'virtues-background';
const PICTURE_KEY = 'virtues-background-picture';

/**
 * What to draw. `none` draws nothing; a `picture` is files from an image
 * style, `dim` when it stands in for a dark version it does not have;
 * `drawn` is drawn by its renderer (lib/backgrounds/renderers.ts); `view`
 * is a skill's view, which home draws itself. `strip` and `focus` say
 * where a picture goes (`isStrip`); `ink` and `sample`, its narrowest file,
 * are for the words on it (lib/backgrounds/onScene.svelte.ts). `loop` is
 * the picture moving, played over it, or empty for a still.
 */
export type Shown =
	| { kind: 'none' }
	| { kind: 'picture'; key: string; avif: string; src: string; title: string; dim: boolean; strip: boolean; focus: [number, number]; ink: SceneInk; sample: string; loop: LoopSource[] }
	| { kind: 'drawn'; key: string; renderer: DrawnRenderer; params: unknown }
	| { kind: 'view'; key: string; skillId: string };

/**
 * Whether it fades up out of the bottom of the window. Watercolors are
 * painted for that, with their own top left unpainted, and the drawn styles
 * with marks (Dots, ASCII, the washes) keep them clear of the words. A
 * gradient, still or animated, fills the window with no fade: it is soft color in tones the
 * theme's ink reads over. The pictures that fill the window are no longer
 * offered (`isOffered`, lib/backgrounds/builtin.ts).
 * TODO(2026-12-02): migrate the picture half of Background.svelte's
 * full-window branch and onScene.svelte.ts away once no offered picture
 * fills the window for good.
 */
export function isStrip(s: Shown): boolean {
	return s.kind === 'drawn' ? s.renderer !== 'gradient' && s.renderer !== 'animated-gradient' : s.kind === 'picture' && s.strip;
}

/** A skill whose view can be the background: its id and its name. */
export interface ViewChoice {
	id: string;
	name: string;
}

/** Another picture for one day of a rotating setting. */
interface DayChoice {
	setting: string;
	day: number;
	address: string;
}

function isDayChoice(v: unknown): v is DayChoice {
	const o = v as DayChoice | null;
	return !!o && typeof o.setting === 'string' && typeof o.day === 'number' && typeof o.address === 'string';
}

interface CachedPicture {
	setting: string;
	day: number;
	address: string;
	picture: Picture;
}

/** The URL of a style's file, from its path in the manifest. The server's
 *  copy, unless the style is a starter the server isn't known to have: then
 *  a file the starter ships comes from the app, and any other file (a
 *  cached picture of the whole style, before the styles have loaded) still
 *  from the server. */
export function fileUrl(style: string) {
	const server = (rel: string) => backendUrl(`/api/backgrounds/files/${style}/${rel}`);
	if (!isStarter(style) || background.styles?.some((s) => s.style === style)) return server;
	return starterFileUrl(style, server);
}

function readStorage(key: string): string | null {
	try {
		return localStorage.getItem(key);
	} catch {
		return null;
	}
}

function writeStorage(key: string, value: string | null): void {
	try {
		if (value === null) localStorage.removeItem(key);
		else localStorage.setItem(key, value);
	} catch {
		// Storage disabled: the server still has the setting.
	}
}

function appearance(): Appearance {
	return typeof window !== 'undefined' && isThemeDark(getTheme()) ? 'dark' : 'light';
}

function readCachedPicture(): CachedPicture | null {
	const raw = readStorage(PICTURE_KEY);
	if (!raw) return null;
	try {
		return JSON.parse(raw) as CachedPicture;
	} catch {
		return null;
	}
}

class BackgroundStore {
	setting = $state(typeof window === 'undefined' ? '' : (readStorage(SETTING_KEY) ?? ''));
	styles = $state<StyleManifest[] | null>(null);
	appearance = $state<Appearance>(appearance());
	day = $state(dayNumber(new Date()));
	dayChoice = $state<DayChoice | null>(null);
	/** Styles the server can download, downloads in progress, and failed ones.
	 *  A starter style is not listed here: the pickers list it with the
	 *  styles the app ships, and the server downloads it whole on its own
	 *  (`#completeStarter`). */
	available = $state<AvailableStyle[]>([]);
	installing = $state<Record<string, DownloadProgress>>({});
	failed = $state<Record<string, string>>({});
	/** Whether the server was fetching its catalog at the last listing. */
	catalogPending = $state(false);
	/** Whether the last attempt to load the styles failed, before any loaded. */
	stylesUnavailable = $state(false);
	/** What is on screen: `shown` once it has loaded, or nothing if it could not. */
	arrived = $state<Shown>({ kind: 'none' });
	/** Your skills that have a view, then the ones that came with the server, once a picker asks. */
	views = $state<ViewChoice[] | null>(null);
	#cached = typeof window === 'undefined' ? null : readCachedPicture();
	#started = false;
	/** Set once the person changes the setting here, so a late profile does not undo it. */
	#changedHere = false;
	#midnight: ReturnType<typeof setTimeout> | null = null;
	/** Starter styles the server's catalog offers whole. */
	#wholeOffered: string[] = [];
	/** Starter styles this app has asked the server to download whole, once
	 *  each while it runs, so a download that keeps failing isn't retried in
	 *  a loop. */
	#completing = new Set<string>();
	/** Listings made again while the server fetched its catalog, with a
	 *  starter style in use. */
	#relists = 0;

	/**
	 * The setting home draws: the stored one, or the default style when
	 * nothing is chosen, when the stored style is no longer offered, or when
	 * the styles have loaded (or could not load) without it.
	 */
	readonly resolved = $derived.by((): string => {
		const s = parseSetting(this.setting);
		if (s.kind === 'plain' || s.kind === 'view') return this.setting;
		if (s.kind === 'default' || !isOffered(s.style)) return DEFAULT_STYLE;
		const loading = this.styles === null && !this.stylesUnavailable;
		// A style the app draws itself is all here before the server
		// answers, so a picture or a collection it no longer has falls
		// back now. A style of files waits for the server's list, which
		// may hold pictures the starter does not.
		const drawnHere = isBuiltin(s.style) && !isStarter(s.style);
		if (loading && !drawnHere) return this.setting;
		// The nearest part of the setting that still names pictures.
		return widen(this.allStyles, s) ?? DEFAULT_STYLE;
	});

	/** Today's picture for the setting, or null when the setting has none. */
	readonly today = $derived.by((): { address: string; picture: Picture } | null => {
		const setting = parseSetting(this.resolved);
		if (setting.kind !== 'path') return null;
		// A style you chose waits for the server, which may have it whole and
		// pick another picture from it. If the server can't be read, a
		// starter draws. The default draws its starter at once and never asks
		// the server, so nothing leaves it before you choose a background.
		const chosen = parseSetting(this.setting).kind === 'path';
		const waits = chosen && (!isBuiltin(setting.style) || (isStarter(setting.style) && !this.stylesUnavailable));
		if (this.styles === null && waits) {
			// Not loaded yet: the picture cached for this setting today, if any.
			const c = this.#cached;
			return c && c.setting === this.resolved && c.day === this.day ? { address: c.address, picture: c.picture } : null;
		}
		const items = this.pool;
		const choice = this.dayChoice;
		const pick =
			choice && choice.setting === this.resolved && choice.day === this.day
				? items.find((a) => formatAddress(a) === choice.address)
				: undefined;
		const address = pick ?? pickForDay(items, this.resolved, this.day);
		if (!address) return null;
		const picture = find(this.allStyles, address);
		return picture ? { address: formatAddress(address), picture } : null;
	});

	/** The styles the app ships, then the offered ones installed on the
	 *  server. A starter style the server has whole is the server's, in the
	 *  starter's place. */
	readonly allStyles = $derived.by((): StyleManifest[] => {
		const installed = this.styles ?? [];
		return [
			...BUILTIN_STYLES.map((b) => installed.find((s) => s.style === b.style) ?? b),
			...installed.filter((s) => !isBuiltin(s.style) && isOffered(s.style)),
		];
	});

	/**
	 * The styles a picker lists by name. The washes are left out: they are
	 * the tints under Plain (BackgroundPicker), never a style of their own.
	 */
	readonly listed = $derived.by((): StyleManifest[] => this.allStyles.filter((s) => s.style !== WASH_STYLE));

	/** Every picture the setting covers. */
	readonly pool = $derived.by((): Address[] => pool(this.allStyles, parseSetting(this.resolved)));

	readonly shown = $derived.by((): Shown => {
		const setting = parseSetting(this.resolved);
		if (setting.kind === 'plain') return { kind: 'none' };
		if (setting.kind === 'view') return { kind: 'view', key: setting.id, skillId: setting.id };
		const today = this.today;
		// Still loading, with nothing cached for today: draw nothing until the
		// picture is known.
		if (!today) return { kind: 'none' };
		const style = today.address.split('/')[0];
		if (isDrawn(today.picture)) {
			const manifest = this.allStyles.find((s) => s.style === style);
			if (!manifest || manifest.renderer === 'image') return { kind: 'none' };
			return { kind: 'drawn', key: today.address, renderer: manifest.renderer, params: today.picture.params };
		}
		const v = today.picture[this.appearance];
		const url = fileUrl(style);
		const dim = this.appearance === 'dark' && !!v.dim;
		return {
			kind: 'picture',
			key: `${today.address}:${this.appearance}`,
			avif: srcset(v, 'avif', url),
			src: widest(v, url),
			title: v.title,
			dim,
			strip: v.fade === 'top',
			focus: focusPoint(v),
			ink: inkOver(dim ? v.luminance * DIM_LUMINANCE : v.luminance),
			sample: url(filesOf(v)[0].rel),
			loop: loopSources(v, url),
		};
	});

	/** Load the styles and the stored setting once, and follow the appearance and the date. */
	start(): void {
		if (this.#started || typeof window === 'undefined') return;
		this.#started = true;

		window.addEventListener('themechange', () => (this.appearance = appearance()));
		// A laptop asleep at midnight, or a background tab, misses its timer:
		// when the window comes back, take up the date again, and try the
		// styles again if they could not load.
		document.addEventListener('visibilitychange', () => {
			if (document.visibilityState !== 'visible') return;
			this.#newDay();
			if (this.stylesUnavailable) void this.#loadStyles();
		});
		this.#scheduleMidnight();

		void this.#load();
	}

	async #load(): Promise<void> {
		try {
			const profile = await getAssistantProfile<{ ui_preferences?: { background?: unknown; background_today?: unknown } }>();
			const stored = profile.ui_preferences?.background;
			const choice = profile.ui_preferences?.background_today;
			if (!this.#changedHere) {
				this.dayChoice = isDayChoice(choice) ? choice : null;
				this.#remember(typeof stored === 'string' ? stored : '');
			}
		} catch (error) {
			// No server yet (setup) or unreachable: keep the cached setting.
			console.warn('Background setting not loaded:', error);
		}
		if (parseSetting(this.setting).kind === 'path') await this.#loadStyles();
	}

	/** Load the installed styles if they are not loaded yet, for the pickers. */
	async ensureStyles(): Promise<void> {
		if (this.styles === null || this.stylesUnavailable) await this.#loadStyles();
	}

	/** Load the skills whose view can be the background, for the pickers. */
	async ensureViews(): Promise<void> {
		if (this.views !== null) return;
		try {
			const skills = await listSkills();
			this.views = skills
				.filter((a) => hasView(a) && !a.archived_at)
				.sort((a, b) => Number(isYours(b)) - Number(isYours(a)) || a.name.localeCompare(b.name))
				.map((a) => ({ id: a.id, name: a.name }));
		} catch (error) {
			// The pickers show no views; the next open asks again.
			console.warn('Views for the background not loaded:', error);
		}
	}

	/** The name of a skill whose view can be the background, once they have loaded. */
	viewName(id: string): string | null {
		return this.views?.find((s) => s.id === id)?.name ?? null;
	}

	/** Load the styles again: after a download starts, and while it runs. */
	async refresh(): Promise<void> {
		await this.#loadStyles();
	}

	async #loadStyles(): Promise<void> {
		try {
			const res = await request<{
				styles: StyleManifest[];
				available?: AvailableStyle[];
				installing?: Record<string, DownloadProgress>;
				failed?: Record<string, string>;
				catalog_pending?: boolean;
			}>('/backgrounds');
			this.styles = res.styles;
			const offered = res.available ?? [];
			this.available = offered.filter((a) => !isStarter(a.style) && isOffered(a.style));
			this.#wholeOffered = offered.filter((a) => isStarter(a.style)).map((a) => a.style);
			this.installing = res.installing ?? {};
			this.failed = res.failed ?? {};
			this.catalogPending = res.catalog_pending ?? false;
			this.stylesUnavailable = false;
			this.#cacheToday();
			void this.#completeStarter();
			this.#relistWhileFetching();
		} catch (error) {
			// Styles that loaded before stay as they are, so the picture does not
			// change. With none loaded yet, home shows today's cached picture, or
			// the default's starter; the next ensureStyles() or a return to the
			// window tries again.
			console.warn('Background styles not loaded:', error);
			if (this.styles === null) this.stylesUnavailable = true;
		}
	}

	/**
	 * When the setting is a starter style and the server's catalog now offers
	 * it whole, have the server download it. That happens once its account
	 * can download, which on a new server is after Setup's Your AI. Until the
	 * download finishes the starter draws; then the server's copy takes its
	 * place and the setting rotates through every picture.
	 */
	async #completeStarter(): Promise<void> {
		const setting = parseSetting(this.setting);
		if (setting.kind !== 'path' || !isStarter(setting.style)) return;
		const style = setting.style;
		if (!this.#wholeOffered.includes(style) || this.#completing.has(style) || this.installing[style]) return;
		this.#completing.add(style);
		try {
			await request(`/backgrounds/install/${encodeURIComponent(style)}`, { method: 'POST' });
			do {
				await new Promise((resolve) => setTimeout(resolve, 2000));
				await this.refreshDownloads();
			} while (this.installing[style]);
		} catch (error) {
			console.warn(`Downloading all of ${style} did not finish:`, error);
			return;
		}
		await this.#loadStyles();
	}

	/**
	 * A server that has just become able to download fetches its catalog in
	 * the background and lists nothing to download until it lands. With a
	 * starter style in use, list again every few seconds for a minute, so the
	 * whole style starts downloading without waiting for a picker to open.
	 */
	#relistWhileFetching(): void {
		const setting = parseSetting(this.setting);
		if (!this.catalogPending || setting.kind !== 'path' || !isStarter(setting.style) || this.#relists >= 20) return;
		this.#relists++;
		setTimeout(() => void this.#loadStyles(), 3000);
	}

	/** Downloads in progress and failed, without the manifests, while a download runs. */
	async refreshDownloads(): Promise<void> {
		const res = await request<{ installing: Record<string, DownloadProgress>; failed: Record<string, string> }>(
			'/backgrounds/downloads',
		);
		this.installing = res.installing;
		this.failed = res.failed;
	}

	/** A download that did not start, said on its card. */
	noteFailure(style: string, message: string): void {
		this.failed = { ...this.failed, [style]: message };
	}

	#remember(setting: string): void {
		this.setting = setting;
		writeStorage(SETTING_KEY, setting || null);
	}

	#cacheToday(): void {
		const today = this.today;
		if (!today) {
			writeStorage(PICTURE_KEY, null);
			return;
		}
		const value: CachedPicture = { setting: this.resolved, day: this.day, ...today };
		this.#cached = value;
		writeStorage(PICTURE_KEY, JSON.stringify(value));
	}

	/** Move to today's date if it changed, and set the next midnight timer. */
	#newDay(): void {
		const today = dayNumber(new Date());
		if (today !== this.day) {
			this.day = today;
			if (this.styles) this.#cacheToday();
		}
		this.#scheduleMidnight();
	}

	#scheduleMidnight(): void {
		if (this.#midnight) clearTimeout(this.#midnight);
		const now = new Date();
		const next = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 0, 0, 5);
		this.#midnight = setTimeout(() => this.#newDay(), next.getTime() - now.getTime());
	}

	/**
	 * Another picture for today under a rotating setting, until midnight.
	 * The home control's arrows choose it (lib/backgrounds/controls.ts).
	 */
	async chooseForToday(address: string): Promise<void> {
		this.#changedHere = true;
		const choice: DayChoice = { setting: this.resolved, day: this.day, address };
		this.dayChoice = choice;
		this.#cacheToday();
		await updateUiPreferences({ background_today: choice });
	}

	/** Change the setting and save it to the server. */
	async set(setting: string): Promise<void> {
		const parsed = parseSetting(setting);
		const value = parsed.kind === 'default' ? '' : setting;
		this.#changedHere = true;
		this.#remember(value);
		const fromServer = parsed.kind === 'path' && (!isBuiltin(parsed.style) || isStarter(parsed.style));
		if (fromServer && this.styles === null) await this.#loadStyles();
		else this.#cacheToday();
		await updateUiPreferences({ background: value });
		void this.#completeStarter();
	}
}

export const background = new BackgroundStore();
