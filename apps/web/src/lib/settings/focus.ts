/**
 * Opening one setting from somewhere else: a search result, Edit first on a
 * drafted change, a row in Changed lately. This goes to the page the setting
 * lives on; a section page then scrolls to the row once
 * (`takePendingSetting`, read when the page mounts).
 */
import { windowShellStore, type Surface } from '$lib/stores/window-shell.svelte';
import { SETTINGS, findSetting, sectionAt, titleOf } from './index';

// The row to scroll to, and when it was asked for: a page opened in a tab
// that was already there does not mount again, so an old request must not
// move the next section page that mounts.
let pending: { id: string; at: number } | null = null;
const PENDING_MS = 3000;

/** The tab label for a Settings page: "Settings · Billing". */
export function settingsLabel(route: string, assistantName: string): string {
	// A query (the model list's `?role=`) picks within a page; the page is the path.
	route = route.split('?')[0];
	const section = sectionAt(route);
	if (section) return `Settings · ${titleOf(section.title, assistantName)}`;
	const page = SETTINGS.find((s) => s.kind === 'page' && s.route === route);
	return page ? `Settings · ${titleOf(page.title, assistantName)}` : 'Settings';
}

/** Pages of their own that scroll to a row on arrival, as a section page
 *  does: This device, whose landing links name its parts. */
const ROW_PAGES = new Set(['/virtues/devices/this']);

/** A section page finds the row on arrival, and so does a page in `ROW_PAGES`. */
function findsRowOnArrival(route: string): boolean {
	return !!sectionAt(route) || ROW_PAGES.has(route);
}

/** Go to a Settings page, by route. */
export function openSettingsPage(route: string, assistantName: string): void {
	windowShellStore.open(route, { label: settingsLabel(route, assistantName) });
}

/** Go to the setting's page, and scroll to its row there when it is a row on a section page. */
export function openSetting(id: string, assistantName: string): void {
	const setting = findSetting(id);
	if (!setting) return;
	pending = findsRowOnArrival(setting.route) ? { id, at: Date.now() } : null;
	openSettingsPage(setting.route, assistantName);
}

/**
 * The same, from search, which opens over whatever you are in: in the main
 * view, or as a tab in the side pane when search was opened from its +.
 */
export function openSettingOn(surface: Surface, id: string, assistantName: string): void {
	const setting = findSetting(id);
	if (!setting) return;
	pending = findsRowOnArrival(setting.route) ? { id, at: Date.now() } : null;
	const label = settingsLabel(setting.route, assistantName);
	if (surface === 'side') windowShellStore.openBeside(setting.route, { label });
	else windowShellStore.open(setting.route, { label, focusExisting: true, surface: 'main' });
}

/** The row a section page should light on arrival, once. */
export function takePendingSetting(): string | null {
	const asked = pending;
	pending = null;
	return asked && Date.now() - asked.at < PENDING_MS ? asked.id : null;
}
