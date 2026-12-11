/**
 * The Feedback dialog: one for the whole app, opened from the sidebar's last
 * row. It sends a note to the Virtues team through your server
 * (`POST /api/feedback`), with only what you put in it.
 */
import { ApiError, apiGet, apiSend } from '$lib/api/client';
import { BUILD, buildLabel } from '$lib/build';
import { crumbsForRoute } from '$lib/tabs/crumbs';
import { windowShellStore } from '$lib/stores/window-shell.svelte';

export const FEEDBACK_KINDS = [
	{ value: 'broke', label: 'Something broke' },
	{ value: 'stuck', label: 'I am stuck' },
	{ value: 'idea', label: 'An idea' },
	{ value: 'other', label: 'Something else' },
] as const;
export type FeedbackKind = (typeof FEEDBACK_KINDS)[number]['value'];

/** The largest picture a note carries. The server refuses a larger one. */
export const MAX_PICTURE_BYTES = 5 * 1024 * 1024;
export const PICTURE_TYPES = ['image/png', 'image/jpeg', 'image/webp'];

export interface FeedbackNote {
	kind: FeedbackKind;
	note: string;
	/** Where the team may reply. Empty asks for no reply. */
	email: string;
	picture: File | null;
	includeLog: boolean;
}

/**
 * The kind of page the active tab shows ("Inbox", "Settings"), never its
 * title: a chat's or a page's name is yours and is not sent.
 */
export function currentPageName(): string | null {
	const tab = windowShellStore.focusedTab;
	if (!tab) return null;
	// A chat has no crumb of its own: its only name is its title.
	if (tab.route === '/chat' || tab.route.startsWith('/chat/')) return 'Chat';
	return crumbsForRoute(tab.route, '').crumbs[0]?.label || null;
}

/** What goes with every note, for the dialog's "Always sent" line. */
export function alwaysSent(): { version: string; page: string | null } {
	return { version: buildLabel(BUILD), page: currentPageName() };
}

async function toBase64(file: File): Promise<string> {
	const bytes = new Uint8Array(await file.arrayBuffer());
	let binary = '';
	// In chunks: one call with every byte overflows the argument limit.
	for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
	return btoa(binary);
}

/** The lines of your server's log a note would carry: its errors, nothing else. */
export async function feedbackLog(): Promise<string> {
	return (await apiGet<{ log: string }>('/feedback/log')).log;
}

/** A server from before feedback existed answers 404; the app can be newer than it. */
const OLD_SERVER = 'Your server is older than this app and cannot send feedback yet. Update your server, then send again.';

export async function sendFeedback(note: FeedbackNote): Promise<void> {
	const { version, page } = alwaysSent();
	const body = {
		kind: note.kind,
		note: note.note,
		email: note.email.trim() || null,
		picture: note.picture ? { mime: note.picture.type, base64: await toBase64(note.picture) } : null,
		include_log: note.includeLog,
		app_version: version,
		page,
		user_agent: navigator.userAgent,
	};
	try {
		await apiSend('POST', '/feedback', body);
	} catch (e) {
		if (e instanceof ApiError && e.status === 404) throw new Error(OLD_SERVER);
		throw e;
	}
}

class FeedbackStore {
	isOpen = $state(false);

	open() {
		this.isOpen = true;
	}

	close() {
		this.isOpen = false;
	}
}

export const feedbackDialog = new FeedbackStore();
