/**
 * Tauri IPC Bridge
 *
 * Provides type-safe wrappers for communicating with the Tauri backend.
 * All functions are no-ops when running in a browser (non-Tauri environment).
 */

import { isIOS, isLinux, isMacOS, isTauri, isWindows } from '$lib/utils/platform';
import { latestOnly } from './latestOnly';

// Lazy load Tauri API to avoid errors in browser environment
async function getInvoke() {
	if (!isTauri) return null;
	const { invoke } = await import('@tauri-apps/api/core');
	return invoke;
}

// ─── Servers on this network ────────────────────────────────────────────────

/** A Virtues server the network search found. `claimed` is null from a server
 *  too old to say. */
export interface NetworkServer {
	name: string;
	origin: string;
	claimed: boolean | null;
}

/**
 * Virtues servers on this device's network, found by a subnet scan rather
 * than mDNS (`plugin:reach|discover`). Empty in a browser and when the scan
 * fails. Empty never means there is no server: some networks keep devices
 * apart, and a virtual machine's shared networking hides it from the scan.
 */
export async function serversOnNetwork(): Promise<NetworkServer[]> {
	const invoke = await getInvoke();
	if (!invoke) return [];
	try {
		const r = await invoke<{ servers?: NetworkServer[] }>('plugin:reach|discover');
		return r.servers ?? [];
	} catch {
		return [];
	}
}

// ─── Command-surface negotiation ────────────────────────────────────────────
//
// This file is served by the BOX but calls into the APP — two artifacts with
// separate version lines and, until now, nothing negotiated between them. A box
// newer than the installed app `invoke()`s a command that does not exist and
// throws inside whatever feature needed it. That is a live defect today, not a
// future one; it stayed quiet only because the command list stopped changing.
//
// `shellSurface()` asks the app what it supports. `shellSupports(n)` is the
// gate: check it and degrade the feature deliberately, rather than letting an
// unknown command reject somewhere the user cannot interpret.
//
// The Rust side is `COMMAND_SURFACE_VERSION` in src-tauri/src/lib.rs; the two
// must move together. See agents/record/spa-delivery.md.

/** Surface version of a shell too old to answer the question at all. */
const SURFACE_UNKNOWN = 0;

let surfaceCache: number | null = null;

/**
 * The running shell's command-surface version, or 0 in a plain browser and in
 * any shell predating the command itself (which is indistinguishable from — and
 * treated identically to — "supports nothing new"). Cached; the shell cannot
 * change under a running page.
 */
export async function shellSurface(): Promise<number> {
	if (surfaceCache !== null) return surfaceCache;
	const invoke = await getInvoke();
	if (!invoke) return (surfaceCache = SURFACE_UNKNOWN);
	try {
		const v = await invoke<number>('command_surface_version');
		return (surfaceCache = typeof v === 'number' ? v : SURFACE_UNKNOWN);
	} catch {
		// Command absent → a shell older than this negotiation. Not an error:
		// it is exactly the case this mechanism exists to detect.
		return (surfaceCache = SURFACE_UNKNOWN);
	}
}

/**
 * Whether the running shell is new enough for a feature needing surface `min`.
 *
 * Use this to decide, not to assert — the caller should show something honest
 * when it returns false ("update the app to use this"), never a thrown IPC
 * error.
 */
export async function shellSupports(min: number): Promise<boolean> {
	return (await shellSurface()) >= min;
}

/** The app updater's state, mirrored from the shell. See `UpdateStateView` in
 *  main.rs. `null` everywhere the self-updater doesn't exist — plain browsers,
 *  mobile, Windows/Linux shells, and shells predating the command — which the
 *  UI must treat as silence, never as up-to-date. */
export interface AppUpdateState {
	/** A downloaded release waiting for a relaunch, e.g. "1.0.24". */
	stagedVersion: string | null;
	lastCheck:
		| { outcome: 'up_to_date' }
		| { outcome: 'staged'; version: string }
		| { outcome: 'failed'; error: string }
		| null;
}

/**
 * What the shell's self-updater knows. Until this command, a staged update was
 * visible ONLY in the menu-bar tray — nothing the SPA rendered could see it,
 * which is how "is my app current" became unanswerable from inside the app.
 */
export async function appUpdateState(): Promise<AppUpdateState | null> {
	const invoke = await getInvoke();
	if (!invoke) return null;
	try {
		const r = await invoke<{
			staged_version: string | null;
			last_check: AppUpdateState['lastCheck'];
		} | null>('update_state_cmd');
		if (!r) return null;
		return { stagedVersion: r.staged_version ?? null, lastCheck: r.last_check ?? null };
	} catch {
		return null;
	}
}

/** Ask the shell to run an update check now. Fire-and-forget: re-read
 *  appUpdateState() for the verdict. Silently nothing in browsers/mobile/old
 *  shells — same contract as every other addition. */
export async function checkAppUpdate(): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) return;
	try {
		await invoke('check_app_update_cmd');
	} catch {
		// Shell predates the command — the caller's state read shows nothing new.
	}
}

/**
 * Restart into a staged app update.
 *
 * Resolves `false` when nothing happened — no shell, a shell too old for the
 * command, or a shell that found nothing staged after all. It never resolves
 * `true`: a successful apply restarts the process, so the caller is gone. The
 * point of the return is that a caller can tell "restarting" from "that did
 * nothing", and a chip that does nothing when pressed can take itself down.
 */
export async function applyAppUpdate(): Promise<boolean> {
	const invoke = await getInvoke();
	if (!invoke) return false;
	try {
		return (await invoke<boolean>('apply_update_cmd')) ?? false;
	} catch {
		// Shell too old for the command — the chip that calls this only renders
		// when appUpdateState() answered, so this is belt-and-braces.
		return false;
	}
}

