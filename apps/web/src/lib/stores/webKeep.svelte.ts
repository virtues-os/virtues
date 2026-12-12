/**
 * Keeping a piece of a web page with ⌘D (agents/plan/mac-browser-plan.md,
 * slice 4). A kept piece is a kind of bookmark: the words you selected, the
 * last minute of the video or audio playing, or else the page itself.
 *
 * ⌘D keeps it at once. The page's row then offers a line for why, which may
 * stay empty, and the project it went into: the one you last kept a piece
 * in, which you can change. Done, or another page, closes the row.
 */
import { webPage } from "$lib/tauri/webPages";
import { saveBookmark, updateBookmarkNote } from "$lib/bookmarks/api";
import { addProjectItem, removeProjectItem } from "$lib/api/client";
import { projectStore } from "$lib/stores/project.svelte";

/** How much of a playing video ⌘D keeps: the minute up to now. */
const MOMENT_MS = 60_000;
const LAST_PROJECT_KEY = "virtues-keep-project";

export interface Kept {
	/** Which ⌘D made it, so a slow save cannot land on a later row. */
	n: number;
	/** The bookmark it became, once your server has it. */
	bookmarkId: string | null;
	/** What the row says was kept. */
	what: string;
	why: string;
	/** The project it is in, or null for none. */
	projectId: string | null;
	/** Why the save failed, for the row. */
	error: string | null;
}

/** `2:03`, or `1:02:03` past an hour. */
export function clock(ms: number): string {
	const s = Math.floor(ms / 1000);
	const h = Math.floor(s / 3600);
	const m = Math.floor((s % 3600) / 60);
	const ss = String(s % 60).padStart(2, "0");
	return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

class WebKeepStore {
	/** The piece each page's row is showing. */
	kept = $state<Record<string, Kept>>({});
	#n = 0;

	/** ⌘D on a page: ask the core what the piece is. */
	keep(id: string): void {
		// The proposal and the row's menu need the projects.
		if (!projectStore.projects.length) void projectStore.load();
		void webPage({ cmd: "capture", id });
	}

	/** The core said what the piece is: save it. */
	async captured(e: {
		id: string;
		url: string;
		title: string;
		text: string;
		t: number | null;
	}): Promise<void> {
		const text = e.text.trim();
		const t = e.t !== null && e.t > 0 ? Math.round(e.t * 1000) : null;
		const piece = text
			? { kind: "passage" as const, text }
			: t !== null
				? {
						kind: "moment" as const,
						start_ms: Math.max(0, t - MOMENT_MS),
						end_ms: t,
					}
				: null;
		const what = !piece
			? "Kept this page."
			: piece.kind === "passage"
				? `Kept “${text.length > 60 ? `${text.slice(0, 60).trimEnd()}…` : text}”`
				: `Kept ${clock(piece.start_ms)} to ${clock(piece.end_ms)}.`;
		const projectId = this.#proposed();
		// A second ⌘D replaces the row; the why typed for the first is saved.
		if (this.kept[e.id]) void this.saveWhy(e.id);
		const n = ++this.#n;
		this.kept[e.id] = {
			n,
			bookmarkId: null,
			what,
			why: "",
			projectId,
			error: null,
		};
		/** This ⌘D's row, while a later one has not replaced it. */
		const mine = () => (this.kept[e.id]?.n === n ? this.kept[e.id] : undefined);
		try {
			const saved = await saveBookmark({
				url: e.url,
				...(piece ? { piece, title: e.title } : {}),
			});
			const row = mine();
			if (!row) return;
			row.bookmarkId = saved.id;
			// A server from before pieces saves the page and ignores the piece.
			if (piece && !/#(t=|:~:text=)/.test(saved.url)) {
				row.what = "Kept this page. Update your server to keep a piece of it.";
			}
			if (row.projectId) await this.#file(row, row.projectId);
		} catch {
			const row = mine();
			if (row)
				row.error =
					"Your server did not keep it. Check your connection and press ⌘D again.";
		}
	}

	/** Write the why, when it changed. Blank clears it. */
	async saveWhy(id: string): Promise<void> {
		const row = this.kept[id];
		if (!row?.bookmarkId) return;
		try {
			await updateBookmarkNote(row.bookmarkId, row.why.trim() || null);
		} catch {
			row.error = "Your server did not save why you kept it. Try again.";
		}
	}

	/** Move the piece to another project, or out of every project (null). */
	async move(id: string, projectId: string | null): Promise<void> {
		const row = this.kept[id];
		if (!row || row.projectId === projectId) return;
		const from = row.projectId;
		row.projectId = projectId;
		if (projectId) localStorage.setItem(LAST_PROJECT_KEY, projectId);
		else localStorage.removeItem(LAST_PROJECT_KEY);
		if (!row.bookmarkId) return;
		try {
			if (from) await removeProjectItem(from, this.#record(row.bookmarkId));
			if (projectId) await this.#file(row, projectId);
		} catch {
			row.error = "Your server did not move it. Try again.";
		}
	}

	/** Close the row, keeping the why typed so far. */
	async done(id: string): Promise<void> {
		await this.saveWhy(id);
		delete this.kept[id];
	}

	/** The project last kept into, while it is open. */
	#proposed(): string | null {
		const last = localStorage.getItem(LAST_PROJECT_KEY);
		return last && projectStore.projects.some((p) => p.id === last)
			? last
			: null;
	}

	async #file(row: Kept, projectId: string): Promise<void> {
		if (!row.bookmarkId) return;
		await addProjectItem(projectId, this.#record(row.bookmarkId));
	}

	#record(bookmarkId: string): string {
		return `/record/content_bookmark/${bookmarkId}`;
	}
}

export const webKeep = new WebKeepStore();
