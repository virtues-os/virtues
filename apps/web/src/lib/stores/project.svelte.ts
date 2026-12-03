/**
 * Project Store
 *
 * A project is the "room" a chat lives in: something unresolved the person is
 * working toward, which ends archived. It gathers entities, chats,
 * and pages as URL-native members and carries an accent tint and a brief.
 *
 * This store owns Project CRUD, the membership list, and the chat↔Project binding.
 * Tab/window/URL concerns live in `window-shell.svelte.ts`, not here.
 */

import { sameData } from '$lib/utils/sameData';
import { toast } from 'svelte-sonner';
import {
	listProjects,
	getProject,
	createProject,
	updateProject,
	deleteProject,
	archiveProject,
	unarchiveProject,
	markProjectSeen,
	addProjectItem,
	removeProjectItem,
	reorderProjectItems,
	reorderProjects,
	setProjectItemRole,
	type ProjectItemRole,
	type Project,
	type ProjectSummary,
	type ProjectDetail
} from '$lib/api/client';
import { chatSessions } from '$lib/stores/chatSessions.svelte';
import type { TargetSpan } from '$lib/projects/target';

/**
 * A chat is filed by its own `project_id`, which is what the project page and
 * the chat read, not by a membership row. Any change to a chat's membership
 * has to re-read the session list, or the add looks like it did nothing
 * (VIR-359) and the chat still believes it lives where it used to.
 */
const isChatUrl = (url: string) => url.startsWith('/chat/');
/** A person, place, organization or object: what a project's main link can be. */
const isSubjectUrl = (url: string) => /^\/(person|place|org|object)\//.test(url);

export class ProjectStore {
	/** Every project that is not in the trash, ended ones included. */
	private all = $state<ProjectSummary[]>([]);
	loading = $state(false);
	error = $state<string | null>(null);
	/** A list has arrived at least once, so an empty one means none, not "not yet". */
	loaded = $state(false);

	private details = $state<Map<string, ProjectDetail>>(new Map());

	/**
	 * Unsent chats and the project each will be filed in.
	 *
	 * A new chat has no row until its first message, so there is nothing on
	 * the server to file. The draft is what it will be filed in: the chat
	 * sends it with that first message, the server binds it, and the chat
	 * drops the draft once the session list confirms. Keyed by conversation,
	 * not tab, because a tab is reused: "New chat" navigates in place.
	 */
	private drafts = $state<Record<string, string>>({});

	/** Which unsent chat each tab is showing, so a tab can be filed by drag or menu. */
	private unsentByTab = $state<Record<string, string>>({});

	/**
	 * Which projects hold a url, for things that can be in several (a page, a
	 * file, a person). A chat is in one and reads it off its own row. Asked
	 * per url by the view showing it, and kept current by every add and
	 * remove made here, so filing a page from any menu shows on the page.
	 */
	private holders = $state<Record<string, string[]>>({});

	/**
	 * The working set — what the Home panel, ⌘K and "Add to project" list.
	 * Ended projects are kept out here rather than at each reader, so one
	 * cannot leak into a menu that forgot to filter.
	 */
	get projects(): ProjectSummary[] {
		return this.all.filter((p) => !p.archived_at);
	}

	/** The archived ones, for the projects page's fold. */
	get archived(): ProjectSummary[] {
		return this.all.filter((p) => !!p.archived_at);
	}

	/**
	 * Put the named projects in this order, most significant first, showing
	 * it before the server answers. Projects that are not named keep their
	 * places among them, so a list that shows only some projects can reorder
	 * the ones it shows. A failed save puts the order back.
	 */
	async reorder(ids: string[]): Promise<void> {
		const before = this.all;
		const named = new Set(ids);
		const slots = before.flatMap((p, i) => (named.has(p.id) ? [i] : []));
		const byId = new Map(before.map((p) => [p.id, p]));
		const next = [...before];
		ids.forEach((id, k) => {
			const p = byId.get(id);
			if (p && slots[k] !== undefined) next[slots[k]] = p;
		});
		this.all = next.map((p, i) => ({ ...p, sort_order: i }));
		try {
			await reorderProjects(this.all.map((p) => p.id));
		} catch (e) {
			this.all = before;
			throw e;
		}
	}