/** What the native shell reports about itself. See `ShellIdentity` in lib.rs. */
export interface ShellIdentity {
	/** The native app's version — `tauri.conf.json > version`. */
	appVersion: string;
	/** Command contract this shell exposes. */
	commandSurface: number;
	/**
	 * The OTA bundle the active pointer names, or null for the baked build. It
	 * can be newer than the page on screen: a bundle staged since this page
	 * loaded becomes active at once and runs from the next load.
	 */
	activeBundle: string | null;
	/** The OTA bundle this page was loaded from, or null for the baked build. */
	servingBundle: string | null;
	/** What the last update check concluded; null if none has run. */
	lastCheck: OtaCheck | null;
}

/**
 * Outcome of the shell's last OTA check. Mirrors `Outcome` in web_bundle.rs;
 * every outcome carries `at`, the check's time in unix seconds.
 */
export type OtaCheck = { at?: number } & (
	| { state: 'up_to_date' }
	| { state: 'applied'; contentHash: string }
	| { state: 'shell_too_old'; needs: number; have: number }
	/** The box answered 404: it serves no bundle. */
	| { state: 'no_bundle_on_box' }
	| { state: 'box_unavailable'; status: number | null }
	/** This app's own UI is a local `dev` build, so it takes no box bundle. */
	| { state: 'dev_build' }
	| { state: 'unusable'; contentHash: string }
	| { state: 'refused_before'; contentHash: string }
	| { state: 'check_failed'; error: string }
	| { state: 'rolled_back'; contentHash: string }
);

/**
 * Whether this page runs the app's own copy of the UI (the `virtues://` origin
 * on the Mac and the phone) rather than the copy the box serves (a browser, and
 * the Windows and Linux apps). Only the app's own copy updates over the air.
 */
export function runsOwnCopy(): boolean {
	return typeof location !== 'undefined' && location.protocol === 'virtues:';
}

/**
 * A downloaded interface that this page is not running yet, or null. The
 * active pointer moves when a bundle is staged; the page moves at its next load.
 */
export function stagedBundle(s: ShellIdentity): string | null {
	return s.activeBundle && s.activeBundle !== s.servingBundle ? s.activeBundle : null;
}

/**
 * One line describing the shell's last update check, or null when there is
 * nothing worth saying. Silent for the ordinary states: "up to date" and "your
 * box serves no bundle" are not news, and neither is a bundle this page is
 * already running or one the Interface row already names as staged.
 * `shell_too_old` always speaks: everything is working correctly and the user
 * still sees stale UI, which without an explanation reads as a bug.
 */
export function describeOtaCheck(s: ShellIdentity): string | null {
	const c = s.lastCheck;
	if (!c || !runsOwnCopy()) return null;
	switch (c.state) {
		case 'shell_too_old':
			return `Your server has a newer interface that needs a newer app (needs ${c.needs}, this app has ${c.have}). ${
				isIOS ? 'Update the app from the App Store.' : isMacOS ? 'Update the Virtues app on this Mac.' : 'Update the app.'
			}`;
		case 'applied':
			if (c.contentHash === s.servingBundle || c.contentHash === s.activeBundle) return null;
			return 'This app downloaded a newer interface and switches to it the next time it reloads.';
		case 'unusable':
			// The box offered a bundle the shell could not verify or unpack.
			return "Your server offered a newer interface this app couldn't use, so it's staying on the one it has.";
		case 'refused_before':
		case 'rolled_back':
			// The device is deliberately refusing the box's bundle after a
			// failed boot, which otherwise looks like OTA silently not working.
			return "A newer interface didn't start on this device, so the app set it aside. Your next server update clears it.";
		case 'box_unavailable':
		case 'check_failed':
			// A missed check is retried on the next foreground and launch; it
			// is news only when it is the last word on why nothing changed.
			return "This app couldn't check your server for a newer interface. It tries again the next time you open it.";
		case 'up_to_date':
		case 'dev_build':
		case 'no_bundle_on_box':
		default:
			return null;
	}
}

/**
 * Ask the shell what it is. `null` in a plain browser or on a shell too old to
 * answer — both mean "no native identity to show", not an error.
 *
 * This is the third of three version lines. The SPA knows what it was built
 * from (`$lib/build`) and the box reports its own (`/health`), but only the
 * shell can say whether this UI arrived over the air or shipped inside the app.
 */
export async function shellIdentity(): Promise<ShellIdentity | null> {
	const invoke = await getInvoke();
	if (!invoke) return null;
	try {
		const r = await invoke<{
			app_version: string;
			command_surface: number;
			active_bundle: string | null;
			serving_bundle?: string | null;
			last_check: OtaCheck | null;
		}>('shell_identity_cmd');
		const activeBundle = r.active_bundle ?? null;
		// A shell that predates the field cannot say which bundle this page
		// came from; the active pointer is the nearest answer it has.
		const serving = 'serving_bundle' in r ? r.serving_bundle : activeBundle;
		return {
			appVersion: r.app_version,
			commandSurface: r.command_surface,
			activeBundle,
			servingBundle: serving ?? null,
			lastCheck: r.last_check ?? null
		};
	} catch {
		return null;
	}
}

/**
 * Ask the shell to check the box for a newer UI bundle.
 *
 * Best-effort by design: it needs command surface 2, and `bundle-contract.json`
 * deliberately still requires only 1, so on an older shell this is a no-op
 * rather than a reason to strand the client. Returns immediately — the shell
 * does the work on its own thread.
 *
 * Call this when the app returns to the foreground. The launch-time check alone
 * is not enough: the mobile app stays alive for days (the mic session doubles as
 * the background keepalive), so a phone that is never cold-started would never
 * check again.
 */
export async function otaCheckNow(): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) return;
	try {
		await invoke('ota_check_now');
	} catch {
		// Shell older than surface 2, or desktop. Nothing to do.
	}
}

