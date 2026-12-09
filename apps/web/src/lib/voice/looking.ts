/**
 * The "Looking at:" line: what you have open in the app while you talk, so
 * "this task" or "this page" means something to the voice model. The server's
 * instructions explain the line (`api/voice.rs`); this file only writes it.
 */

import type { LookingAt } from './session';

/** The word for one thing of each kind, where the route's own label is not it. */
const KIND: Partial<Record<string, string>> = {
	org: 'organization',
	object: 'thing',
	insight: 'note',
	conversation: 'message conversation',
	asset: 'file',
	skill: 'skill',
};

export interface OpenTab {
	/** The route's kind, from `parseRoute`. */
	type: string;
	/** The route's own id, when it opens one thing rather than a list. */
	entityId?: string;
	/** The route's generic label, such as "Page" or "Inbox". */
	label: string;
	/** The tab's title: the thing's name. */
	title: string;
	/** Whether this tab is the chat the session is talking in. */
	sessionChat: boolean;
}

/** The line and page for the tab you are looking at. */
export function lookingAt(tab: OpenTab | null): LookingAt {
	if (!tab) return { line: null, page: null };
	if (tab.sessionChat) return { line: 'Looking at: the chat', page: null };
	const title = tab.title.replace(/\s+/g, ' ').trim().slice(0, 120);
	if (!tab.entityId) return { line: `Looking at: ${title || tab.label}`, page: null };
	const kind = KIND[tab.type] ?? tab.label.toLowerCase();
	const line = title ? `Looking at: ${kind} "${title.replace(/"/g, "'")}"` : `Looking at: a ${kind}`;
	const page = tab.type === 'page' ? { page_id: tab.entityId, ...(title ? { page_title: title } : {}) } : null;
	return { line, page };
}