	/**
	 * You opened the project's page: its sidebar dot goes at once, and your
	 * server records the look. A server below API 17 has no route, and then
	 * there is no dot to clear either.
	 */
	async markSeen(id: string): Promise<void> {
		if (this.all.some((p) => p.id === id && p.has_unseen)) {
			this.all = this.all.map((p) => (p.id === id ? { ...p, has_unseen: false } : p));
		}
		try {
			await markProjectSeen(id);
		} catch (e) {
			console.warn('[ProjectStore] could not record the look:', e);
		}
	}

	/** GET /api/projects?include_archived=true — refresh the summary list. */
	async load(): Promise<void> {
		this.loading = true;
		this.error = null;
		try {
			const res = await listProjects({ includeArchived: true });
			if (!sameData(res.threads, this.all)) this.all = res.threads;
			this.loaded = true;
		} catch (e) {
			console.error('[ProjectStore] Failed to load projects:', e);
			this.error = e instanceof Error ? e.message : "Your server couldn't load your projects";
			// Keep the last good list; a failed reload is not an empty one.
		} finally {
			this.loading = false;
		}
	}

	/** POST /api/projects/:id/archive — archive it, then refresh list and detail. */
	async archive(id: string): Promise<void> {
		await archiveProject(id);
		await this.afterArchiveChange(id);
	}

	/** POST /api/projects/:id/unarchive — unarchive it. */
	async unarchive(id: string): Promise<void> {
		await unarchiveProject(id);
		await this.afterArchiveChange(id);
	}

	/** Refetch rather than evict: an open project page reads the cached
	 *  detail, and evicting it showed "not found" until the refetch landed. */
	private async afterArchiveChange(id: string): Promise<void> {
		await Promise.all([this.load(), this.details.has(id) ? this.get(id, { force: true }) : null]);
	}

	private applyName(id: string, name: string): void {
		this.all = this.all.map((p) => (p.id === id ? { ...p, name } : p));
		const cached = this.details.get(id);
		if (cached) this.setDetail({ ...cached, name });
	}

	byId(id: string): ProjectSummary | undefined {
		return this.all.find((s) => s.id === id);
	}

	/** Return the cached detail, or fetch + cache it. Pass `{ force: true }` to refetch. */
	async get(id: string, opts?: { force?: boolean }): Promise<ProjectDetail> {
		if (!opts?.force) {
			const cached = this.details.get(id);
			if (cached) return cached;
		}
		const detail = await getProject(id);
		this.setDetail(detail);
		return detail;
	}

	getCached(id: string): ProjectDetail | undefined {
		return this.details.get(id);
	}

	/**
	 * POST /api/projects — create, refresh the list, return the new Project.
	 * Why it exists and automatic adding are not part of the create
	 * request, so a second request sets them when they are given.
	 */
	async create(
		name: string,
		opts?: {
			icon?: string | null;
			accent_color?: string | null;
			main_subject_url?: string | null;
			instructions?: string | null;
			goal?: string | null;
			is_adding_automatic?: boolean;
		},
	): Promise<Project> {
		let project = await createProject({
			name,
			icon: opts?.icon,
			accent_color: opts?.accent_color,
			main_subject_url: opts?.main_subject_url,
			goal: opts?.goal,
			// A server from API 19 keeps the description as it makes the project,
			// so it does not draft one of its own. An older one ignores it here.
			description: opts?.instructions,
		});
		const rest = {
			...(opts?.instructions && project.instructions !== opts.instructions ? { instructions: opts.instructions } : {}),
			...(opts?.is_adding_automatic ? { is_adding_automatic: true } : {}),
		};
		// The project exists once the first call succeeds. If the rest fails it
		// is still returned, and the toast says what did not save, so a retry
		// does not make a second project.
		if (Object.keys(rest).length > 0) {
			try {
				project = await updateProject(project.id, rest);
			} catch (e) {
				console.error('[projectStore] the new project was made but its settings did not save:', e);
				toast.error(`"${name}" was created, but its other settings didn't save`, {
					description: 'Open it to set them again',
				});
			}
		}
		await this.load();
		return project;
	}