/**
 * Has a newer UI bundle been staged since this page loaded? Each page load is
 * pinned to one bundle (src-tauri/src/web_bundle.rs), so a staged bundle takes
 * effect at the next load, and the app reloads while it is hidden to get
 * there. False on a shell older than surface 8 or outside the app.
 */
export async function bundleUpdateReady(): Promise<boolean> {
	if (!(await shellSupports(8))) return false;
	const invoke = await getInvoke();
	if (!invoke) return false;
	try {
		return (await invoke<boolean>('bundle_update_ready')) === true;
	} catch {
		return false;
	}
}

/**
 * Tell the shell this UI booted successfully.
 *
 * An OTA bundle is *pending* until this lands. If the app starts and still
 * finds one pending, that bundle failed to come up and is abandoned — so
 * **failing to call this rolls back every update**, which is the intended
 * failure direction but a silent one if the call is simply forgotten.
 *
 * Call it once the app has actually rendered, not on module load: the point is
 * to prove the bundle works, and a module that parses is not a page that
 * renders. No-op outside Tauri and on shells without the command.
 */
export async function reportBootOk(): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) return;
	try {
		await invoke('bundle_boot_ok');
	} catch {
		// Older shell without the command, or a desktop build that does not use
		// overlays. Nothing to report to, and nothing broken.
	}
}

/**
 * Open a URL in the user's default *system* browser.
 *
 * In a plain browser this is just `window.open(url, '_blank')`. But inside the
 * Tauri desktop shell the webview **silently drops** `window.open`/`target=_blank`
 * to external origins, so Stripe checkout, the billing portal, social links and
 * citations never open — the user clicks and nothing happens. Route every
 * external open through here: under Tauri it calls the opener plugin (granted by
 * the `opener:default` capability), and falls back to `window.open` everywhere
 * else (and if the plugin call ever throws).
 */
export async function openExternal(url: string): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) {
		window.open(url, '_blank', 'noopener');
		return;
	}
	try {
		await invoke('plugin:opener|open_url', { url });
	} catch (e) {
		console.error('[tauri] openExternal failed; falling back to window.open', e);
		window.open(url, '_blank', 'noopener');
	}
}

/** The surface that added `location-probe|sign_in` (iOS). */
export const SIGN_IN_SHEET_SURFACE = 14;

/** Fired on `window` when the sign-in sheet closes, the way `focus` fires
 *  when someone comes back from the system browser. */
export const SIGN_IN_CLOSED = 'virtues:sign-in-closed';

/**
 * Whether this shell opens sign-ins in Apple's sign-in sheet. iOS only: in
 * Safari the app went to the background, and Safari could not reach the
 * app's listener a sign-in returns through.
 */
export async function canSignInSheet(): Promise<boolean> {
	return isIOS && shellSupports(SIGN_IN_SHEET_SURFACE);
}

/**
 * Open a service's sign-in: in the sign-in sheet where the shell has one,
 * otherwise in the system browser. Returns once it is open, not when it
 * ends; `SIGN_IN_CLOSED` fires when the sheet closes, and `reloadOnReturn`
 * in `connectDispatch.ts` listens for it.
 */
export async function openSignIn(url: string): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke || !(await canSignInSheet())) return openExternal(url);
	invoke('plugin:location-probe|sign_in', { payload: { url } })
		.catch((e) => console.error('[tauri] sign-in sheet failed', e))
		.finally(() => window.dispatchEvent(new Event(SIGN_IN_CLOSED)));
}

/** The surface that added `browser_login` (lib.rs `COMMAND_SURFACE_VERSION`). */
export const BROWSER_LOGIN_SURFACE = 10;

/**
 * Whether this shell can log in to a source in a window of its own. Desktop
 * only: the phone's shell shares the surface number but not the command.
 */
export async function canBrowserLogin(): Promise<boolean> {
	const desktop = (isMacOS && !isIOS) || isWindows || isLinux;
	if (!desktop) return false;
	return shellSupports(BROWSER_LOGIN_SURFACE);
}

/** One cookie from a sign-in. A shell older than the full jar sends only
 *  `name` and `value`. `expires` is Unix seconds. */
export interface JarCookie {
	name: string;
	value: string;
	domain?: string | null;
	path?: string | null;
	expires?: number | null;
	secure?: boolean | null;
	http_only?: boolean | null;
	same_site?: string | null;
}

/**
 * Open a source's login page in a window of the app's own and resolve with the
 * site's cookies once every name in `cookies` is set, including the cookies of
 * any other `domains` the sign-in uses. The window is incognito
 * and closes itself on success. Rejects with `'closed'` when the person closes
 * it first, `'timeout'` after 15 minutes, `'already open'` on a second call.
 */
export async function browserLogin(
	sourceId: string,
	url: string,
	cookies: string[],
	title: string,
	domains: string[] = []
): Promise<JarCookie[]> {
	const invoke = await getInvoke();
	if (!invoke) throw new Error('not in the app');
	return invoke<JarCookie[]>('browser_login', { sourceId, url, cookies, title, domains });
}

/** The surface that added `browser_login_user_agent` (lib.rs `COMMAND_SURFACE_VERSION`). */
export const BROWSER_LOGIN_USER_AGENT_SURFACE = 17;

/**
 * The user agent a `browserLogin` session was made with, or null on a shell
 * older than the command. The connect form sends it beside the cookies, so a
 * sync on the server replays the session as the browser the site already saw.
 */
export async function browserLoginUserAgent(): Promise<string | null> {
	const invoke = await getInvoke();
	if (!invoke || !(await shellSupports(BROWSER_LOGIN_USER_AGENT_SURFACE))) return null;
	return invoke<string>('browser_login_user_agent');
}

/** The surface that added `chatgpt_sign_in` (lib.rs `COMMAND_SURFACE_VERSION`). */
export const CHATGPT_SIGN_IN_SURFACE = 19;

/**
 * Whether this page can take the callback of a ChatGPT sign-in: `ready` in
 * the desktop app, `update` in a desktop app older than the command, and
 * `elsewhere` in a browser or on a phone, whose shell shares the surface
 * number but not the command.
 */
