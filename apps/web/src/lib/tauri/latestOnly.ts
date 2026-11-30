/**
 * Send values one at a time, and only the newest of those that queued up
 * while one was in flight.
 *
 * The shell runs each command as its own task, so two calls sent back to back
 * can finish in either order. For a value where only the last one matters,
 * such as where the Browser pane sits, an earlier value finishing last leaves
 * the wrong state in place. Waiting for each send to finish before the next
 * one starts keeps them in order, and skipping the ones in between costs
 * nothing, since each replaces the one before.
 *
 * A failed send is logged and the next one still goes.
 */
export function latestOnly<T>(send: (value: T) => Promise<void>, label = 'latestOnly'): (value: T) => void {
	let next: { value: T } | null = null;
	let sending = false;

	async function drain() {
		sending = true;
		try {
			while (next) {
				const { value } = next;
				next = null;
				try {
					await send(value);
				} catch (e) {
					console.warn(`[${label}] send failed`, e);
				}
			}
		} finally {
			sending = false;
		}
	}

	return (value: T) => {
		next = { value };
		if (!sending) void drain();
	};
}
