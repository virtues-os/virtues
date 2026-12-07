/**
 * The task list, shared by every view that shows it. Open tasks load with
 * the view; closed ones load only when Done is unfolded, because the list
 * only ever grows there.
 *
 * Checking, dismissing and deleting are optimistic: the row moves at once
 * and moves back, with a toast, if the server refuses.
 */
import { SvelteMap } from 'svelte/reactivity';
import {
	addTaskReminder,
	createTask,
	deleteTask,
	listTasks,
	removeTaskReminder,
	updateTask,
	type NewTask,
	type Task,
	type TaskPatch,
} from '$lib/api/client';

class TasksStore {
	open = $state<Task[]>([]);
	closed = $state<Task[]>([]);
	loading = $state(false);
	error = $state<string | null>(null);
	/** The open tasks have arrived at least once, so an empty list is really empty. */
	loaded = $state(false);
	closedLoaded = $state(false);
	async load() {
		this.loading = true;
		this.error = null;
		try {
			this.open = this.shown(await listTasks('open'));
			this.loaded = true;
			if (this.closedLoaded) this.closed = this.shown(await listTasks('closed'));
		} catch (e) {
			this.error = e instanceof Error ? e.message : 'Could not load tasks';
		} finally {
			this.loading = false;
		}
	}

	/**
	 * Reload without the loading state, for the page's live refresh. The
	 * assistant can change a task from a chat, so the list changes without
	 * anyone here touching it.
	 */
	async refresh() {
		try {
			this.open = this.shown(await listTasks('open'));
			this.loaded = true;
			if (this.closedLoaded) this.closed = this.shown(await listTasks('closed'));
			this.error = null;
		} catch {
			// The next refresh tries again; the list keeps what it showed.
		}
	}

	async loadClosed() {
		this.closed = this.shown(await listTasks('closed'));
		this.closedLoaded = true;
	}

	async create(task: NewTask): Promise<Task> {
		const created = await createTask(task);
		this.open = [created, ...this.open];
		return created;
	}

	/** The newest patch sent for each task, so an older answer is not put on show. */
	#sent = new Map<string, number>();

	/**
	 * Apply `patch`, showing it before the server answers. When a newer patch
	 * for the same task goes out before this one is answered, this answer is
	 * not placed: it would put back a value the newer patch already changed,
	 * and the newer answer carries both.
	 */
	async update(id: string, patch: TaskPatch): Promise<Task> {
		const before = this.find(id);
		const n = (this.#sent.get(id) ?? 0) + 1;
		this.#sent.set(id, n);
		const newest = () => this.#sent.get(id) === n;
		if (before) this.place({ ...before, ...patch } as Task);
		try {
			const saved = await updateTask(id, patch);
			if (newest()) this.place(saved);
			// Finishing a recurring task opens the next one on the server, and
			// reopening it takes that one back, so the list is read again.
			if (patch.status && saved.recur_every) await this.refresh();
			return saved;
		} catch (e) {
			if (before && newest()) this.place(before);
			throw e;
		}
	}

	/**
	 * Remind you of a task at `when`, showing it before the server answers,
	 * so the task leaves the Inbox as you ask.
	 */
	async remind(id: string, when: Date): Promise<Task> {
		const before = this.find(id);
		const asked = new Date().toISOString();
		const waiting = { id: `waiting:${asked}`, remind_at: when.toISOString(), created_at: asked };
		if (before) this.place({ ...before, reminders: [...(before.reminders ?? []), waiting] });
		try {
			const saved = await addTaskReminder(id, when.toISOString());
			this.place(saved);
			return saved;
		} catch (e) {
			if (before) this.place(before);
			throw e;
		}
	}

	/** Take one reminder off a task, showing it before the server answers. */
	async unremind(id: string, reminderId: string): Promise<Task> {
		const before = this.find(id);
		if (before) this.place({ ...before, reminders: (before.reminders ?? []).filter((r) => r.id !== reminderId) });
		try {
			const saved = await removeTaskReminder(id, reminderId);
			this.place(saved);
			return saved;
		} catch (e) {
			if (before) this.place(before);
			throw e;
		}
	}

	/**
	 * Tasks taken off the lists ahead of a delete, kept so Undo can put them
	 * back. A reload leaves them out until the delete is sent or undone.
	 */
	#deleting = new SvelteMap<string, Task>();

	/** The task is off the lists and waiting to be deleted or put back. */
	isDeleting(id: string): boolean {
		return this.#deleting.has(id);
	}

	private shown(tasks: Task[]): Task[] {
		return this.#deleting.size ? tasks.filter((t) => !this.#deleting.has(t.id)) : tasks;
	}

	/**
	 * Take a task off the lists now; `remove` deletes it, `unhide` puts it
	 * back. It takes the task itself because a task page may show one the
	 * lists never loaded.
	 */
	hide(task: Task) {
		this.#deleting.set(task.id, task);
		this.open = this.open.filter((t) => t.id !== task.id);
		this.closed = this.closed.filter((t) => t.id !== task.id);
	}

	unhide(id: string) {
		const task = this.#deleting.get(id);
		this.#deleting.delete(id);
		if (task) this.place(task);
	}

	/** Delete a task for good. It comes back if the server refuses. */
	async remove(id: string): Promise<void> {
		const task = this.find(id);
		if (task) this.hide(task);
		try {
			await deleteTask(id);
			this.#deleting.delete(id);
		} catch (e) {
			this.unhide(id);
			throw e;
		}
	}

	find(id: string): Task | undefined {
		return this.open.find((t) => t.id === id) ?? this.closed.find((t) => t.id === id);
	}

	/** Put `task` in the list its status belongs to, replacing any copy. */
	private place(task: Task) {
		const isClosed = task.status === 'done' || task.status === 'dismissed';
		this.open = this.open.filter((t) => t.id !== task.id);
		this.closed = this.closed.filter((t) => t.id !== task.id);
		if (isClosed) {
			this.closed = [task, ...this.closed];
		} else {
			this.open = [...this.open, task];
		}
	}
}

export const tasksStore = new TasksStore();
