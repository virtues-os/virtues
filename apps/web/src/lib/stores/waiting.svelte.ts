/**
 * What waits on you that has no row of its own: messages, mail and invites
 * (`GET /api/inbox/waiting`). The Inbox lists them beside your tasks. Your
 * server works them out on each read, so one you answered elsewhere is gone
 * on the next load. A view that shows them calls `start` while it is
 * mounted; the list reloads every minute while anything is watching.
 *
 * Done and Later take an item out at once and offer it back. A server older
 * than the route answers 404, and then nothing waits.
 */
import { sameData } from '$lib/utils/sameData';
import { toast } from 'svelte-sonner';
import {
	addInboxRule,
	ApiError,
	getInboxRules,
	getWaiting,
	markWaitingDone,
	removeInboxRule,
	setWaitingLater,
	unmarkWaiting,
	type NewInboxRule,
	type Waiting,
} from '$lib/api/client';
import { remindPhrase } from '$lib/tasks/reminders';

const RELOAD_MS = 60_000;

class WaitingStore {
	items = $state<Waiting[]>([]);
	/** The list has arrived at least once, so an empty one is really empty. */
	loaded = $state(false);
	private watchers = 0;
	private timer: ReturnType<typeof setInterval> | null = null;

	async load(): Promise<void> {
		try {
			const items = await getWaiting();
			if (!sameData(items, this.items)) this.items = items;
		} catch (e) {
			// A server from before the route has nothing that waits; anything
			// else keeps what the list had.
			if (e instanceof ApiError && e.status === 404) this.items = [];
			else console.error('[waiting] load failed:', e);
		} finally {
			this.loaded = true;
		}
	}

	start(): void {
		this.watchers += 1;
		if (this.watchers > 1) return;
		void this.load();
		this.timer = setInterval(() => {
			if (document.visibilityState === 'visible') void this.load();
		}, RELOAD_MS);
	}

	stop(): void {
		this.watchers = Math.max(0, this.watchers - 1);
		if (this.watchers === 0 && this.timer) {
			clearInterval(this.timer);
			this.timer = null;
		}
	}

	find(key: string): Waiting | undefined {
		return this.items.find((w) => w.key === key);
	}

	/** Done: out of the Inbox now, with the way back. */
	async done(item: Waiting): Promise<void> {
		this.items = this.items.filter((w) => w.key !== item.key);
		try {
			await markWaitingDone(item.key);
			toast('Done', { description: item.title, action: { label: 'Undo', onClick: () => void this.undo(item) } });
		} catch (e) {
			toast.error("Your server couldn't mark that done", { description: 'It is back in your Inbox. Try again' });
			await this.load();
		}
	}

	/** Later: out of the Inbox until `when`, with the way back. */
	async later(item: Waiting, when: Date): Promise<void> {
		this.items = this.items.filter((w) => w.key !== item.key);
		try {
			await setWaitingLater(item.key, when);
			toast(`Back ${remindPhrase(when, new Date())}`, { description: item.title, action: { label: 'Undo', onClick: () => void this.undo(item) } });
		} catch (e) {
			toast.error("Your server couldn't move that to later", { description: 'It is back in your Inbox. Try again' });
			await this.load();
		}
	}

	/**
	 * Don't bring: a rule your server keeps. Whatever it covers leaves now,
	 * and the toast's Undo removes the rule. Settings lists it too. Your
	 * server drops a "Bring all of it" for the same person when this is
	 * added, so Undo puts that back.
	 */
	async dontBring(rule: NewInboxRule, label: string): Promise<void> {
		try {
			const replaced = rule.project_id
				? undefined
				: (await getInboxRules()).find(
						(r) => r.bring && r.kind === rule.kind && !r.project_id && r.person_id === (rule.person_id ?? null) && r.sender === (rule.sender?.toLowerCase() ?? null),
					);
			const saved = await addInboxRule(rule);
			await this.load();
			toast("You won't see these in your Inbox", {
				description: label,
				action: {
					label: 'Undo',
					onClick: () =>
						void removeInboxRule(saved.id)
							.then(() => (replaced ? addInboxRule(replaced) : undefined))
							.then(() => this.load())
							.catch(() => toast.error("Your server couldn't undo that", { description: 'Remove it in Settings, under Assistant' })),
				},
			});
		} catch (e) {
			toast.error("Your server couldn't save that", { description: 'Nothing changed. Try again' });
		}
	}

	private async undo(item: Waiting): Promise<void> {
		try {
			await unmarkWaiting(item.key);
		} catch (e) {
			toast.error("Your server couldn't bring that back", { description: 'Try again' });
		}
		await this.load();
	}
}

export const waitingStore = new WaitingStore();
