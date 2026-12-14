/**
 * Tab type definitions for namespace-based URL routing.
 *
 * URL structure:
 * - Entity namespaces: /{namespace} (list) or /{namespace}/{namespace}_{id} (detail)
 * - Storage namespaces: /drive, /lake (with subpaths)
 * - System namespace: /virtues/{page}
 */

// All supported tab types - consolidated namespace-based types
export type TabType =
	// Entity namespaces (Postgres backend)
	| 'chat' // Chat conversations: /, /chat, /chat/chat_{id}
	| 'chat-history' // Chat history list: /chat-history
	| 'recents' // Every chat and page, newest first: /recents
	| 'page' // User documents: /page, /page/page_{id}
	| 'wiki' // Wiki room (overview + entity sections): /wiki, /wiki/{section}
	| 'person' // Wiki people: /person, /person/person_{id}
	| 'place' // Wiki places: /place, /place/place_{id}
	| 'org' // Wiki organizations: /org, /org/org_{id}
	| 'object' // Wiki things: /object/thing_{id}
	| 'project' // Projects: the door at /projects, a project at /project/{id}
	| 'task' // One task's page: /task/{id}
	| 'insight' // One note's page: /insight/{key}
	| 'inbox' // What waits on you: /inbox
	| 'tasks' // An old address: /timeline opens the Inbox
	| 'bookmarks' // Saved web content (browser bookmarks, stars, saved links): /bookmarks
	| 'bookmark' // One saved thing, and the note on it: /bookmark/{id}
	| 'conversation' // One message conversation, cut at a night: /conversation/{id}
	| 'browsing' // One run of browsing: /browsing/{id}
	| 'photos' // Photo favorites from the iPhone: /photos
	| 'photo' // One photo favorite, and the note on it: /photo/{id}
	| 'passwords' // Saved logins, in Drive: /passwords
	| 'day' // Wiki days: /day, /day/day_{date}
	| 'year' // Wiki years: /year, /year/{year}
	| 'narrative-identity' // Wiki narrative identity: /narrative-identity
	| 'source' // Data sources: /source, /source/source_{id}
	| 'skills' // The Skills page: /skills
	| 'skill' // A skill's or a server task's page: /skill/{name}, /server-task/{name}, and /site/{name} from before
	| 'record' // Single raw record viewer: /record/{record_type}/{id}
	| 'query' // The rows a chat answer's figure cites: /chat/{chat}/tool/{call}
	// Storage namespaces
	| 'storage' // Drive | Streams | App Media | Trash: /storage, /storage/{tab}, /storage/drive/{path}
	| 'drive' // LEGACY alias of /storage (kept so old links resolve): /drive, /drive/{path}
	| 'asset' // Single file viewer (open density): /drive/file_{id}
	| 'trash' // LEGACY alias of /storage/trash: /trash
	// The Timeline: one day on a map
	// The design system: agents/build/design.md with live specimens
	| 'design' // /design
	| 'welcome' // Where Setup opens the app, by Welcome's answer: /welcome
	// System namespace
	| 'browser' // The in-app browser, beside the current view (Mac): /browser?url=…
	| 'web' // One open web page as a main item (Mac): /web/<id>
	| 'virtues'; // System pages: /virtues/{account|assistant|usage|server-tasks|sql|terminal}

/**
 * Tab interface - flat structure with optional type-specific properties.
 *
 * Note: Entity IDs (e.g., 'chat_abc123') are derived from `route` using
 * `routeToEntityId(tab.route)`. The route is the source of truth.
 */
export interface Tab {
	id: string;
	type: TabType;
	label: string;
	route: string; // URL-native: '/chat/chat_abc123', '/page/page_xyz'
	icon?: string;
	pinned?: boolean;

	// Per-tab navigation history (browser model). `route` is a denormalized
	// mirror of `history[historyIndex]`, always written together with them.
	history: string[]; // routes, oldest → newest
	historyIndex: number; // pointer into history

	// Storage path (for drive/lake namespaces)
	storagePath?: string; // e.g., 'photos/2024/vacation.jpg'

	// System page (for virtues namespace)
	virtuesPage?: string; // e.g., 'account', 'usage', 'sql'

	scrollPosition?: number;
	createdAt: number;
}

// `isThingTab` lived here — a type guard for a type that no longer exists.
// Things were retired (a container masquerading as an entity); the guard outlived
// them, comparing TabType against a string it can never equal.

/**
 * One pane of a saved shell: the phone saves its one window in this shape,
 * and the desktop saved its two panes in it before the side pane (read once
 * by the window shell's migration).
 */
export interface SavedPane {
	id: string; // 'left' or 'right'
	tabs: Tab[];
	activeTabId: string | null;
	width: number; // percentage (e.g., 50 or 100)
}

// Route parsing result (used by parseRoute)
export interface ParsedRoute {
	type: TabType;
	label: string;
	icon: string;
	entityId?: string;
	storagePath?: string;
	virtuesPage?: string;
	/** If set, use this route instead of the original (e.g., /day → /day/day_2026-01-25) */
	normalizedRoute?: string;
}

// Re-export URL utilities for backward compatibility
// These are now defined in $lib/utils/urlUtils.ts
export {
	parseEntityId,
	entityIdToRoute,
	routeToEntityId
} from '$lib/utils/urlUtils';