export async function chatGptSignInSupport(): Promise<'ready' | 'update' | 'elsewhere'> {
	const desktop = (isMacOS && !isIOS) || isWindows || isLinux;
	if (!desktop) return 'elsewhere';
	return (await shellSupports(CHATGPT_SIGN_IN_SURFACE)) ? 'ready' : 'update';
}

/** What OpenAI's redirect carried. `clientId` is the client id OpenAI issues
 *  on a first sign-in, or null when the callback had none. `error` is the
 *  OAuth error OpenAI sent in place of a code (then `code` is empty), for
 *  the server to judge. */
export interface ChatGptCallback {
	code: string;
	state: string;
	clientId: string | null;
	error: string | null;
	errorDescription: string | null;
}

/**
 * Open the server's ChatGPT authorize URL in the system browser and resolve
 * with the `code` and `state` of OpenAI's redirect to the app's loopback
 * callback (src-tauri/src/chatgpt_plan.rs). A callback carrying OpenAI's
 * OAuth error resolves with it, for the server to word. Rejects with words
 * for the person: the port is taken, five minutes passed, or a newer call
 * started.
 */
export async function chatGptSignIn(authUrl: string): Promise<ChatGptCallback> {
	const invoke = await getInvoke();
	if (!invoke) throw new Error('Sign in from the Virtues app on your Mac.');
	try {
		const r = await invoke<{
			code: string;
			state: string;
			client_id?: string | null;
			error?: string | null;
			error_description?: string | null;
		}>('chatgpt_sign_in', { authUrl });
		return {
			code: r.code,
			state: r.state,
			clientId: r.client_id ?? null,
			error: r.error ?? null,
			errorDescription: r.error_description ?? null,
		};
	} catch (e) {
		throw e instanceof Error ? e : new Error(String(e));
	}
}

/** The surface that added `server_install_start` / `server_install_status`
 *  (lib.rs `COMMAND_SURFACE_VERSION`). */
export const SERVER_INSTALL_SURFACE = 20;

/** Whether this page can install the server on this computer: `ready` in the
 *  Mac app, `update` in a Mac app older than the commands, and `elsewhere`
 *  anywhere else. */
export async function serverInstallSupport(): Promise<'ready' | 'update' | 'elsewhere'> {
	if (!isMacOS || isIOS || !(await getInvoke())) return 'elsewhere';
	return (await shellSupports(SERVER_INSTALL_SURFACE)) ? 'ready' : 'update';
}

/** How an install on this Mac is going (src-tauri/src/server_install.rs). */
export interface ServerInstallStatus {
	state: 'idle' | 'running' | 'done' | 'failed';
	/** The installer's sections so far, oldest first. */
	phases: string[];
	/** The one-time pairing code, once the server runs. */
	pair: { code: string; addresses: string[]; expires_at: string | null } | null;
	/** What went wrong, in a sentence, once it failed. */
	error: string | null;
	/** The installer's last lines, for "Show details". An app before 1.0.36
	 *  sends none. */
	log?: string[];
}

/** The surface where `server_install_start` takes a channel
 *  (lib.rs `COMMAND_SURFACE_VERSION`). An older app ignores the argument and
 *  installs the released server, so the choice is offered only from here. */
export const SERVER_INSTALL_CHANNEL_SURFACE = 23;

/** Whether this app can install an early build of the server. */
export async function serverInstallTakesChannel(): Promise<boolean> {
	if (!isMacOS || isIOS || !(await getInvoke())) return false;
	return shellSupports(SERVER_INSTALL_CHANNEL_SURFACE);
}

/** Which builds an install takes, in the server's own names (cli/channel.rs). */
export type ServerChannel = 'stable' | 'prerelease';

/** Start installing the server on this Mac. macOS asks for the password. */
export async function startServerInstall(channel: ServerChannel = 'stable'): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) throw new Error('Install the server from the Virtues app on your Mac.');
	await invoke('server_install_start', { channel });
}

/** How the install on this Mac is going. */
export async function serverInstallStatus(): Promise<ServerInstallStatus> {
	const invoke = await getInvoke();
	if (!invoke) throw new Error('Install the server from the Virtues app on your Mac.');
	return invoke<ServerInstallStatus>('server_install_status');
}

/** The surface that added the Browser pane (lib.rs `COMMAND_SURFACE_VERSION`). */
export const BROWSER_PANE_SURFACE = 11;

/** Whether this shell can show the Browser as a pane beside the app's view. */
export async function canBrowserPane(): Promise<boolean> {
	if (!isMacOS || isIOS) return false;
	return shellSupports(BROWSER_PANE_SURFACE);
}

/** Show `url` in the Browser pane. */
export async function browserPaneOpen(url: string): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) return;
	await invoke('browser_pane_open', { url });
}

type PaneRect = { x: number; y: number; width: number; height: number };

/**
 * Reports go to the shell one at a time, newest wins (`latestOnly`). The
 * Browser tab reports every frame while a pane animates, and the shell runs
 * each report as its own task: a show sent just before a hide could finish
 * after it and leave the page on screen over whatever came next.
 */
const sendBounds = latestOnly(async (rect: PaneRect | null) => {
	const invoke = await getInvoke();
	if (!invoke) return;
	const r = rect ?? { x: 0, y: 0, width: 0, height: 0 };
	await invoke('browser_pane_bounds', { ...r, visible: rect !== null });
}, 'browserPaneBounds');

/**
 * Where the Browser pane sits in the window, in CSS pixels of this page, or
 * `null` when it is not on screen. The native view follows it: it draws above
 * the page, so it must hide whenever the pane does.
 */
export async function browserPaneBounds(rect: PaneRect | null): Promise<void> {
	sendBounds(rect);
}

