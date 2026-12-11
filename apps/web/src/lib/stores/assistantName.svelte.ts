/**
 * Your assistant's name, as the sidebar's top row shows it (HeaderMark).
 * The name is the one set in Settings (`assistant_name` on the assistant
 * profile, AssistantNameSettings), and it falls back to the server's own
 * default, Virtues.
 *
 * It is read once per page. This browser keeps the last name it showed, so
 * the row has it at once on the next load instead of changing a moment
 * after the page appears. A rename in Settings reaches the row through
 * `set`.
 */
import { getAssistantProfile } from '$lib/api/client';
import { DEFAULT_ASSISTANT_NAME } from '$lib/settings';

const KEY = 'virtues-assistant-name';

function cached(): string {
	try {
		return localStorage.getItem(KEY) || DEFAULT_ASSISTANT_NAME;
	} catch {
		return DEFAULT_ASSISTANT_NAME;
	}
}

class AssistantNameStore {
	name = $state(cached());
	private loading: Promise<void> | null = null;

	/** Read the name from your server, once per page. */
	load(): Promise<void> {
		this.loading ??= getAssistantProfile<{ assistant_name?: string | null }>().then(
			(p) => this.set(p?.assistant_name?.trim() || DEFAULT_ASSISTANT_NAME),
			(e) => {
				// The row keeps the name it was shown with.
				console.warn('[assistantName] could not read the name:', e);
			},
		);
		return this.loading;
	}

	/** The name your server now holds. */
	set(name: string): void {
		this.name = name;
		try {
			localStorage.setItem(KEY, name);
		} catch {
			// absent-ok: without storage the next load shows the default until the read lands.
		}
	}
}

export const assistantName = new AssistantNameStore();
