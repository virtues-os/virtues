/**
 * Essay layout for chats: replies in the article serif under the chat's
 * name, with figures, tables and page cards framed like the Labs essay
 * pages. It is the default (the owner's call, 2026-11-28); Settings ·
 * Appearance and a chat's menu turn it off, and both read and write this
 * one store.
 *
 * Kept per browser, like Glass and the reading font, since it is about the
 * screen in front of you. Only turning it off is stored ('0').
 */

const STORAGE_KEY = 'virtues-chat-essay';

function readSaved(): boolean {
	try {
		return localStorage.getItem(STORAGE_KEY) !== '0';
	} catch {
		return true;
	}
}

class ChatEssay {
	on = $state(true);

	constructor() {
		if (typeof window === 'undefined') return;
		this.on = readSaved();
	}

	set(next: boolean) {
		this.on = next;
		try {
			if (next) localStorage.removeItem(STORAGE_KEY);
			else localStorage.setItem(STORAGE_KEY, '0');
		} catch {
			// No storage: the choice lasts until the page reloads.
		}
	}

	toggle() {
		this.set(!this.on);
	}
}

export const chatEssay = new ChatEssay();
