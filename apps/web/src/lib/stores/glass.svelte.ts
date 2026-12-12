/**
 * Glass: whether what is behind the shell's glass shows through it (the
 * selected side tab, the corner buttons, the home cards), set in
 * Settings · Appearance. The sidebar is not glass, so the setting leaves
 * it alone.
 *
 * Kept per browser, like Reduce motion, since it is about the screen in
 * front of you. Glass is on by default. When it is off the root carries
 * `data-glass="none"` and app.css turns the glass into the plain surface.
 * app.html sets the attribute before the first paint so the glass does not
 * change after the page loads.
 */

const STORAGE_KEY = 'virtues-glass';
const OFF = 'none';

class Glass {
	on = $state(true);

	constructor() {
		if (typeof window === 'undefined') return;
		try {
			const saved = localStorage.getItem(STORAGE_KEY);
			this.on = saved !== OFF;
			// A level kept from before glass was a switch is the default now.
			if (saved !== null && saved !== OFF) localStorage.removeItem(STORAGE_KEY);
		} catch {
			// No storage: glass stays on.
		}
		this.#apply();
	}

	set(next: boolean) {
		this.on = next;
		try {
			if (next) localStorage.removeItem(STORAGE_KEY);
			else localStorage.setItem(STORAGE_KEY, OFF);
		} catch {
			// No storage: the choice lasts until the page reloads.
		}
		this.#apply();
	}

	#apply() {
		const root = document.documentElement;
		if (this.on) root.removeAttribute('data-glass');
		else root.setAttribute('data-glass', OFF);
	}
}

export const glass = new Glass();
