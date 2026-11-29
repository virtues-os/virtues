/**
 * The sidebar's Recent: chats, pages, projects and applets, newest first,
 * as one list. Tasks are not in it: they have their own page, and a list of
 * to-dos would push the things you were reading out of Recent.
 *
 * A thing is as recent as the later of two moments: when it last changed
 * (a chat's last message, a page's or project's last edit) and
 * when you last opened it (the visits log). An applet has no edit time of
 * its own that is yours, so only opening it counts.
 *
 * In the sidebar, chats filed in a thread and active threads are left out:
 * the Threads section shows them, and the same row twice costs two of
 * Recent's ten places. Ended threads are left out because they are put away.
 */
import { chatSessions, type ChatSession } from '$lib/stores/chatSessions.svelte';
import { pagesStore } from '$lib/stores/pages.svelte';
import { projectStore } from '$lib/stores/project.svelte';
import { appletsStore } from '$lib/stores/applets.svelte';
import { visits } from '$lib/stores/visits.svelte';
import { isUntitled, untitled } from '$lib/refs/identity.svelte';
import { type Applet, type PageSummary, type ProjectSummary } from '$lib/api/client';
import { homeOf } from '$lib/applets/kind';

export type RecentKind = 'chat' | 'page' | 'thread' | 'applet';

interface RecentBase {
	/** The thing's route, which is also its key. */
	url: string;
	title: string;
	/** The title is a stand-in ("Untitled"), drawn muted. */
	untitled: boolean;
	ts: number;
}

export type RecentRow =
	| (RecentBase & { kind: 'chat'; session: ChatSession })
	| (RecentBase & { kind: 'page'; page: PageSummary })
	| (RecentBase & { kind: 'thread'; project: ProjectSummary })
	| (RecentBase & { kind: 'applet'; applet: Applet });

/** The noun for each kind, for the filter and the row's tooltip. */
export const RECENT_KIND_LABEL: Record<RecentKind, string> = {
	chat: 'Chat',
	page: 'Page',
	thread: 'Thread',
	applet: 'Site',
};

function stamp(iso: string | null | undefined): number {
	if (!iso) return 0;
	const t = Date.parse(iso);
	return Number.isNaN(t) ? 0 : t;
}

function named(title: string | null | undefined, kind: RecentKind) {
	const t = title?.trim() ?? '';
	return { title: t || untitled(kind), untitled: isUntitled(t, kind) };
}

let loading = false;

/** Load what Recent reads that no other mounted view loads for it. Once. */
export function loadRecentSources() {
	if (loading) return;
	loading = true;
	void visits.loadRecent();
	if (!appletsStore.loaded) void appletsStore.load();
}

/**
 * Every recent thing, newest first. Not capped. The sidebar's Recent
 * (`sidebar`) lists only chats that are in no thread: the Threads section
 * above holds the rest, and Pages has its own door. Search and the menus
 * want them all.
 */
export function recentRows({ sidebar = false }: { sidebar?: boolean } = {}): RecentRow[] {
	const rows: RecentRow[] = [];

	for (const session of chatSessions.sessions) {
		if (sidebar && session.thread_id) continue;
		const id = session.conversation_id;
		rows.push({
			kind: 'chat',
			url: `/chat/${id}`,
			...named(session.title, 'chat'),
			// The last message, not the row's last touch: filing or renaming an
			// old chat must not move it to the top.
			ts: Math.max(stamp(session.last_message_at || session.last_updated), visits.lastVisit('chat', id)),
			session,
		});
	}

	if (sidebar) return rows.filter((r) => r.ts > 0).sort((a, b) => b.ts - a.ts);

	for (const page of pagesStore.pages) {
		rows.push({
			kind: 'page',
			url: `/page/${page.id}`,
			...named(page.title, 'page'),
			ts: Math.max(stamp(page.updated_at), visits.lastVisit('page', page.id)),
			page,
		});
	}

	for (const project of projectStore.projects) {
		if (project.archived_at) continue;
		rows.push({
			kind: 'thread',
			url: `/thread/${project.id}`,
			...named(project.name, 'thread'),
			ts: Math.max(stamp(project.updated_at), visits.lastVisit('thread', project.id)),
			project,
		});
	}

	// Your sites. A skill's page and a repeating task's options are tools,
	// not places you go back to, and the filter that holds these is Sites.
	for (const applet of appletsStore.sites) {
		const ts = visits.lastVisit('applet', applet.id);
		if (!ts) continue;
		rows.push({
			kind: 'applet',
			url: homeOf(applet),
			...named(applet.name, 'applet'),
			ts,
			applet,
		});
	}

	return rows.filter((r) => r.ts > 0).sort((a, b) => b.ts - a.ts);
}
