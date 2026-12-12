/**
 * The choice of what the hidden sidebar leaves: its icons or nothing. On
 * right-click of the buttons that hide and show it, and of the icons.
 */
import { contextMenu } from '$lib/stores/contextMenu.svelte';
import { sidebarState } from '$lib/stores/sidebarState.svelte';

export function showHiddenSidebarMenu(e: MouseEvent): void {
	e.preventDefault();
	contextMenu.show({ x: e.clientX, y: e.clientY }, [
		{
			id: 'hidden-icons',
			label: 'Show icons when hidden',
			role: 'menuitemradio',
			checked: sidebarState.hiddenStyle === 'icons',
			action: () => {
				sidebarState.hiddenStyle = 'icons';
			},
		},
		{
			id: 'hidden-none',
			label: 'Hide completely',
			role: 'menuitemradio',
			checked: sidebarState.hiddenStyle === 'none',
			action: () => {
				sidebarState.hiddenStyle = 'none';
			},
		},
	]);
}
