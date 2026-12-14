/**
 * Sidebar pins: the things you chose to keep under Pinned, above Recents.
 * Your server pins a new project when it is made, so the list is loaded
 * again after one is created (`projectStore.create`).
 *
 * A thin wrapper around `/api/pins`, holding the list in memory so the
 * sidebar draws it without a fetch per render. A pin is a URL; your server
 * resolves its name and icon from the thing each time the list loads, and
 * leaves out a pin whose thing is in Recently deleted.
 *
 * The last list is kept on this device too, so the sidebar's Pinned group
 * and the pins bar (PinBar) draw on the first frame, and the page under the
 * bar does not jump down when the list arrives.
 */
import { sameData } from '$lib/utils/sameData';
import { listPins, createPin, deletePin, reorderPins, type Pin } from '$lib/api/client';
import { sameAddress } from '$lib/skills/routes';

/**
 * Whether a route is the place a pin keeps, which is what lights its row.
 * A skill's page is one place under any of its addresses, so a pin still
 * kept at `/site/<name>` lights on `/skill/<name>`.
 */
export function pinIsAt(pin: Pick<Pin, 'url'>, route: string | null | undefined): boolean {
	return !!route && (pin.url === route || sameAddress(pin.url, route));
}

/** How long a pin shows that something just happened to it. The sidebar's `pin-flash` animations run as long. */
const FLASH_MS = 900;
/** The last list your server sent, drawn until the next one arrives. */
const STORAGE_KEY = 'virtues-pins';

function kept(): Pin[] {
	try {
		const raw = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '[]') as unknown;
		return Array.isArray(raw) ? raw.filter((p): p is Pin => !!p && typeof p.id === 'string' && typeof p.url === 'string') : [];
	} catch {
		return [];
	}
}

class PinsStore {
	#pins = $state<Pin[]>(typeof localStorage === 'undefined' ? [] : kept());

	get pins(): Pin[] {
		return this.#pins;
	}

	set pins(next: Pin[]) {
		this.#pins = next;
		try {
			localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
		} catch {
			// Full or blocked storage: the list waits for your server on the next start.
		}
	}

	loaded = $state(false);
	/**
	 * The url of the pin something just happened to: you just pinned it, a
	 * row or tab was filed into its project, or your server just made it. Its row and its icon in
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
		this.pins = at >= 0 ? this.pins.map((p, i) => (i === at ? pin : p)) : [...this.pins, pin];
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
		return this.getByUrl(url) !== undefined;
	}

	/**
	 * The pin for a URL. A skill's page is one pin under any of its
	 * addresses: your server moves a pin from `/site/<name>` to
	 * `/skill/<name>` when it starts, and this device draws its last copy
	 * of the list until the new one arrives.
	 */
	getByUrl(url: string): Pin | undefined {
		return this.pins.find((p) => p.url === url) ?? this.pins.find((p) => sameAddress(p.url, url));
	}
}

export const pinsStore = new PinsStore();
