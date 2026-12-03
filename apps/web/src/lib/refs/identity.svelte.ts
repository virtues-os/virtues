/**
 * A thing's name, icon and color have one owner: the thing. Anything that
 * points at it — a tab, a ref pill, the window title — holds its URL and
 * reads the rest here.
 *
 * Reads overlay the stores that already hold these things (chats, pages,
 * projects) on the box's resolution (`POST /api/refs/resolve`, batched and
 * cached per session), so a rename made in this session shows everywhere at
 * once, and a thing the stores do not hold (an old chat, a person) still has
 * its own name rather than whatever the pointer last saw.
 *
 * Writes go to the thing. Renaming or re-iconing from a tab renames or
 * re-icons the chat, page or project itself. What has no record behind it (an
 * external URL, an app screen) has nothing to write to.
 */

import { SvelteMap } from 'svelte/reactivity';
import { toast } from 'svelte-sonner';
import { resolveRefs, updateChat, updatePage, type RefIdentity } from '$lib/api/client';
import { chatSessions } from '$lib/stores/chatSessions.svelte';
import { pagesStore } from '$lib/stores/pages.svelte';
import { projectStore } from '$lib/stores/project.svelte';
import { windowShellStore } from '$lib/stores/window-shell.svelte';
import { parseRef } from '$lib/utils/refRoutes';
import { projectIcon } from '$lib/projects/icon.svelte';
import { renameBrowsing, renameConversation } from '$lib/conversations/api';

export interface Identity {
	kind: string;
	title: string;
	icon: string | null;
	color: string | null;
}

/**
 * The kinds whose name lives on their own record and can be renamed in place.
 * A chat, page or project also has its own icon and color; a conversation
 * only has a name.
 */
export type OwnedKind = 'chat' | 'page' | 'project' | 'conversation' | 'browsing';

const OWNED_KINDS: readonly OwnedKind[] = ['chat', 'page', 'project', 'conversation', 'browsing'];

export function ownedRef(url: string): { kind: OwnedKind; id: string } | null {
	const ref = parseRef(url);
	if (!ref) return null;
	if (OWNED_KINDS.includes(ref.kind as OwnedKind)) {
		return { kind: ref.kind as OwnedKind, id: ref.id };
	}
	return null;
}

/** The fallback name per kind, defined once. */
export function untitled(kind: string): string {
	if (kind === 'chat') return 'New chat';
	if (kind === 'page') return 'Untitled page';
	if (kind === 'project') return 'Untitled project';
	if (kind === 'conversation') return 'Conversation';
	if (kind === 'browsing') return 'Browsing';
	return 'Untitled';
}

/**
 * True when a title is a stand-in rather than a name: empty, the plain
 * "Untitled" a new page is saved with (the box refuses an empty title), or
 * this kind's own stand-in. Shown muted, so an unnamed thing looks unnamed.
 */
export function isUntitled(title: string | null | undefined, kind = ''): boolean {
	const t = title?.trim() ?? '';
	return t === '' || t === 'Untitled' || t === untitled(kind);
}

/** A chat, page or project as this client's stores hold it right now. */
function storeIdentity(url: string): Identity | null {
	const owned = ownedRef(url);
	if (owned?.kind === 'chat') {
		const s = chatSessions.sessions.find((c) => c.conversation_id === owned.id);
		if (s) return { kind: 'chat', title: s.title?.trim() || untitled('chat'), icon: s.icon, color: s.icon_color ?? null };
	} else if (owned?.kind === 'page') {
		const p = pagesStore.pages.find((x) => x.id === owned.id);
		if (p) return { kind: 'page', title: p.title?.trim() || untitled('page'), icon: p.icon, color: p.icon_color };
	} else if (owned?.kind === 'project') {
		const p = projectStore.projects.find((x) => x.id === owned.id);
		if (p) return { kind: 'project', title: p.name?.trim() || untitled('project'), icon: projectIcon(p), color: p.accent_color ?? null };
	}
	return null;
}

// ── the box's answer, for what the stores do not hold ──────────────────────

/**
 * Kinds whose name the box holds as a record's own field, including any
 * `/record/<record_type>/<id>` row with a title column. A day or a year is
 * named by its date, and a view titles it better ("Wednesday, 30 September")
 * than its id would; an app screen has no record at all.
 */
const NAMED = new Set(['chat', 'page', 'project', 'conversation', 'browsing', 'person', 'place', 'org', 'object', 'file', 'record']);

/** Resolved identities by url, filled in batches as surfaces ask. */
const resolved = new SvelteMap<string, RefIdentity>();
/** Asked for and not yet answered. Plain, not reactive: it is bookkeeping. */
const pending = new Set<string>();
const queued = new Set<string>();
let flushScheduled = false;

/**
 * Ask the box about `url`, once per session. Deferred to a microtask, never
 * written during the read that asked: identityOf runs inside templates and
 * deriveds, where writing state is an error.
 */
function request(url: string) {
	if (resolved.has(url) || pending.has(url) || queued.has(url)) return;
	queued.add(url);
	if (flushScheduled) return;
	flushScheduled = true;
	queueMicrotask(async () => {
		flushScheduled = false;
		const urls = [...queued];
		queued.clear();
		for (const u of urls) pending.add(u);
		try {
			const { refs } = await resolveRefs(urls);
			for (const r of refs) resolved.set(r.url, r);
		} catch {
			// A name the box could not give: the pointer's own copy stands in,
			// and the next session asks again.
		} finally {
			for (const u of urls) pending.delete(u);
		}
	});
}

