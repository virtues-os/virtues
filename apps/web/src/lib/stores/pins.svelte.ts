/**
 * Sidebar pins: the things you chose to keep under Pinned, above Recents.
 * Your server pins a new project when it is made, so the list is loaded
 * again after one is created (`projectStore.create`).
 *
 * A thin wrapper around `/api/pins`, holding the list in memory so the
 * sidebar draws it without a fetch per render. A pin is a URL; your server
 * resolves its name and icon from the thing each time the list loads, and
 * leaves out a pin whose thing is in Recently deleted.
 */
import { sameData } from '$lib/utils/sameData';
import { listPins, createPin, deletePin, reorderPins, type Pin } from '$lib/api/client';

/** How long a pin shows that something just happened to it. The sidebar's `pin-flash` animations run as long. */
const FLASH_MS = 900;

class PinsStore {
	pins = $state<Pin[]>([]);
	loaded = $state(false);
	/**
	 * The url of the pin something just happened to: a row or tab was filed
	 * into its project, or your server just made it. Its row and its icon in
	 * the hidden sidebar show the drop tint once, then let it go.
	 */
	flashed = $state<string | null>(null);
	#flashTimer: ReturnType<typeof setTimeout> | undefined;

	flash(url: string) {
		clearTimeout(this.#flashTimer);
		this.flashed = url;
		this.#flashTimer = setTimeout(() => (this.flashed = null), FLASH_MS);
	}

	async load() {
		try {
			const pins = await listPins();
			if (!sameData(pins, this.pins)) this.pins = pins;
			this.loaded = true;
		} catch (e) {
			console.error('[pinsStore] load failed', e);
		}
	}

	/** Pin a URL at the end. Pinning twice returns the existing pin. */
	async add(url: string, label?: string | null, icon?: string | null): Promise<Pin> {
		const pin = await createPin({ url, label, icon });
		const at = this.pins.findIndex((p) => p.url === pin.url);
		if (at >= 0) this.pins[at] = pin;
		else this.pins = [...this.pins, pin];
		return pin;
	}

	async remove(id: string) {
		await deletePin(id);
		this.pins = this.pins.filter((p) => p.id !== id);
	}

	/**
	 * Move the pin at `from` to index `to`. The list moves first, since the
	 * sidebar is the feedback; a refused save puts the old order back. The
	 * server takes the whole url list and numbers it by position.
	 */
	async reorder(from: number, to: number) {
		if (from === to || from < 0 || to < 0 || from >= this.pins.length || to >= this.pins.length) return;
		const previous = this.pins;
		const next = [...this.pins];
		const [moved] = next.splice(from, 1);
		next.splice(to, 0, moved);
		this.pins = next.map((p, i) => ({ ...p, sort_order: i }));
		try {
			await reorderPins(next.map((p) => p.url));
		} catch (e) {
			this.pins = previous;
			console.error('[pinsStore] reorder failed', e);
			throw e;
		}
	}

	isPinned(url: string): boolean {
		return this.pins.some((p) => p.url === url);
	}

	getByUrl(url: string): Pin | undefined {
		return this.pins.find((p) => p.url === url);
	}
}

export const pinsStore = new PinsStore();
