/**
 * How a pin is named, drawn and opened, for every place that lists pins:
 * the sidebar's Pinned group, the hidden sidebar's icons, and ⌘1 to ⌘7.
 */
import type { Pin } from '$lib/api/client';
import { identityOf } from '$lib/refs/identity.svelte';
import { memberIcon } from '$lib/utils/projectActions';
import { parseRef } from '$lib/utils/refRoutes';
import { windowShellStore } from '$lib/stores/window-shell.svelte';

/** ⌘1 to ⌘7 open your first seven pins, top to bottom. */
export const KEYED_PINS = 7;

const identity = (pin: Pin) =>
	identityOf(pin.url, { kind: pin.kind, title: pin.title ?? pin.label, icon: pin.icon, color: pin.color });

/** A pin's name: the thing's own, as your server and the stores have it. */
export function pinTitle(pin: Pin): string {
	return identity(pin).title;
}

/** The glyph a pin starts with, so a chat, a page and a wiki entry can be told apart in one list. */
export function pinIcon(pin: Pin): string {
	if (parseRef(pin.url)?.kind === 'project') return 'atlas:projects';
	return identity(pin).icon ?? memberIcon(pin.url);
}

/** A pin to a page outside Virtues, which opens in the browser. */
export function isExternalPin(pin: Pin): boolean {
	return /^https?:\/\//.test(pin.url);
}

export function openPin(pin: Pin): void {
	if (isExternalPin(pin)) window.open(pin.url, '_blank', 'noopener');
	else windowShellStore.open(pin.url, { label: pinTitle(pin), focusExisting: true });
}