/** The Browser toolbar. */
export async function browserPaneGo(action: 'back' | 'forward' | 'reload'): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) return;
	await invoke('browser_pane_go', { action });
}

/** The Browser's bar while the assistant drives: take control, hand it back,
 *  answer a handoff (`done` / `decline`), or stop. */
export async function browserPaneAgent(
	action: 'take' | 'resume' | 'done' | 'decline' | 'stop'
): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) return;
	await invoke('browser_pane_agent', { action });
}

/** Who is driving the Browser: the assistant (`driving`), the owner after
 *  taking over (`paused`), or the owner because the assistant asked
 *  (`handoff`, what it asked for). */
export interface BrowserAgentState {
	driving: boolean;
	paused: boolean;
	handoff: string | null;
}

/** One step the assistant took in the Browser, with the page after it. */
export interface BrowserStepEvent {
	/** open, snapshot, click, type, press, scroll, screenshot or handoff. */
	op?: string;
	what: string;
	ok: boolean;
	url: string;
	thumb: string | null;
}

/** Listen for the shell's reports on the assistant in the Browser. */
export async function onBrowserAgent(
	onState: (state: BrowserAgentState) => void,
	onStep: (step: BrowserStepEvent) => void
): Promise<() => void> {
	if (!isTauri) return () => {};
	const { listen } = await import('@tauri-apps/api/event');
	const offs = await Promise.all([
		listen<BrowserAgentState>('browser:agent', (e) => onState(e.payload)),
		listen<BrowserStepEvent>('browser:step', (e) => onStep(e.payload))
	]);
	return () => offs.forEach((off) => off());
}

/** Listen for the shell's Browser events: `browser:open` (show this page in
 *  the pane, from the assistant or a login) and `browser:navigated`. */
export async function onBrowserEvent(
	name: 'browser:open' | 'browser:navigated',
	handler: (url: string) => void
): Promise<() => void> {
	if (!isTauri) return () => {};
	const { listen } = await import('@tauri-apps/api/event');
	return listen<{ url: string }>(name, (e) => handler(e.payload.url));
}

/**
 * Collector daemon status
 */
export interface CollectorStatus {
	/** The installed collector binary's release, or null from one too old to say. */
	version: string | null;
	running: boolean;
	paused: boolean;
	pendingEvents: number;
	pendingMessages: number;
	lastSync: string | null;
	hasFullDiskAccess: boolean;
	hasAccessibility: boolean;
	/**
	 * Whether the two permission flags above describe the DAEMON.
	 *
	 * macOS TCC grants are per-process, so a `status` probe run inside another
	 * process (this app, a terminal) reports that process's access, not the
	 * collector daemon's — which is how a revoked grant once showed as granted
	 * while collection was silently dead. False means the collector is too old
	 * to self-report, or hasn't recently, and the flags are a best guess.
	 */
	permissionsReportedByDaemon: boolean;
	/** When the daemon last checked, if it ever has. */
	permissionsCheckedAt: string | null;
	/**
	 * Can the daemon read Safari's history and bookmarks? Granted by Full Disk
	 * Access, but probed on its own because a daemon can read Messages and still
	 * be refused Safari. `null` when the daemon has not said: a collector too old
	 * to report it, or a Mac with no Safari data. Never read null as a denial.
	 */
	safariLibrary: boolean | null;
}

// ============================================================================
// Collector Daemon
// ============================================================================

/**
 * The outcome of one status read.
 *
 * `null` used to be the answer to three different questions — "not running
 * under Tauri", "the daemon read failed", and "there is no daemon" — and This
 * Mac, which can only act on the third, treated all three as "keep waiting".
 * A box whose `virtues-collector status` exits non-zero (the Rust command
 * returns Err for exactly that case) therefore sat on "Checking this Mac…"
 * forever. Naming the three outcomes is what lets a caller say something true
 * about each.
 */
export type CollectorProbe =
	/** Read succeeded. */
	| { kind: 'ok'; status: CollectorStatus }
	/** Not inside the desktop app — there is no daemon to ask. */
	| { kind: 'unavailable' }
	/** The daemon was asked and could not answer. */
	| { kind: 'error'; message: string };

/** `CollectorStatus` as the Rust command serializes it. */
interface RawCollectorStatus {
	version?: string | null;
	running: boolean;
	paused: boolean;
	pending_events: number;
	pending_messages: number;
	last_sync: string | null;
	has_full_disk_access: boolean;
	has_accessibility: boolean;
	permissions_reported_by_daemon?: boolean;
	permissions_checked_at?: string | null;
	safari_library?: boolean | null;
}

function fromRawCollectorStatus(status: RawCollectorStatus): CollectorStatus {
	return {
		version: status.version ?? null,
		running: status.running,
		paused: status.paused,
		pendingEvents: status.pending_events,
		pendingMessages: status.pending_messages,
		lastSync: status.last_sync,
		hasFullDiskAccess: status.has_full_disk_access,
		hasAccessibility: status.has_accessibility,
		// Absent on collector builds predating the self-report — treat as
		// "not from the daemon" rather than assuming the flags are authoritative.
		permissionsReportedByDaemon: status.permissions_reported_by_daemon ?? false,
		permissionsCheckedAt: status.permissions_checked_at ?? null,
		safariLibrary: status.safari_library ?? null
	};
}

/** The shell surface that has `recheck_collector` (src-tauri/src/lib.rs). */
export const RECHECK_COLLECTOR_SURFACE = 7;

/**
 * Ask the collector to re-check its permissions now rather than on its next
 * 5-minute tick, and return its status once it has. Call it after someone
 * comes back from System Settings.
 *
 * `null` when there is nothing to ask (a browser, a shell predating the
 * command) or the collector could not be reached; callers fall back to their
 * normal status poll. Never throws.
 */
