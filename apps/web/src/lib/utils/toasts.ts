/**
 * Result toasts for ending a project and for delete — the one place the app
 * says what just happened to something the person put away.
 *
 * Both actions used to be silent on success: a confirm dialog, then the row
 * vanished and (for a project or chat) the tab closed under you. The only
 * evidence the box had done anything was an absence.
 *
 * Every delete here is soft — Recently deleted holds it 30 days — so the toast
 * carries the way back. `Undo` restores it now; `View` opens the room. The
 * toast expiring costs nothing: both doors stay open for the full 30 days.
 *
 * On svelte-sonner, which the (app) layout already mounts. `cancel` renders
 * before `action`, so the buttons read "View  Undo" with Undo emphasized.
 * Deliberately NOT `toast.success` — the `data-type="success"` rule in app.css
 * paints the whole toast green, and putting a project away is not a victory.
 */
import { toast } from 'svelte-sonner';
import {
	restoreTrashed,
	restoreDriveFile,
	type TrashKind,
} from '$lib/api/client';
import { chatSessions } from '$lib/stores/chatSessions.svelte';
import { pagesStore } from '$lib/stores/pages.svelte';
import { projectStore } from '$lib/stores/project.svelte';
import { pinsStore } from '$lib/stores/pins.svelte';
import { windowShellStore } from '$lib/stores/window-shell.svelte';
import { playSound } from '$lib/utils/sounds';

/** Everything Recently deleted holds: the three record kinds, plus Drive files. */
export type TrashedKind = TrashKind | 'file';

/** Where Recently deleted lives. `/trash` still resolves, but this is the name. */
const TRASH_ROUTE = '/storage/trash';

/**
 * Long enough to read the line and reach for Undo. Matches the update toast in
 * the (app) layout, the other one with a button on it.
 */
export const UNDO_DURATION = 8000;

/**
 * Delete something that has no Recently deleted: it leaves the view at once
 * (`hide`), a "Deleted" toast offers Undo (`unhide`), and the delete goes to
 * your server (`send`) only when the toast closes, so Undo needs nothing back
 * from it. If the server refuses, `unhide` puts it back and says so.
 */
export function deleteWithUndo(opts: { description?: string; hide: () => void; unhide: () => void; send: () => Promise<unknown> }): void {
	opts.hide();
	playSound('deleted');
	let settled = false;
	const send = () => {
		if (settled) return;
		settled = true;
		opts.send().catch((e) => {
			console.error('[delete] failed:', e);
			opts.unhide();
			toast.error("Your server couldn't delete that", { description: "It's back where it was. Try again." });
		});
	};
	toast('Deleted', {
		description: opts.description,
		duration: UNDO_DURATION,
		action: {
			label: 'Undo',
			onClick: () => {
				if (settled) return;
				settled = true;
				playSound('restored');
				opts.unhide();
			},
		},
		onAutoClose: send,
		onDismiss: send,
	});
}

/** A title in a toast, quoted and kept short enough not to wrap the toast. */
function quoted(name: string | null | undefined): string {
	const trimmed = (name ?? '').trim();
	if (!trimmed) return 'it';
	return `"${trimmed.length > 48 ? `${trimmed.slice(0, 47)}…` : trimmed}"`;
}

/**
 * The route, but only if a tab is showing it right now.
 *
 * Call this BEFORE the delete. Deleting closes the tabs for the thing, so an
 * Undo that restores the record leaves it invisible unless the tab comes back
 * — and reopening unconditionally is just as wrong, because it would conjure a
 * tab the person never had open.
 */
export function routeIfOpen(route: string): string | undefined {
	return windowShellStore.findTab((t) => t.route === route) ? route : undefined;
}

/**
 * Reload whatever store lists this kind, so a restored thing reappears at once.
 * Shared with Recently deleted's own restore button — one list of stores to
 * poke, not two that have to agree.
 */
export async function refreshAfterRestore(kind: TrashedKind): Promise<void> {
	// A restored thing's pin comes back with it: your server hides a pin
	// while its thing is in Recently deleted, and keeps it.
	void pinsStore.load();
	if (kind === 'chat') await chatSessions.refresh();
	else if (kind === 'page') await pagesStore.loadPages();
	else if (kind === 'project') await projectStore.load();
	windowShellStore.invalidateViewCache(kind === 'file' ? 'storage' : kind);
}

function openTrash(): void {
	windowShellStore.openTabFromRoute(TRASH_ROUTE, { focusExisting: true });
}

