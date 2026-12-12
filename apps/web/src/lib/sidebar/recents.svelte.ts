/**
 * The sidebar's Recent: chats, pages, projects and skills, newest first,
 * as one list. Tasks are not in it: they have their own page, and a list of
 * to-dos would push the things you were reading out of Recent.
 *
 * A thing is as recent as the later of two moments: when it last changed
 * (a chat's last message, a page's or project's last edit) and
 * when you last opened it (the visits log). A skill has no edit time of
 * its own that is yours, so only opening it counts.
 *
 * In the sidebar, chats filed in a project and active projects are left out:
 * the Projects section shows them, and the same row twice costs two of
 * Recent's ten places. The chats of the main item's project stay in, since
 * Recents sorts for that project (`sidebar/earlier`). Ended projects are
 * left out because they are put away.
 */
import { chatSessions, type ChatSession } from '$lib/stores/chatSessions.svelte';
import { pagesStore } from '$lib/stores/pages.svelte';
import { projectStore } from '$lib/stores/project.svelte';
import { pinsStore } from '$lib/stores/pins.svelte';
import { skillsStore } from '$lib/stores/skills.svelte';
import { visits } from '$lib/stores/visits.svelte';
import { isUntitled, untitled } from '$lib/refs/identity.svelte';
import { type Skill, type PageSummary, type ProjectSummary } from '$lib/api/client';
import { pageOf } from '$lib/skills/kind';
import { webPages, type WebPage } from '$lib/stores/webPages.svelte';
import { siteOf } from '$lib/utils/webAddress';

export type RecentKind = 'chat' | 'page' | 'project' | 'skill' | 'web';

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
	| (RecentBase & { kind: 'project'; project: ProjectSummary })
	| (RecentBase & { kind: 'skill'; skill: Skill })
	| (RecentBase & { kind: 'web'; web: WebPage });

/** The noun for each kind, for the filter and the row's tooltip. */
export const RECENT_KIND_LABEL: Record<RecentKind, string> = {
	chat: 'Chat',
	page: 'Page',
	project: 'Project',
	skill: 'Site',
	web: 'Web page',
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
	webPages.start();
	if (!skillsStore.loaded) void skillsStore.load();
}

/**
 * Every recent thing, newest first. Not capped. The sidebar's Recent
 * (`sidebar`) lists chats that are in no project or in `project`, and pages.
 * It leaves out projects, which have their own section, and anything
 * pinned, which shows under Pinned. Search and the menus want them all.
 */
export function recentRows({ sidebar = false, project = null }: { sidebar?: boolean; project?: string | null } = {}): RecentRow[] {
	const rows: RecentRow[] = [];

	for (const session of chatSessions.sessions) {
		if (sidebar && session.project_id && session.project_id !== project) continue;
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
		if (sidebar || project.archived_at) continue;
		rows.push({
			kind: 'project',
			url: `/project/${project.id}`,
			...named(project.name, 'project'),
			ts: Math.max(stamp(project.updated_at), visits.lastVisit('project', project.id)),
			project,
		});
	}

	// Your sites. A skill's page and a task's options are tools,
	// not places you go back to, and the filter that holds these is Sites.
	for (const skill of skillsStore.sites) {
		if (sidebar) continue;
		const ts = visits.lastVisit('skill', skill.id);
		if (!ts) continue;
		rows.push({
			kind: 'skill',
			url: pageOf(skill),
			...named(skill.name, 'skill'),
			ts,
			skill,
		});
	}

	// Web pages open in the Mac app (stores/webPages), as recent as when
	// they were last on screen.
	for (const web of webPages.list) {
		rows.push({
			kind: 'web',
			url: webPages.route(web.id),
			title: web.title || (web.url ? siteOf(web.url) : 'New web page'),
			untitled: false,
			ts: web.seenAt,
			web,
		});
	}

	return rows
		.filter((r) => r.ts > 0 && !(sidebar && pinsStore.isPinned(r.url)))
		.sort((a, b) => b.ts - a.ts);
}