export async function recheckCollector(): Promise<CollectorStatus | null> {
	const invoke = await getInvoke();
	if (!invoke || !(await shellSupports(RECHECK_COLLECTOR_SURFACE))) return null;
	try {
		return fromRawCollectorStatus(await invoke<RawCollectorStatus>('recheck_collector'));
	} catch (e) {
		console.error('[Tauri] Failed to re-check collector permissions:', e);
		return null;
	}
}

/**
 * Read the collector daemon's status, keeping the failure reason.
 */
export async function probeCollectorStatus(): Promise<CollectorProbe> {
	const invoke = await getInvoke();
	if (!invoke) return { kind: 'unavailable' };

	try {
		const status = await invoke<RawCollectorStatus>('get_collector_status');
		return { kind: 'ok', status: fromRawCollectorStatus(status) };
	} catch (e) {
		console.error('[Tauri] Failed to get collector status:', e);
		return { kind: 'error', message: e instanceof Error ? e.message : String(e) };
	}
}

/**
 * Get the current status of the collector daemon, or null if it can't be read.
 * For callers that only poll for a *good* answer and have nothing to say about
 * the difference between the failure modes (see `probeCollectorStatus`).
 */
export async function getCollectorStatus(): Promise<CollectorStatus | null> {
	const probe = await probeCollectorStatus();
	return probe.kind === 'ok' ? probe.status : null;
}

/** How an agent's MCP settings launch the bridge for one connected agent
 *  (`connect_agent` in main.rs). `env` is set only for a dev profile. */
export interface AgentConnection {
	name: string;
	command: string;
	args: string[];
	env: Record<string, string>;
}

/** The command surface that has `connect_agent`. */
export const CONNECT_AGENT_SURFACE = 13;

/**
 * Pair an AI agent's MCP bridge as a device of its own, with a token minted
 * for kind `agent`, and return how to launch it. Mac only.
 */
export async function connectAgent(token: string, name: string): Promise<AgentConnection> {
	const invoke = await getInvoke();
	if (!invoke) {
		throw new Error('Open this in the Virtues app on your Mac to connect an agent.');
	}
	return (await invoke('connect_agent', { token, name })) as AgentConnection;
}

/**
 * Install the collector daemon as a LaunchAgent
 * This copies the binary to ~/.virtues/bin and creates a LaunchAgent plist
 */
export async function installCollector(token: string): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) {
		throw new Error("Desktop bridge unavailable. Open this in the Virtues app, not a browser.");
	}

	try {
		await invoke('install_collector', { token });
	} catch (e) {
		// The Tauri command returns the collector's real stderr as the error
		// string (and "program not found" when the sidecar isn't bundled).
		// Surface it instead of collapsing every cause into a bare `false` —
		// "The collector failed to install" with no detail was undiagnosable.
		console.error('[Tauri] Failed to install collector:', e);
		const msg = e instanceof Error ? e.message : String(e);
		throw new Error(msg?.trim() || "The collector failed to install.");
	}
}

/** Relaunch the desktop app (after disconnecting, so it comes back up on the
 *  pairing screen). Tauri-only. */
export async function restartApp(): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) return;
	try {
		await invoke('restart_app');
	} catch (e) {
		console.error('[Tauri] restart_app failed:', e);
	}
}

/**
 * Pause data collection (daemon keeps running)
 */
export async function pauseCollector(): Promise<boolean> {
	const invoke = await getInvoke();
	if (!invoke) return false;

	try {
		await invoke('pause_collector');
		return true;
	} catch (e) {
		console.error('[Tauri] Failed to pause collector:', e);
		return false;
	}
}

/**
 * Resume data collection
 */
export async function resumeCollector(): Promise<boolean> {
	const invoke = await getInvoke();
	if (!invoke) return false;

	try {
		await invoke('resume_collector');
		return true;
	} catch (e) {
		console.error('[Tauri] Failed to resume collector:', e);
		return false;
	}
}

// ============================================================================
// System Settings
// ============================================================================

/**
 * What opening a privacy pane did: `tile` when the shell also put the drag
 * tile on System Settings, `pane` when it only opened the pane (an older
 * shell, a dev profile, or no collector installed yet), `null` on failure.
 */
export type PaneOpened = 'tile' | 'pane' | null;

async function openPrivacyPane(command: string): Promise<PaneOpened> {
	const invoke = await getInvoke();
	if (!invoke) return null;
	try {
		// Shells below PERMISSION_TILE_SURFACE return nothing here.
		return (await invoke<boolean | null>(command)) === true ? 'tile' : 'pane';
	} catch (e) {
		console.error(`[Tauri] ${command} failed:`, e);
		return null;
	}
}

/** Open System Settings on Full Disk Access. */
export function openFullDiskAccess(): Promise<PaneOpened> {
	return openPrivacyPane('open_full_disk_access');
}

/** Open System Settings on Accessibility. */
export function openAccessibilitySettings(): Promise<PaneOpened> {
	return openPrivacyPane('open_accessibility_settings');
}

/**
 * The surface where opening Full Disk Access or Accessibility also shows a
 * tile on System Settings with the collector ready to drag into the list.
 */
export const PERMISSION_TILE_SURFACE = 16;

/**
 * Close that tile. Call it once the collector reports the grant, with
 * `returnToApp` so Virtues comes back to the front. Silent on older shells.
 */
export async function closePermissionTile(returnToApp: boolean): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke || !(await shellSupports(PERMISSION_TILE_SURFACE))) return;
	try {
		await invoke('close_permission_tile', { returnToApp });
	} catch (e) {
		console.error('[Tauri] Failed to close the permission tile:', e);
	}
}

// ─────────────────────────────────────────────────────────────────────────────
// Dictation
// ─────────────────────────────────────────────────────────────────────────────

/** The surface that added `start_dictation` (lib.rs `COMMAND_SURFACE_VERSION`). */
export const DICTATION_SURFACE = 12;

/** Whether this shell can start the Mac's own dictation from a button. */
export async function canDictate(): Promise<boolean> {
	if (!isMacOS || isIOS) return false;
	return shellSupports(DICTATION_SURFACE);
}

