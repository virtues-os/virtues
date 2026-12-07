/**
 * What a to-do's check, Put away and Delete do, for every view that draws one.
 */
import { toast } from 'svelte-sonner';
import type { Task } from '$lib/api/client';
import { tasksStore } from '$lib/stores/tasks.svelte';
import { dueLabel } from '$lib/tasks/due';
import { UNDO_DURATION } from '$lib/utils/toasts';

export function isClosed(task: Pick<Task, 'status'>): boolean {
	return task.status === 'done' || task.status === 'dismissed';
}

/**
 * Finish an open to-do, or reopen a closed one. Finishing one that recurs
 * opens the next occurrence on the server, so this says when that one is due
 * and offers the way back.
 */
export async function toggleTaskDone(task: Task): Promise<void> {
	const finishing = !isClosed(task);
	try {
		await tasksStore.update(task.id, { status: finishing ? 'done' : 'open' });
	} catch (e) {
		toast.error("Your server couldn't update that task", {
			description: e instanceof Error ? e.message : undefined,
		});
		return;
	}
	if (!finishing || !task.recur_every) return;
	const next = tasksStore.open.find((t) => t.recurred_from_id === task.id);
	if (!next?.due_on) return;
	toast(`Next one due ${dueLabel(next.due_on, null)}`, {
		action: { label: 'Undo', onClick: () => void toggleTaskDone({ ...task, status: 'done' }) },
	});
}

/** Put a task away: you won't do it, and it leaves your lists. Undo reopens it. */
export async function putAwayTask(task: Task): Promise<void> {
	try {
		await tasksStore.update(task.id, { status: 'dismissed' });
	} catch (e) {
		toast.error("Your server couldn't put that away", { description: e instanceof Error ? e.message : undefined });
		return;
	}
	toast('Put away', {
		description: task.title,
		action: { label: 'Undo', onClick: () => void tasksStore.update(task.id, { status: 'open' }).catch(() => toast.error("Your server couldn't bring that back")) },
	});
}

/**
 * Delete a task for good. It leaves every list at once, and the delete goes
 * to your server when the toast closes, so Undo needs nothing back from it.
 */
export function deleteTaskWithUndo(task: Task): void {
	tasksStore.hide(task);
	let settled = false;
	const send = () => {
		if (settled) return;
		settled = true;
		void tasksStore.remove(task.id).catch(() => toast.error("Your server couldn't delete that", { description: "It's back in your list. Try again." }));
	};
	toast('Deleted', {
		description: task.title,
		duration: UNDO_DURATION,
		action: {
			label: 'Undo',
			onClick: () => {
				if (settled) return;
				settled = true;
				tasksStore.unhide(task.id);
			},
		},
		onAutoClose: send,
		onDismiss: send,
	});
}