	/** PUT /api/projects/:id — patch a Project, then refresh. */
	async update(
		id: string,
		patch: {
			name?: string;
			icon?: string | null;
			accent_color?: string | null;
			cover_url?: string | null;
			instructions?: string | null;
			/** A day inside the target's span; null removes the target (`$lib/projects/target`). */
			target_on?: string | null;
			target_span?: TargetSpan;
			main_subject_url?: string | null;
			sort_order?: number;
			is_adding_automatic?: boolean;
			answers_from?: number;
			goal?: string | null;
			is_tracking?: boolean;
		}
	): Promise<Project> {
		// A new name shows at once wherever the project is listed, as a renamed
		// chat or page does. Waiting for the server would leave the old name
		// in the row for a round trip after the rename field closes.
		const before = patch.name !== undefined ? this.byId(id)?.name : undefined;
		if (patch.name !== undefined) this.applyName(id, patch.name);
		let updated: Project;
		try {
			updated = await updateProject(id, patch);
		} catch (e) {
			if (before !== undefined) this.applyName(id, before);
			throw e;
		}
		// Merge into any cached detail.
		const cached = this.details.get(id);
		if (cached) this.setDetail({ ...cached, ...updated });
		await this.load();
		return updated;
	}

	/** DELETE /api/projects/:id — remove, then refresh. */
	async remove(id: string): Promise<void> {
		await deleteProject(id);
		if (this.details.has(id)) {
			const next = new Map(this.details);
			next.delete(id);
			this.details = next;
		}
		await this.load();
	}

	/**
	 * POST /api/projects/:id/items — add a member URL and update the cached
	 * detail. A chat lives in one project, so filing one also takes it out of
	 * the project it was in; `afterMembershipChange` re-reads every open one.
	 */
	async addItem(id: string, url: string): Promise<void> {
		const item = await addProjectItem(id, url);
		if (isChatUrl(url)) chatSessions.noteProject(url.slice('/chat/'.length), id);
		else this.noteHolder(url, id, true);
		const cached = this.details.get(id);
		if (cached) {
			const exists = cached.items.some((i) => i.url === item.url);
			// Membership is idempotent server-side; don't duplicate an existing member.
			this.setDetail({
				...cached,
				items: exists
					? cached.items.map((i) => (i.url === item.url ? item : i))
					: [...cached.items, item]
			});
			// A server that answers an add without the item's name would leave
			// it listed by its kind ("Person"), so the project is read again.
			// The server works out the main link from the links, so a subject
			// added means the project is read again.
			if (!item.title || isSubjectUrl(url)) void this.get(id, { force: true }).catch((e) => console.error('[projectStore] reading the project again failed:', e));
		}
		await this.afterMembershipChange(url);
	}

	/** DELETE /api/projects/:id/items — remove a member URL and update the cached detail. */
	async removeItem(id: string, url: string): Promise<void> {
		await removeProjectItem(id, url);
		if (isChatUrl(url)) chatSessions.noteProject(url.slice('/chat/'.length), null);
		else this.noteHolder(url, id, false);
		const cached = this.details.get(id);
		if (cached) {
			this.setDetail({ ...cached, items: cached.items.filter((i) => i.url !== url) });
			if (isSubjectUrl(url)) void this.get(id, { force: true }).catch((e) => console.error('[projectStore] reading the project again failed:', e));
		}
		await this.afterMembershipChange(url);
	}

