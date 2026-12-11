/**
 * Opening a thing beside the main view, as a menu item. A plain click opens
 * it where it is and ⌘-click opens it beside (window-shell `openBeside`);
 * every right-click menu on something openable offers it.
 */
import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
import { windowShellStore } from '$lib/stores/window-shell.svelte';
import { shortcuts } from '$lib/shortcuts/registry.svelte';

export function openMenuItems(url: string, label: string): ContextMenuItem[] {
	return [
		{
			id: 'open-beside',
			label: 'Open beside',
			icon: 'mynaui:columns',
			shortcut: `${shortcuts.format('mod')} click`,
			action: () => void windowShellStore.openBeside(url, { label }),
		},
	];
}
