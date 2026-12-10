/**
 * Sounds: the switch in Settings · Appearance. On unless you turn it off.
 *
 * Kept per browser, like reduce motion, since sound is about the device in
 * front of you: a laptop in a meeting and a phone at home want different
 * answers. `$lib/utils/sounds` reads it before playing anything.
 */

const STORAGE_KEY = 'virtues-sounds';

function readSaved(): boolean {
	try {
		return localStorage.getItem(STORAGE_KEY) !== 'off';
	} catch {
		return true;
	}
}

class Sounds {
	on = $state(true);

	constructor() {
		if (typeof window === 'undefined') return;
		this.on = readSaved();
	}

	set(on: boolean) {
		this.on = on;
		try {
			if (on) localStorage.removeItem(STORAGE_KEY);
			else localStorage.setItem(STORAGE_KEY, 'off');
		} catch {
			/* private mode: the choice lasts until the tab closes */
		}
	}
}

export const sounds = new Sounds();
