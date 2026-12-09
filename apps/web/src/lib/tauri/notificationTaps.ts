/**
 * Opens the page a tapped notification names, on the iPhone.
 *
 * Each notice your server lists has an in-app route (`api::notices`), and the
 * notification for it carries that route. A tap hands it to the native half
 * (`NotificationTaps.swift`), which keeps it until this module takes it:
 *
 * - at start, for a tap that launched the app before this page loaded;
 * - when the native half calls `window.__virtuesNotificationOpened`, for a
 *   tap while the app was already running.
 *
 * Taking clears the route, so the two can never open it twice. The native
 * half has checked that the route is a path inside the app.
 */

import { isIOS, isTauri } from '$lib/utils/platform';
import { shellSupports } from '$lib/tauri/bridge';
import { windowShellStore } from '$lib/stores/window-shell.svelte';
import { mobileLayout } from '$lib/stores/mobileLayout.svelte';

/** The first shell with `plugin:location-probe|take_opened_route`. */
export const NOTIFICATION_TAPS_SURFACE = 26;

async function openTapped(): Promise<void> {
	const { invoke } = await import('@tauri-apps/api/core');
	const { route } = await invoke<{ route?: string | null }>('plugin:location-probe|take_opened_route');
	if (!route) return;
	// As the menu opens a place: the one window navigates, and the menu closes.
	windowShellStore.openTabFromRoute(route);
	mobileLayout.closeDrawer();
}

/** Starts listening for taps. Called once, by the phone shell. */
export async function startNotificationTaps(): Promise<void> {
	if (!isTauri || !isIOS || !(await shellSupports(NOTIFICATION_TAPS_SURFACE))) return;
	(window as unknown as { __virtuesNotificationOpened: () => void }).__virtuesNotificationOpened = () =>
		void openTapped().catch((e) => console.warn('[notification taps]', e));
	await openTapped();
}