	/**
	 * The counts are the server's: a chat is counted by its `project_id` and
	 * everything else by its row, and guessing either here drifted. A chat
	 * change also re-reads the session list, which is what the project page
	 * lists chats from and what an open chat reads its project from.
	 */
	private async afterMembershipChange(url: string): Promise<void> {
		const work: Promise<unknown>[] = [this.load()];
		if (isChatUrl(url)) {
			// A project page lists its chats from its own detail, and a moved
			// chat changes two of them, so every open one is re-read.
			work.push(chatSessions.refresh());
			for (const id of this.details.keys()) work.push(this.get(id, { force: true }));
		}
		await Promise.all(work);
	}


	/** PUT /api/projects/:id/items/reorder — set the member order and update the cached detail. */
	async reorderItems(id: string, urls: string[]): Promise<void> {
		// The new order shows at once, so a moved row goes where it was dropped
		// with no wait on the server. If the save fails the old order comes back.
		const cached = this.details.get(id);
		if (cached) {
			const byUrl = new Map(cached.items.map((i) => [i.url, i]));
			const reordered = urls
				.map((url, idx) => {
					const item = byUrl.get(url);
					return item ? { ...item, sort_order: idx } : null;
				})
				.filter((i): i is (typeof cached.items)[number] => i !== null);
			this.setDetail({ ...cached, items: reordered });
		}
		try {
			await reorderProjectItems(id, urls);
		} catch (e) {
			if (cached && this.details.has(id)) this.setDetail(cached);
			throw e;
		}
	}

	/** PUT /api/projects/:id/items/role — change what a member is to the project. */
	async setItemRole(id: string, url: string, role: ProjectItemRole): Promise<void> {
		const updated = await setProjectItemRole(id, url, role);
		const cached = this.details.get(id);
		if (cached) {
			this.setDetail({
				...cached,
				items: cached.items.map((i) => (i.url === url ? updated : i))
			});
		}
	}

/** The live projects holding `url`, once `loadHolders(url)` has asked. */
	holding(url: string): ProjectSummary[] {
		const ids = this.holders[url];
		if (!ids) return [];
		return ids
			.map((id) => this.byId(id))
			.filter((p): p is ProjectSummary => !!p && !p.archived_at);
	}

	async loadHolders(url: string): Promise<void> {
		try {
			const res = await listProjects({ member: url, includeArchived: true });
			this.holders = { ...this.holders, [url]: res.threads.map((p) => p.id) };
		} catch (e) {
			// An aid, not the content: the page reads fine without it.
			console.error('[ProjectStore] Failed to load holders:', e);
		}
	}

	private noteHolder(url: string, id: string, holds: boolean): void {
		const ids = this.holders[url];
		if (!ids) return;
		const next = holds ? [...new Set([...ids, id])] : ids.filter((x) => x !== id);
		this.holders = { ...this.holders, [url]: next };
	}

	draftFor(chatId: string): string | null {
		return this.drafts[chatId] ?? null;
	}

	setDraft(chatId: string, projectId: string | null): void {
		if ((this.drafts[chatId] ?? null) === projectId) return;
		const next = { ...this.drafts };
		if (projectId) next[chatId] = projectId;
		else delete next[chatId];
		this.drafts = next;
	}

	/** ChatView says which unsent chat a tab holds, or `null` once it is sent or gone. */
	noteUnsentChat(tabId: string, chatId: string | null): void {
		if ((this.unsentByTab[tabId] ?? null) === chatId) return;
		const next = { ...this.unsentByTab };
		if (chatId) next[tabId] = chatId;
		else delete next[tabId];
		this.unsentByTab = next;
	}

	unsentChatOf(tabId: string): string | null {
		return this.unsentByTab[tabId] ?? null;
	}

	private setDetail(detail: ProjectDetail): void {
		const next = new Map(this.details);
		next.set(detail.id, detail);
		this.details = next;
	}
}

export const projectStore = new ProjectStore();
