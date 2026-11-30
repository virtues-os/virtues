/**
 * connectDispatch — the single place that maps a catalog source to the right
 * connect flow, so the onboarding "Connect your world" view and the Sources
 * room can't drift. Returns a descriptor the caller turns into modal state;
 * the OAuth case performs the redirect itself and returns `{ kind: 'oauth' }`.
 */
import { oauthStart, type SourceCatalogItem } from '$lib/api/client';
import { getBackendOrigin } from '$lib/config/backend';
import { canSignInSheet, openSignIn, SIGN_IN_CLOSED } from '$lib/tauri/bridge';
import { isTauri } from '$lib/utils/platform';
import { isImportSource } from '$lib/imports';

export type ConnectIntent =
	| { kind: 'pair'; deviceType: 'ios' | 'mac'; displayName: string }
	| { kind: 'import'; sourceId: string }
	| { kind: 'api_key'; source: SourceCatalogItem }
	// `external` = the OAuth dance was handed off to the *system browser*
	// (Tauri); the SPA stays mounted and should refresh on return. `false` =
	// full-page redirect (browser tab), so the caller is navigating away.
	| { kind: 'oauth'; external: boolean }
	| { kind: 'error'; message: string };

/** `next`: where a browser connect lands afterwards. `credentialId`:
 *  reconnecting that credential, which the box repairs in place. */
/** Sources signed in with an app the person makes at the vendor themselves
 *  (`own_app` on the server). Spotify also imports, so its catalog entry is
 *  the import's and the own-app window is opened by name. */
export const OWN_APP_SOURCES = new Set(['spotify']);

export interface ConnectOptions {
	next?: string;
	credentialId?: string;
	/** The Client ID of an app the person made at the vendor, for a source
	 *  signed in that way (Spotify's recent plays). */
	clientId?: string;
}

/**
 * Start a via_proxy OAuth connect. Returns whether the flow was handed to the
 * system browser (Tauri) rather than a full-page redirect (browser tab).
 *
 * Two shells, two behaviours:
 *  - **Browser / box-served desktop:** same-origin. Navigate the tab to the
 *    proxy; the callback returns to `<origin>/oauth/callback` on the box.
 *  - **Tauri (mobile/Mac):** the SPA lives at a `tauri://` origin and the box
 *    is reachable only at its loopback HTTP port. So (a) the callback must
 *    return to the box's *real* origin — `getBackendOrigin()`, e.g.
 *    `http://127.0.0.1:7117` — not `tauri://localhost`, and (b) we must NOT
 *    call `window.location.assign` (that unmounts the whole app — the bug this
 *    fixes). Open the system browser instead and leave the SPA mounted.
 */
export async function startOAuth(
	sourceId: string,
	opts?: ConnectOptions,
): Promise<{ external: boolean }> {
	const origin = getBackendOrigin() || window.location.origin;
	// Tauri hands OAuth to the system browser, so the callback's usual 302 into
	// `/sources` would strand the user on a second copy of the app in a browser
	// tab. `shell=native` tells the box to render a terminal "return to Virtues"
	// page instead; the query param round-trips through the proxy untouched.
	//
	// `next` rides the same way: the browser leg's 302 goes there instead of
	// the hardcoded `/sources`, so a connect started from onboarding lands back
	// on the onboarding screen it left (2026-08-21 — the redirect used to dump
	// the person into the app mid-flow). Local paths only; the box validates.
	//
	// `sheet=1` when the sign-in opens in the iOS sign-in sheet: the box then
	// closes the sheet instead of showing the page. A box that predates it
	// shows the native page, and the owner closes the sheet.
	const sheet = isTauri && (await canSignInSheet());
	const returnUrl = isTauri
		? `${origin}/oauth/callback?shell=native${sheet ? '&sheet=1' : ''}`
		: opts?.next
			? `${origin}/oauth/callback?next=${encodeURIComponent(opts.next)}`
			: `${origin}/oauth/callback`;
	// A reconnect sends `credential_id`. A released box ignores that name and
	// adds a new row, as it always has. It acts on `existing_credential_id`
	// and then fails the callback with a 409, so the app never sends that one.
	// TODO(2026-10-27): migrate oauthStart's opts type in client.ts to
	// `credential_id`. Until then `body` is a variable, which TypeScript checks
	// without the excess-property rule.
	const body = { return_url: returnUrl, credential_id: opts?.credentialId, client_id: opts?.clientId };
	const { redirect_url } = await oauthStart(sourceId, body);
	if (isTauri) {
		await openSignIn(redirect_url);
		return { external: true };
	}
	window.location.assign(redirect_url);
	return { external: false };
}

/**
 * After a sign-in handed to the system browser or the sign-in sheet, the box
 * finalizes the credential while the person is still there. Re-fetch when
 * they come back: one-shot, on the next window focus (the browser) or when
 * the sheet closes, whichever comes first.
 */
export function reloadOnReturn(reload: () => void): void {
	if (typeof window === 'undefined') return;
	const handler = () => {
		window.removeEventListener('focus', handler);
		window.removeEventListener(SIGN_IN_CLOSED, handler);
		void reload();
	};
	window.addEventListener('focus', handler);
	window.addEventListener(SIGN_IN_CLOSED, handler);
}

/**
 * Whether Setup leaves this source for later. A source signed in by logging
 * in to its site (`login` in the catalog: X, Instagram) logs in through the
 * Browser pane on the Mac, which only the app's tab layout can show, so in
 * Setup the login would wait out of sight. A browser tab gets the
 * paste-cookies form instead, which is no step for Setup either. Sources
 * offers the login.
 */
export function connectsLaterInSetup(source: SourceCatalogItem): boolean {
	return !!source.login;
}

export async function connectIntent(
	source: SourceCatalogItem,
	opts?: ConnectOptions,
): Promise<ConnectIntent> {
	// One narrative for every device app: get the app, then enter the code. The
	// Mac briefly had its own flow because pairing the Mac app pairs a *viewer*
	// and the collector is a separate daemon — but that split is ours to solve,
	// not something a user should have to hold in their head. The modal states
	// the one extra Mac step plainly instead; making it disappear entirely means
	// the Mac app installing its collector on pair, which is the real fix.
	if (source.auth_kind === 'self_issued_bearer') {
		return {
			kind: 'pair',
			deviceType: source.id === 'mac' ? 'mac' : 'ios',
			displayName: source.name
		};
	}

	// One-time import sources open the upload card, not the api-key form.
	// (They are declared as api_key with no fields in the catalog, so test the
	// id first.)
	if (isImportSource(source.id)) {
		return { kind: 'import', sourceId: source.id };
	}

	if (source.auth_kind === 'via_proxy') {
		try {
			const { external } = await startOAuth(source.id, opts);
			return { kind: 'oauth', external };
		} catch (e) {
			return { kind: 'error', message: e instanceof Error ? e.message : String(e) };
		}
	}

	if (source.auth_kind === 'api_key') {
		return { kind: 'api_key', source };
	}

	return { kind: 'error', message: `Unknown auth_kind for "${source.name}": ${source.auth_kind}` };
}