export interface TrashedOptions {
	/** What was deleted, for the restore call and the store refresh. */
	kind: TrashedKind;
	id: string;
	name: string | null | undefined;
	/**
	 * A route to reopen on Undo — pass `routeIfOpen(route)` from before the
	 * delete, so a tab comes back only if there was one.
	 */
	reopen?: string;
	/** Extra work after a successful Undo, for a view holding its own list. */
	onRestored?: () => void | Promise<void>;
}

async function undoTrash(opts: TrashedOptions): Promise<void> {
	try {
		if (opts.kind === 'file') await restoreDriveFile(opts.id);
		else await restoreTrashed(opts.kind, opts.id);
		await refreshAfterRestore(opts.kind);
		playSound('restored');
		await opts.onRestored?.();
		if (opts.reopen) {
			windowShellStore.openTabFromRoute(opts.reopen, { focusExisting: true });
		}
	} catch (e) {
		console.error('[toasts] restore failed:', e);
		// Name the actor, and say the thing is safe: the restore call failed,
		// the record did not go anywhere.
		toast.error(`Your server couldn't restore ${quoted(opts.name)}`, {
			description: "It's still in Recently deleted. Try again from there",
			action: { label: 'View', onClick: openTrash },
		});
	}
}

/**
 * Something went to Recently deleted. Offers Undo, and View for the room.
 *
 * Call it after the delete has succeeded — a toast that says "Deleted" before
 * the box agrees is a lie you have to take back.
 */
export function notifyTrashed(opts: TrashedOptions): void {
	// A pin never shows something in Recently deleted.
	void pinsStore.load();
	playSound('deleted');
	toast(`Deleted ${quoted(opts.name)}`, {
		description: 'In Recently deleted for 30 days',
		duration: UNDO_DURATION,
		cancel: { label: 'View', onClick: openTrash },
		action: { label: 'Undo', onClick: () => void undoTrash(opts) },
	});
}

const PLURAL: Record<TrashedKind, string> = { chat: 'chats', page: 'pages', project: 'projects', file: 'files' };

/**
 * Several things of one kind went to Recently deleted together, as a bulk
 * delete does. One toast, and its Undo restores all of them.
 */
export function notifyTrashedAll(all: TrashedOptions[]): void {
	if (all.length <= 1) {
		if (all[0]) notifyTrashed(all[0]);
		return;
	}
	const kind = all[0].kind;
	playSound('deleted');
	toast(`Deleted ${all.length} ${PLURAL[kind]}`, {
		description: 'In Recently deleted for 30 days',
		duration: UNDO_DURATION,
		cancel: { label: 'View', onClick: openTrash },
		action: { label: 'Undo', onClick: () => void undoTrashAll(kind, all) },
	});
}

async function undoTrashAll(kind: TrashedKind, all: TrashedOptions[]): Promise<void> {
	const results = await Promise.allSettled(
		all.map((opts) => (opts.kind === 'file' ? restoreDriveFile(opts.id) : restoreTrashed(opts.kind, opts.id))),
	);
	await refreshAfterRestore(kind);
	if (results.some((r) => r.status === 'fulfilled')) playSound('restored');
	all.forEach((opts, i) => {
		if (results[i].status === 'fulfilled' && opts.reopen) {
			windowShellStore.openTabFromRoute(opts.reopen, { focusExisting: true });
		}
	});
	const failed = results.filter((r) => r.status === 'rejected');
	if (failed.length) {
		console.error('[toasts] restore failed:', failed);
		toast.error(`Your server couldn't restore ${failed.length} of the ${PLURAL[kind]}`, {
			description: "They're still in Recently deleted. Try again from there",
			action: { label: 'View', onClick: openTrash },
		});
	}
}

/**
 * A project archived. No View: archiving leaves it open in front of you, and
 * the fold it went to is one click down the projects list.
 */
export function notifyEnded(id: string, name: string | null | undefined): void {
	toast(`Archived ${quoted(name)}`, {
		description: 'Find it under Archived in the Projects door',
		duration: UNDO_DURATION,
		action: {
			label: 'Undo',
			onClick: () => {
				void projectStore.unarchive(id).catch((e) => {
					console.error('[toasts] unarchive failed:', e);
					toast.error(`Your server couldn't unarchive ${quoted(name)}`, {
						description: 'Try Unarchive under Archived in the Projects door',
					});
				});
			},
		},
	});
}