/**
 * What `url` is called and wears now. The live store row when this client
 * holds one; then the box's resolution; then `known`, the best the caller
 * has (a tab's last-known label). A chat, page or project wears only its own
 * icon and color, so its tab, its row and its heading show one icon. Anything
 * else falls back to `known` when it has none of its own.
 *
 * `ask: false` skips the box, for a caller that needs only what this client
 * already holds.
 */
export function identityOf(
	url: string,
	known: { kind?: string | null; title?: string | null; icon?: string | null; color?: string | null } = {},
	{ ask = true }: { ask?: boolean } = {},
): Identity {
	// A view of a thing (`/chat/<id>?view=context`, the chat's About page) is
	// not the thing: it keeps the name it was opened with, so it does not take
	// the chat's title and read as a second copy of the chat.
	if (url.includes('?view=') && known.title?.trim()) {
		return { kind: known.kind ?? parseRef(url)?.kind ?? 'route', title: known.title.trim(), icon: known.icon ?? null, color: known.color ?? null };
	}
	const live = storeIdentity(url);
	if (live) return live;
	const named = NAMED.has(parseRef(url)?.kind ?? '');
	const answer = named ? resolved.get(url) : undefined;
	if (answer && answer.state !== 'unknown' && answer.state !== 'gone') {
		const own = ownedRef(url) !== null;
		return {
			kind: answer.kind,
			title: answer.title,
			icon: answer.icon ?? (own ? null : known.icon ?? null),
			color: answer.color ?? (own ? null : known.color ?? null),
		};
	}
	if (ask && named && !answer) request(url);
	const kind = known.kind ?? parseRef(url)?.kind ?? 'route';
	return {
		kind,
		title: known.title?.trim() || (ownedRef(url) ? untitled(kind) : url),
		icon: known.icon ?? null,
		color: known.color ?? null,
	};
}

/** Every open tab on the route takes the new name, in every pane. */
export function relabelTabs(route: string, label: string) {
	for (const pane of windowShellStore.panes) {
		for (const tab of pane.tabs) {
			if (tab.route === route) windowShellStore.updateTab(tab.id, { label });
		}
	}
}

/**
 * Rename what `url` points at. Stores and tabs take the name first, so every
 * surface moves together. A failed write puts the server's name back and
 * says so in a toast, so a caller (the sidebar, a tab, the page bar) has
 * nothing to handle. Resolves to whether your server saved the name.
 */
export async function renameRef(url: string, title: string): Promise<boolean> {
	const original = identityOf(url, {}, { ask: false }).title;
	const owned = ownedRef(url);
	resolved.delete(url);
	relabelTabs(url, title);
	try {
		if (owned?.kind === 'chat') {
			chatSessions.applyTitle(owned.id, title);
			await updateChat(owned.id, { title });
		} else if (owned?.kind === 'page') {
			pagesStore.updatePageLocally(owned.id, { title });
			await updatePage(owned.id, { title });
		} else if (owned?.kind === 'project') {
			await projectStore.update(owned.id, { name: title });
		} else if (owned?.kind === 'conversation') {
			await renameConversation(owned.id, title.trim() || null);
		} else if (owned?.kind === 'browsing') {
			await renameBrowsing(owned.id, title.trim() || null);
		}
		return true;
	} catch (e) {
		console.error('[renameRef] rename failed:', e);
		toast.error(`Your server couldn't rename "${original}"`, { description: 'It keeps its old name. Try again' });
		return false;
	} finally {
		// A surface that read the name while the write was in flight asked the
		// box and got the old one back. Drop it, so the next read asks again.
		resolved.delete(url);
		if (owned?.kind === 'chat') await chatSessions.refresh();
		if (owned?.kind === 'page') await pagesStore.loadPages();
	}
}

/** Change the icon, or the icon's color, of what `url` points at. */
export async function setRefLook(
	url: string,
	look: { icon?: string | null; color?: string | null },
): Promise<void> {
	const owned = ownedRef(url);
	resolved.delete(url);
	if (owned?.kind === 'chat') {
		if ('icon' in look) chatSessions.updateSessionIcon(owned.id, look.icon ?? null);
		if ('color' in look) chatSessions.updateSessionIconColor(owned.id, look.color ?? null);
		await updateChat(owned.id, {
			...('icon' in look ? { icon: look.icon ?? null } : {}),
			...('color' in look ? { icon_color: look.color ?? null } : {}),
		});
	} else if (owned?.kind === 'page') {
		pagesStore.updatePageLocally(owned.id, {
			...('icon' in look ? { icon: look.icon ?? null } : {}),
			...('color' in look ? { icon_color: look.color ?? null } : {}),
		});
		await pagesStore.savePage(owned.id, {
			...('icon' in look ? { icon: look.icon ?? null } : {}),
			...('color' in look ? { icon_color: look.color ?? null } : {}),
		});
	} else if (owned?.kind === 'project') {
		await projectStore.update(owned.id, {
			...('icon' in look ? { icon: look.icon ?? null } : {}),
			...('color' in look ? { accent_color: look.color ?? null } : {}),
		});
	}
}
