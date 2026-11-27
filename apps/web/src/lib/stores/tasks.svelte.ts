/**
 * The task list, shared by every view that shows it. Open tasks load with
 * the view; closed ones load only when Done is unfolded, because the list
 * only ever grows there.
 *
 * Checking and dismissing are optimistic: the row moves at once and moves
 * back, with a toast, if the server refuses.
 */
import {
	addTaskNote,
	addTaskReminder,
	createTask,
	listTasks,
	markTaskSeen,
	removeTaskReminder,
	updateTask,
	type NewTask,
	type Task,
	type TaskPatch,
} from '$lib/api/client';
import { appletsStore } from '$lib/stores/applets.svelte';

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
			this.open = await listTasks('open');
			this.loaded = true;
			this.loadApplets();
			if (this.closedLoaded) this.closed = await listTasks('closed');
		} catch (e) {
			this.error = e instanceof Error ? e.message : 'Could not load tasks';
		} finally {
			this.loading = false;
		}
	}

	/** A task that repeats says when it runs from its applet, so the applets load with it. */
	private loadApplets() {
		if (this.open.some((t) => t.applet_id) && !appletsStore.loaded) void appletsStore.load();
	}

	/**
	 * Reload without the loading state, for the page's live refresh. The
	 * server works requests in the background, so the list changes without
	 * anyone here touching it.
	 */
	async refresh() {
		try {
			this.open = await listTasks('open');
			this.loaded = true;
			this.loadApplets();
			if (this.closedLoaded) this.closed = await listTasks('closed');
			this.error = null;
		} catch {
			// The next refresh tries again; the list keeps what it showed.
		}
	}

	/**
	 * You opened a task that repeats and its newest result was waiting. It
	 * stops waiting and keeps the result. Nothing has to be accepted.
	 */
	async seen(task: Pick<Task, 'id' | 'applet_id' | 'status'>): Promise<void> {
		if (!task.applet_id || task.status !== 'ready') return;
		const id = task.id;
		this.open = this.open.map((t) => (t.id === id ? { ...t, status: 'open' } : t));
		try {
			await markTaskSeen(id);
		} catch {
			// The next refresh shows what the server has.
		}
	}

	/** Whether the server has a request queued or running. */
	get working(): boolean {
		return this.open.some(
			(t) => t.assignee === 'assistant' && (t.status === 'active' || (t.status === 'open' && !!t.next_run_at)),
		);
	}

	/**
	 * Answer a ready request: the reply goes into its history and the
	 * request goes back in the queue, to run again in the same chat.
	 */
	async reply(id: string, text: string): Promise<Task> {
		await addTaskNote(id, text);
		return this.update(id, { status: 'open' });
	}

	async loadClosed() {
		this.closed = await listTasks('closed');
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