/**
 * Start the Mac's dictation in the focused field. Focus the field first: the
 * words go wherever the system's cursor is, exactly as from the Edit menu.
 */
export async function startDictation(): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) return;
	try {
		await invoke('start_dictation');
	} catch (e) {
		console.error('[Tauri] Failed to start dictation:', e);
	}
}

// ─────────────────────────────────────────────────────────────────────────────
// Web Inspector
// ─────────────────────────────────────────────────────────────────────────────

/** The surface that added `open_inspector` (lib.rs `COMMAND_SURFACE_VERSION`). */
export const INSPECTOR_SURFACE = 25;

/** Whether this shell can open Web Inspector on its own window. */
export async function canOpenInspector(): Promise<boolean> {
	if (!isMacOS || isIOS) return false;
	return shellSupports(INSPECTOR_SURFACE);
}

/** Open Web Inspector on this window, for recording a slow page in Timelines. */
export async function openInspector(): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) return;
	try {
		await invoke('open_inspector');
	} catch (e) {
		console.error('[Tauri] Failed to open the inspector:', e);
	}
}

/** The surface that added the phone's `plugin:audio|start_dictation`. */
export const PHONE_DICTATION_SURFACE = 24;

/** Whether this phone app can dictate into the composer itself. */
export async function canDictateOnPhone(): Promise<boolean> {
	if (!isIOS) return false;
	return shellSupports(PHONE_DICTATION_SURFACE);
}

/**
 * Listen on the phone with Apple's speech recognizer, run on the phone.
 * `onWords` gets everything heard so far each time it changes, and once more
 * with `final` true when the session is over. Resolves null once listening
 * has started, or a sentence saying why it could not.
 */
export async function startPhoneDictation(
	onWords: (text: string | null, final: boolean) => void
): Promise<string | null> {
	if (!isTauri) return 'Dictation needs the Virtues app.';
	const { invoke, Channel } = await import('@tauri-apps/api/core');
	const onEvent = new Channel<{ text?: string; final?: boolean }>();
	onEvent.onmessage = (e) => onWords(e.text ?? null, e.final === true);
	try {
		await invoke('plugin:audio|start_dictation', { onEvent });
		return null;
	} catch (e) {
		return typeof e === 'string' ? e : "Dictation didn't start. Try again in a moment.";
	}
}

/** Stop the phone's dictation. The last words follow through `onWords`. */
export async function stopPhoneDictation(): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) return;
	try {
		await invoke('plugin:audio|stop_dictation');
	} catch (e) {
		console.error('[Tauri] Failed to stop phone dictation:', e);
	}
}

/** The surface that added `stop_dictation`. */
export const DICTATION_STOP_SURFACE = 22;

/** Stop the Mac's dictation. Silent on shells that cannot. */
export async function stopDictation(): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke || !(await shellSupports(DICTATION_STOP_SURFACE))) return;
	try {
		await invoke('stop_dictation');
	} catch (e) {
		console.error('[Tauri] Failed to stop dictation:', e);
	}
}

// ─────────────────────────────────────────────────────────────────────────────
// Global summon shortcut
// ─────────────────────────────────────────────────────────────────────────────

/**
 * Default chord, mirrored from `DEFAULT_SUMMON_CHORD` in main.rs so Settings can
 * show it without a round-trip. ⌘Space is Spotlight (or Raycast, on the machines
 * our users have), ⌥Space is Alfred's default, ⌥⌘Space is Spotlight's Finder
 * window — ⌘⇧Space is the one that's actually free.
 */
export const DEFAULT_SUMMON_CHORD = 'CmdOrCtrl+Shift+Space';

const SUMMON_CHORD_KEY = 'virtues-summon-chord';

/** The stored chord, or the default. Per-device: it's about this keyboard. */
export function storedSummonChord(): string {
	try {
		return localStorage.getItem(SUMMON_CHORD_KEY) || DEFAULT_SUMMON_CHORD;
	} catch {
		return DEFAULT_SUMMON_CHORD;
	}
}

/**
 * Bind the OS-global summon chord. Returns the accelerator actually in force,
 * which is not always the one asked for — a chord another app already holds is
 * rejected, and the native side falls back to the default rather than leaving
 * the app with no summon at all.
 *
 * No-op outside Tauri: a browser tab has no business claiming an OS hotkey.
 */
export async function setSummonShortcut(accelerator: string): Promise<string | null> {
	const invoke = await getInvoke();
	if (!invoke) return null;

	try {
		const bound = await invoke<string>('set_summon_shortcut', { accelerator });
		try {
			localStorage.setItem(SUMMON_CHORD_KEY, bound);
		} catch {
			/* private mode — the binding holds for this session regardless */
		}
		return bound;
	} catch (e) {
		console.error('[tauri] could not bind summon chord:', e);
		return null;
	}
}

/**
 * Run `onSummon` when the OS-global chord fires. Returns an unlisten function.
 *
 * The native side has already shown and focused the window by the time this
 * runs; what summoning *means* beyond that is the frontend's call, which is why
 * the event carries no payload.
 */
export async function onSummon(handler: () => void): Promise<() => void> {
	if (!isTauri) return () => {};
	try {
		const { listen } = await import('@tauri-apps/api/event');
		return await listen('virtues://summon', () => handler());
	} catch (e) {
		console.error('[tauri] could not listen for summon:', e);
		return () => {};
	}
}

// ─── The morning card ───────────────────────────────────────────────────────
//
// A card in the corner of the Mac's screen once a morning: yesterday's page
// and today's calendar (src-tauri/src/morning_card.rs, routes/(card)/morning-card).

/**
 * The card's size in points. The Mac keeps its window this size in the lower
 * right corner of the screen, and shows it on the first call.
 */
export async function morningCardSize(width: number, height: number): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) return;
	try {
		await invoke('morning_card_size', { width, height });
	} catch (e) {
		console.error('[tauri] could not size the morning card:', e);
	}
}

