/**
 * The menu behind the sidebar's top row (HeaderMark). The row names your
 * assistant; the menu opens with your server ("Nick's server") and its
 * version, which opens Updates, then Settings, Sources and Devices, then
 * Help. Settings has no row in the sidebar; this menu and ⌘, reach it.
 *
 * The owner's name and the version are read once per page, from the profile
 * and `/health`. Either can fail on its own: the name falls back to "Your
 * server" and the version line is left out.
 */
import { getProfile } from '$lib/api/client';
import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
import { windowShellStore } from '$lib/stores/window-shell.svelte';
import { openExternal } from '$lib/tauri/bridge';
import { shortcuts } from '$lib/shortcuts/registry.svelte';

const HELP = 'https://virtues.com/docs';

interface ServerLine {
	name: string;
	version: string | null;
}

let line: Promise<ServerLine> | null = null;

/** "Nick's server", or "Your server" when the profile has no name. */
export function serverName(name: string | null | undefined): string {
	const first = name?.trim().split(/\s+/)[0];
	if (!first) return 'Your server';
	return first.endsWith('s') ? `${first}' server` : `${first}'s server`;
}

/** `v0.2.0-staging.26+77.g364c.dirty` reads as `0.2.0-staging.26`. */
export function shortVersion(version: string | null | undefined): string | null {
	const v = version?.trim().replace(/^v/, '').split('+')[0];
	return v ? v : null;
}

/** Your server's name and version, read once per page. */
function serverLine(): Promise<ServerLine> {
	line ??= Promise.allSettled([
		getProfile(),
		fetch('/health', { cache: 'no-store' }).then((r) => (r.ok ? r.json() : null)),
	]).then(([profile, health]) => {
		const p = profile.status === 'fulfilled' ? profile.value : null;
		const h = health.status === 'fulfilled' ? (health.value as { version?: string } | null) : null;
		return { name: serverName(p?.preferred_name || p?.full_name), version: shortVersion(h?.version) };
	});
	return line;
}

function open(route: string, label: string) {
	windowShellStore.openTabFromRoute(route, { label, focusExisting: true });
}

export async function serverMenuItems(): Promise<ContextMenuItem[]> {
	const { name, version } = await serverLine();
	return [
		{
			id: 'server',
			label: name,
			description: version ? `Version ${version}` : undefined,
			action: () => open('/virtues/updates', 'Updates'),
		},
		{ id: 'settings', label: 'Settings', icon: 'mynaui:cog', shortcut: shortcuts.format('mod+,'), dividerBefore: true, action: () => open('/virtues', 'Settings') },
		{ id: 'sources', label: 'Sources', icon: 'mynaui:database', action: () => open('/sources', 'Sources') },
		{ id: 'devices', label: 'Devices', icon: 'mynaui:desktop', action: () => open('/virtues/devices', 'Devices') },
		{ id: 'help', label: 'Help', icon: 'mynaui:question-circle', dividerBefore: true, action: () => void openExternal(HELP) },
	];
}
