/**
 * Promise-based confirm and choice dialogs.
 *
 * Replaces `window.confirm()` / `window.prompt()`, which are unreliable in the
 * Tauri/WKWebView shell — `prompt()` is a no-op there, and a swallowed
 * `confirm()` silently cancels whatever it was gating, so destructive actions
 * appear to do nothing. These render through the app's own Modal instead.
 *
 * Usage (anywhere, including plain .ts):
 *     if (!(await confirmAction({ title: 'Delete page?', danger: true }))) return;
 *     const id = await chooseFrom({ title: 'All projects', options });
 *
 * A single <DialogHost /> in the app layout renders whatever is pending.
 */

export interface ConfirmOptions {
	title: string;
	/** Optional supporting line. Plain text — say what survives, not just what dies. */
	body?: string;
	confirmLabel?: string;
	cancelLabel?: string;
	/** Red confirm button, for destructive actions. */
	danger?: boolean;
}

export interface ChoiceOption {
	id: string;
	label: string;
	icon?: string;
	/** Where the thing already is: shown with a check. */
	checked?: boolean;
}

export interface ChooseOptions {
	title: string;
	body?: string;
	/** The search field's placeholder. */
	placeholder?: string;
	options: ChoiceOption[];
	cancelLabel?: string;
}

type PendingConfirm = ConfirmOptions & {
	kind: 'confirm';
	resolve: (ok: boolean) => void;
};

type PendingChoose = ChooseOptions & {
	kind: 'choose';
	resolve: (id: string | null) => void;
};

export class DialogStore {
	pending = $state<PendingConfirm | PendingChoose | null>(null);

	/** Ask for confirmation. Resolves true only on an explicit confirm. */
	confirm(options: ConfirmOptions): Promise<boolean> {
		// A second dialog while one is open would strand the first promise;
		// resolve the incumbent as cancelled rather than leaking it.
		this.settle();
		return new Promise((resolve) => {
			this.pending = { kind: 'confirm', ...options, resolve };
		});
	}

	/** Pick one from a list you can search by typing. Resolves its id, or null on cancel. */
	choose(options: ChooseOptions): Promise<string | null> {
		this.settle();
		return new Promise((resolve) => {
			this.pending = { kind: 'choose', ...options, resolve };
		});
	}

	/** Confirm the open dialog: true for a confirm, `value` (the chosen id) for a choice. */
	accept(value?: string): void {
		const p = this.pending;
		if (!p) return;
		this.pending = null;
		if (p.kind === 'confirm') p.resolve(true);
		else p.resolve(value ?? null);
	}

	/** Dismiss the open dialog — cancel, backdrop click, or Escape. */
	cancel(): void {
		this.settle();
	}

	private settle(): void {
		const p = this.pending;
		if (!p) return;
		this.pending = null;
		if (p.kind === 'confirm') p.resolve(false);
		else p.resolve(null);
	}
}

export const dialogStore = new DialogStore();

/** Shorthand: `if (!(await confirmAction({ title: '…' }))) return;` */
export const confirmAction = (options: ConfirmOptions): Promise<boolean> =>
	dialogStore.confirm(options);

/** Shorthand: `const id = await chooseFrom({ title: '…', options });` */
export const chooseFrom = (options: ChooseOptions): Promise<string | null> =>
	dialogStore.choose(options);