/** Put the card away until tomorrow. With `route`, the app's window opens there. */
export async function morningCardDone(route?: string): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) return;
	try {
		await invoke('morning_card_done', { route: route ?? null });
	} catch (e) {
		console.error('[tauri] could not put the morning card away:', e);
	}
}

/**
 * Run `handler` with the route the morning card asks the app's window to
 * open. The native side has shown and focused the window by then. Returns an
 * unlisten function.
 */
export async function onOpenRoute(handler: (route: string) => void): Promise<() => void> {
	if (!isTauri) return () => {};
	try {
		const { listen } = await import('@tauri-apps/api/event');
		return await listen<string>('virtues://open-route', (e) => handler(e.payload));
	} catch (e) {
		console.error('[tauri] could not listen for routes to open:', e);
		return () => {};
	}
}

// ─── The pairing door ────────────────────────────────────────────────────────
//
// Pairing is structurally LAN-only (a device can't use iroh until it's
// allowlisted, and allowlisting happens at pairing), so a phone away from home
// can't enroll against the box — however reachable that box is to this
// already-paired computer. The door lets THIS machine stand in for the box at
// its own LAN address, for the length of one Add-device window: the phone
// types this address into its pairing screen and consumes the code normally.
// See crates/virtues-reach-client/src/pair_door.rs.

/** `host:port` for the phone to type, plus the window it has. */
export interface PairDoor {
	origin: string;
	ttlSecs: number;
}

/**
 * Open the pairing door on this computer's LAN address. Desktop-only —
 * resolves null in a browser, on a phone, or when this machine isn't paired
 * and connected (a door onto an unreachable box would only fail later).
 */
export async function openPairDoor(ttlSecs?: number): Promise<PairDoor | null> {
	const invoke = await getInvoke();
	if (!invoke) return null;
	try {
		return await invoke<PairDoor>('plugin:reach|pair_door_open', { ttlSecs });
	} catch (e) {
		// Expected on a phone and in a browser; the caller falls back to the
		// LAN-only QR rather than showing an error for a path that never applied.
		console.warn('[Tauri] pair_door_open unavailable:', e);
		return null;
	}
}

/** Close the pairing door. Safe to call when none is open. */
export async function closePairDoor(): Promise<void> {
	const invoke = await getInvoke();
	if (!invoke) return;
	try {
		await invoke('plugin:reach|pair_door_close');
	} catch (e) {
		console.warn('[Tauri] pair_door_close failed:', e);
	}
}

/** The handoff QR a phone scans, plus the EndpointId it enrols. */
export interface PairHandoff {
	qrSvg: string;
	nodeId: string;
	/** The device row the box created. Poll this for a `last_seen_at` — it is
	 *  the only honest "it worked" signal, because the handoff enrols directly
	 *  and never consumes the pair token the sheet otherwise waits on. */
	deviceId: string;
}

/**
 * Mint an identity for a phone and enrol it with the box, returning the QR
 * that hands it over.
 *
 * Works where the pairing door cannot: the door needs the phone to open a
 * socket to this machine, which coworking wifi routinely forbids. This needs
 * no network between them at all. Desktop-only; null in a browser or on a
 * phone. The returned QR carries a private key — display it, never persist or
 * transmit it. See crates/virtues-reach-client/src/handoff.rs.
 */
export type HandoffOutcome =
	/** The QR is ready. */
	| { kind: 'ok'; handoff: PairHandoff }
	/** No native shell at all — a plain browser or the phone. Show nothing. */
	| { kind: 'no-shell' }
	/** The shell is here but has no such command: an app predating the handoff. */
	| { kind: 'too-old' }
	/** Our code ran and said why it couldn't. Show the reason verbatim. */
	| { kind: 'failed'; error: string };

/**
 * Does this error read as "the command never reached our code"?
 *
 * Tauri refuses a command the app doesn't have, or that its ACL doesn't
 * allow, before any of our Rust runs, and its message names the command
 * ("… pair_handoff_create not allowed …", "command … not found"). Our own
 * errors never name it, so a connection error that happens to say "not found"
 * is not read as an old app.
 */
function readsAsMissingCommand(message: string, command: string): boolean {
	const m = message.toLowerCase();
	return m.includes(command) && (m.includes('not allowed') || m.includes('not found'));
}

/**
 * Mint an identity for a phone and enrol it with the box, returning the QR
 * that hands it over.
 *
 * Works where the pairing door cannot: the door needs the phone to open a
 * socket to this machine, which coworking wifi routinely forbids. This needs
 * no network between them at all. Desktop-only. The returned QR carries a
 * private key — display it, never persist or transmit it. See
 * crates/virtues-reach-client/src/handoff.rs.
 *
 * Returns an OUTCOME rather than `PairHandoff | null`, because the null was a
 * lie by omission. `mac-v1.0.25` shipped 2h before the handoff landed, so every
 * released Mac app refuses this command — and this function used to swallow
 * that into a `console.warn` and return null, leaving the sheet to render one
 * fewer option. Indistinguishable from a deliberate design, on the machines
 * that needed it most: someone on a coworking network got only the LAN QR,
 * which is exactly the case the handoff exists to solve. An unavailable
 * capability must say it is unavailable.
 */
export async function createPairHandoff(label?: string): Promise<HandoffOutcome> {
	const invoke = await getInvoke();
	if (!invoke) return { kind: 'no-shell' };
	try {
		return { kind: 'ok', handoff: await invoke<PairHandoff>('plugin:reach|pair_handoff_create', { label }) };
	} catch (e) {
		const error = e instanceof Error ? e.message : String(e);
		console.warn('[Tauri] pair_handoff_create failed:', e);
		return readsAsMissingCommand(error, 'pair_handoff_create') ? { kind: 'too-old' } : { kind: 'failed', error };
	}
}
