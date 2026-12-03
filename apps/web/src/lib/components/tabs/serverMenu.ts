/**
 * The menu behind the sidebar's top row (HeaderMark), which is named for
 * your assistant (stores/assistantName.svelte.ts): Settings, Sources and
 * Devices, then Help, then the server's version, which opens Updates.
 * Settings has no row of its own in the open sidebar; this menu and ⌘,
 * reach it.
 *
 * The version is read once per page from `/health`. If that fails the
 * version row is left out.
 */
import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
import { windowShellStore } from '$lib/stores/window-shell.svelte';
import { openExternal } from '$lib/tauri/bridge';
import { shortcuts } from '$lib/shortcuts/registry.svelte';

const HELP = 'https://virtues.com/docs';

let version: Promise<string | null> | null = null;

/** `v0.2.0-staging.26+77.g364c.dirty` reads as `0.2.0-staging.26`. */
export function shortVersion(version: string | null | undefined): string | null {
	const v = version?.trim().replace(/^v/, '').split('+')[0];
	return v ? v : null;
}

/** The server's version, read once per page. */
function serverVersion(): Promise<string | null> {
	version ??= fetch('/health', { cache: 'no-store' })
		.then((r) => (r.ok ? r.json() : null))
		.then((h: { version?: string } | null) => shortVersion(h?.version))
		.catch(() => null);
	return version;
}

function open(route: string, label: string) {
	windowShellStore.openTabFromRoute(route, { label, focusExisting: true });
}

export async function serverMenuItems(): Promise<ContextMenuItem[]> {
	const version = await serverVersion();
	const items: ContextMenuItem[] = [
		{ id: 'settings', label: 'Settings', icon: 'mynaui:cog', shortcut: shortcuts.format('mod+,'), action: () => open('/virtues', 'Settings') },
		{ id: 'sources', label: 'Sources', icon: 'mynaui:database', action: () => open('/sources', 'Sources') },
		{ id: 'devices', label: 'Devices', icon: 'mynaui:desktop', action: () => open('/virtues/devices', 'Devices') },
		{ id: 'help', label: 'Help', icon: 'mynaui:question-circle', dividerBefore: true, action: () => void openExternal(HELP) },
	];
	if (version) {
		items.push({ id: 'version', label: `Version ${version}`, icon: 'mynaui:info-circle', dividerBefore: true, action: () => open('/virtues/updates', 'Updates') });
	}
	return items;
}
