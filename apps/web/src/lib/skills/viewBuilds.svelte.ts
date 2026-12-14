/**
 * The two things a chat needs when the assistant makes or rebuilds a
 * skill's view: opening it beside the chat, and telling a frame that is
 * already showing it to load the new view.
 */
import { windowShellStore } from '$lib/stores/window-shell.svelte';
import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
import { homeRoute, readAddress } from './routes';

class ViewBuilds {
	/** How many times each skill's view was rebuilt in this session. A frame
	 *  reads its skill's count, so a rebuild reloads it. */
	counts = $state<Record<string, number>>({});

	rebuilt(skillId: string) {
		this.counts[skillId] = (this.counts[skillId] ?? 0) + 1;
	}
}

export const viewBuilds = new ViewBuilds();

/**
 * Open a skill's view in the side pane. Focus stays where it was, so a chat
 * that is building it keeps the keyboard.
 */
export function openViewBeside(skillId: string, name?: string) {
	windowShellStore.openBeside(homeRoute(skillId), { label: name });
}

/**
 * What a chat does when the assistant has just made or rebuilt a view: load
 * the new view in any frame showing it, then open it the way the app opens
 * anything the assistant made: in the side pane beside the chat, which
 * opens to show it. Focus stays in the chat. A phone shows one view at a
 * time, and leaving the chat in the middle of a reply would lose the person's
 * place, so there the chat's own row is the way in.
 */
export function showBuiltView(skillId: string, name?: string, from?: string) {
	viewBuilds.rebuilt(skillId);
	if (mobileLayout.isMobile) return;
	const focused = windowShellStore.focus;
	// A tab on screen that already shows the skill, under any of its
	// addresses or on its Options, was just reloaded where it is. It comes
	// to the front of its surface, and no second tab is opened.
	const open = windowShellStore.findOnScreen((t) => {
		const at = readAddress(t.route);
		return !!at && at.id === skillId;
	});
	if (open) windowShellStore.showTab(open.id);
	else windowShellStore.openBesideChat(homeRoute(skillId), { chat: from, label: name });
	if (windowShellStore.focus !== focused) windowShellStore.setFocus(focused);
}
