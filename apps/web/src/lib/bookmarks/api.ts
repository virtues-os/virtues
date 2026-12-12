/**
 * Bookmarks API — saved web content (`data_content_bookmark`).
 *
 * Distinct from sidebar pins (`app_pins`): a pin is a route you parked on the
 * rail, a bookmark is a page from the world you kept.
 */

import { ApiError, apiSend, request } from "$lib/api/client";

/**
 * Run a call, and when it fails, give the person a sentence instead of the
 * server's. A status code is not copy: the code and the server's detail go to
 * the console, where they are useful, and the screen gets what happened and
 * what to do about it. `sentence` picks it from the status.
 */
async function said<T>(call: Promise<T>, what: string, sentence: (status: number) => string): Promise<T> {
	try {
		return await call;
	} catch (e) {
		if (!(e instanceof ApiError)) throw e;
		console.warn(`bookmarks: ${e.status} on ${what}`, e.body);
		throw new ApiError(e.status, sentence(e.status), e.body, e.requestId);
	}
}


export interface BookmarkApi {
	id: string;
	url: string;
	title: string | null;
	description: string | null;
	/** User-authored marginalia. Never machine-written. */
	note: string | null;
	source_platform: string | null;
	bookmark_type: string | null;
	author: string | null;
	tags: string[] | null;
	/** The picture, always a copy on your server, or null. */
	picture_url: string | null;
	/** How it arrived. */
	door: BookmarkDoor;
	/** What the card shows beyond the row's columns. Absent facts are left out. */
	details: BookmarkDetails;
	/** The source's own time: when a post was written, or a page bookmarked. */
	timestamp: string;
	/** When it was saved, as well as your server can tell. The room groups by this. */
	saved_at: string;
	/** From the extraction record — "article", "reference", "repository". */
	medium: string | null;
}

/**
 * `held` and `queued` are both pending on the box; they are separate here
 * because only one of them is waiting on something that exists. `queued` is a
 * page or an image the sweep will read. `held` is a file no pass reads yet —
 * video, audio, or a file that left Drive. (It meant every image until the
 * image pass arrived; the box derives it from the sweep's own claim rule.)
 */
export type BookmarkState =
	| "enriched"
	| "queued"
	| "held"
	| "failed"
	| "skipped";

/** A post's link: the short form in its text, where it leads, and how X shows it. */
export interface PostLink {
	short: string;
	expanded: string;
	display: string;
}

/** Every picture here is a copy on your server. */
export interface BookmarkDetails {
	author_name?: string;
	author_picture_url?: string;
	site_name?: string;
	icon_url?: string;
	duration_secs?: number;
	reading_minutes?: number;
	links?: PostLink[];
	/** The short link X appends for the post's own picture. */
	media_short_url?: string;
	/** The page a post links to. */
	link_preview?: { url?: string; title?: string; site_name?: string; picture_url?: string };
	/** What a kept piece holds: words from the page, or minutes of a video. */
	piece?: BookmarkPiece;
}

/** The door a save came through, as the room's filters name it. */
export type BookmarkDoor = "instagram" | "x" | "github" | "youtube" | "iphone" | "hand" | "browser";

export interface BookmarkPageApi {
	items: BookmarkApi[];
	total: number;
}

export async function getBookmarksPage(
	opts: {
		offset: number;
		limit: number;
		search?: string;
		dir?: "asc" | "desc";
		door?: BookmarkDoor;
	}
): Promise<BookmarkPageApi> {
	return said(
		request<BookmarkPageApi>("/bookmarks", {
			query: {
				offset: opts.offset,
				limit: opts.limit,
				search: opts.search || undefined,
				dir: opts.dir,
				door: opts.door,
			},
			cache: "no-store",
		}),
		"/bookmarks",
		() => "Your server couldn't list your bookmarks. Try again."
	);
}

/** The extraction record, as the enrichment pass writes it. */
export interface ExtractionRecord {
	description?: string | null;
	medium?: string | null;
	subject?: string[];
	entities?: string[];
	style?: string | null;
	likely_queries?: string[];
}

export interface BookmarkDetailApi extends BookmarkApi {
	/** How much the box knows about this one yet. */
	state: BookmarkState;
	/** Set when the source no longer has it. The row and its note survive. */
	deleted_at_source: string | null;
	enrichment_model: string | null;
	enriched_at: string | null;
	extraction: ExtractionRecord | null;
	/** The record's entities, each with its Wiki page when one has exactly that name. */
	mentions: { name: string; route: string | null }[];
}

export function getBookmark(id: string): Promise<BookmarkDetailApi> {
	const path = `/bookmarks/${encodeURIComponent(id)}`;
	return said(request<BookmarkDetailApi>(path, { cache: "no-store" }), path, (status) =>
		status === 404
			? "That bookmark isn't on your server. Go back to Bookmarks to see what is."
			: "Your server couldn't open that bookmark. Try again."
	);
}

/**
 * Write the note. Blank clears it — writing nothing is a legitimate edit.
 *
 * The note is part of the bookmark's embed text, so an edit changes what the
 * row is findable by; the indexer picks that up on its next pass.
 */
export function updateBookmarkNote(id: string, note: string | null): Promise<BookmarkDetailApi> {
	const path = `/bookmarks/${encodeURIComponent(id)}/note`;
	return said(apiSend<BookmarkDetailApi>("PATCH", path, { note }), path, (status) =>
		status === 404
			? "That bookmark isn't on your server, so the note has nowhere to go."
			: "Your server couldn't save that note. Try again."
	);
}

/**
 * A piece of a page you kept with ⌘D in the Mac app: words you selected, or
 * a stretch of its video or audio. Each one is a bookmark of its own.
 */
export type BookmarkPiece = { kind: "passage"; text: string } | { kind: "moment"; start_ms: number; end_ms: number };

/** A point in a video as its player shows it: "4:10", "1:02:05". */
export function clock(ms: number): string {
	const s = Math.floor(ms / 1000);
	const h = Math.floor(s / 3600);
	const m = Math.floor((s % 3600) / 60);
	const ss = String(s % 60).padStart(2, "0");
	return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

/** A kept piece in a line: its words in quotes, or the minutes kept. */
export function pieceLine(piece: BookmarkPiece): string {
	return piece.kind === "passage" ? `“${piece.text}”` : `${clock(piece.start_ms)} to ${clock(piece.end_ms)}`;
}

/**
 * Save a URL. Idempotent on the canonicalized URL — re-saving updates. With
 * a `piece`, a new bookmark every time, titled `title`.
 */
export function saveBookmark(body: {
	url: string;
	note?: string;
	tags?: string[];
	piece?: BookmarkPiece;
	title?: string;
}): Promise<BookmarkApi> {
	return said(apiSend<BookmarkApi>("POST", "/bookmarks", body), "/bookmarks", (status) =>
		status === 400
			? "That isn't an address your server can save. Enter one starting with http:// or https://."
			: "Your server couldn't save that link. Try again."
	);
}
