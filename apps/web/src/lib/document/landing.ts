/**
 * A mention just picked from the `@` menu lands in the page with a short
 * motion (MentionNode): the token's tint fades into the mention. The page
 * marks the route it is about to insert, and the mention drawn for that
 * route in the next moment takes the mark. A mention drawn any other way
 * (a page opening, a remote edit, undo) finds no mark and stays still.
 */

/** How long a mark waits for its mention to be drawn. */
const WINDOW_MS = 1000;

let pending: { url: string; at: number } | null = null;

export function markLanding(url: string): void {
	pending = { url, at: Date.now() };
}

/** Whether the mention for `url` being drawn now is the one just picked. Takes the mark. */
export function takeLanding(url: string): boolean {
	if (!pending || pending.url !== url || Date.now() - pending.at > WINDOW_MS) return false;
	pending = null;
	return true;
}
