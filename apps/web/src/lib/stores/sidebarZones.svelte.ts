/**
 * Which sidebar zones are folded shut.
 *
 * Persisted, unlike the sub-navigation mode: a mode is somewhere you go and
 * come back from, but a folded zone is a statement about how you want the rail
 * to look — reopening the app and finding Library expanded again would undo a
 * decision the user made on purpose.
 *
 * Keyed by zone id ('desk', 'grp_library') so a future zone costs one string.
 * A key for a zone that no longer exists just goes unread — 'grp_workbench'
 * lingers in some users' localStorage and costs nothing.
 *
 * A zone is open until you fold it, except the ones in `CLOSED_AT_FIRST`,
 * which are folded until you open them. Either way the choice you make is
 * the one kept.
 */

/** Zones that start folded: Recent, so the sidebar opens on your projects. */
const CLOSED_AT_FIRST = new Set(['chats.recent']);

const STORAGE_KEY = 'virtues-sidebar-zones-collapsed';

let collapsed = $state<Record<string, boolean>>({});

if (typeof localStorage !== 'undefined') {
	const stored = localStorage.getItem(STORAGE_KEY);
	if (stored) {
		try {
			collapsed = JSON.parse(stored) as Record<string, boolean>;
		} catch {
			// A corrupt value is not worth a broken sidebar; start fresh.
			collapsed = {};
		}
	}
}

function persist() {
	if (typeof localStorage !== 'undefined') {
		localStorage.setItem(STORAGE_KEY, JSON.stringify(collapsed));
	}
}

export const sidebarZones = {
	isCollapsed(id: string): boolean {
		return collapsed[id] ?? CLOSED_AT_FIRST.has(id);
	},
	toggle(id: string): void {
		collapsed = { ...collapsed, [id]: !this.isCollapsed(id) };
		persist();
	},
};
