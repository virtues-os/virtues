/**
 * Signing a source in from the server's own browser.
 *
 * A source that signs in on its website (`login` in the catalog: Instagram)
 * can be signed in from the browser on the server, which the owner uses
 * through the Browser tab's live view. The app opens the login page there,
 * asks `browserSignInState` until `signed_in`, then calls `browserSignIn`,
 * and the server keeps the browser's cookies as the credential. The cookies
 * never come to the app. Server side: `api::source_auth`, the
 * `/api/connect/:source_id/browser` routes.
 */
import { request } from './client';

export interface BrowserSignInState {
	/** The server can show its browser, so the owner can sign in there. */
	available: boolean;
	/** Every cookie that means "logged in" is set in that browser. */
	signed_in: boolean;
}

export function browserSignInState(sourceId: string): Promise<BrowserSignInState> {
	return request(`/connect/${encodeURIComponent(sourceId)}/browser`);
}

/** Keep the browser's sign-in as a credential, or as `credentialId`'s new
 *  secrets when signing in again. */
export function browserSignIn(sourceId: string, credentialId?: string): Promise<{ credential_id: string }> {
	return request(`/connect/${encodeURIComponent(sourceId)}/browser`, {
		method: 'POST',
		headers: { 'Content-Type': 'application/json' },
		body: JSON.stringify({ credential_id: credentialId })
	});
}
