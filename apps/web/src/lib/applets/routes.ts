/**
 * The addresses of sites, skills and server tasks.
 *
 * All three are rows of one kind on the server. An address starts with the
 * word a person sees and then the id, which is the skill's name:
 * `/site/water-log`, `/skill/meeting-prep`, `/server-task/embedding-index`,
 * and `/server-task/google-gmail-sync.<account id>` for one account's sync,
 * each with `/options` for the other side of the page.
 *
 * Before ids were names, an id was `applet_user__water_log` for one you made
 * and `applet_meeting_prep` for one that came with the server, and the
 * address showed it without that prefix: `/site/water_log`. Those addresses
 * are in pins, saved tabs and links the assistant wrote. Underscores stood
 * for hyphens, so the name cannot be read back. `readAddress` gives both old
 * ids (`id` and `otherId`); the server answers an old id under the new one,
 * and the page moves to its address. A name never has an underscore without
 * a hyphen or dot beside it, which is how an old address is told apart.
 *
 * The addresses before those (`/applet/<id>`, `/applet/<id>/view`,
 * `?panel=info`, `/job/<name>`, and `/action/…`) are read the same way.
 */
import type { AppletKind } from '$lib/api/client';

/** The Sites door. */
export const SITES_ROUTE = '/sites';
/** The Server tasks page in Settings. */
export const SERVER_TASKS_ROUTE = '/virtues/server-tasks';

const YOURS = 'applet_user__';
const ANY = 'applet_';

/** The first word of an address. */
export type AddressWord = 'site' | 'skill' | 'server-task';

const isYoursId = (id: string) => id.startsWith(YOURS);
/** What an address shows for an id: the id itself, or an old id without its prefix. */
const nameIn = (id: string) => (isYoursId(id) ? id.slice(YOURS.length) : id.startsWith(ANY) ? id.slice(ANY.length) : id);
/** Whether what an address shows is an old id's name, `water_log`, rather than an id. */
const isOldName = (shown: string) => shown.includes('_') && !/[-.]/.test(shown);

/** The word an address starts with, from what the applet is. */
function wordFor(id: string, kind?: AppletKind | null): AddressWord {
	if (kind === 'site') return 'site';
	if (kind === 'skill') return 'skill';
	if (kind === 'server_task') return 'server-task';
	// A caller that knows only the id. The page corrects its own address
	// once it has loaded.
	return isYoursId(id) ? 'site' : 'server-task';
}

/** An applet's page. Pass its kind when it is known; the page corrects its own address once it has loaded. */
export function homeRoute(id: string, kind?: AppletKind | null): string {
	return `/${wordFor(id, kind)}/${nameIn(id)}`;
}

/** The options side of that page, with Run history or Technical details open when asked. */
export function optionsRoute(id: string, open?: 'history' | 'details' | null, kind?: AppletKind | null): string {
	return `${homeRoute(id, kind)}/options${open ? `?panel=${open}` : ''}`;
}

export interface Address {
	/** The server's id, or a first guess at an old one. */
	id: string;
	/** The other old id an old address could mean. Null when the address gave the id. */
	otherId: string | null;
	word: AddressWord;
	side: 'home' | 'options';
	/** The part of Options to open, when the address names one. */
	open: 'history' | 'details' | null;
	/** The address as it is written today, under the same first word. */
	route: string;
}

/** Read a site's, a skill's or a server task's address, in today's form or an earlier one. Null for any other route. */
export function readAddress(route: string): Address | null {
	const url = new URL(route, 'http://localhost');
	const panel = url.searchParams.get('panel');
	const open = panel === 'history' || panel === 'details' ? panel : null;

	let id: string;
	let otherId: string | null = null;
	let word: AddressWord;
	let side: Address['side'];
	// `/job/<name>` was a server task's address for a day.
	const now = url.pathname.match(/^\/(site|skill|server-task|job)\/([^/]+)(\/options)?$/);
	if (now) {
		word = now[1] === 'job' ? 'server-task' : (now[1] as AddressWord);
		if (isOldName(now[2])) {
			// A site or a skill is most often one you made, and a server task most often is not.
			const yours = word !== 'server-task';
			id = (yours ? YOURS : ANY) + now[2];
			otherId = (yours ? ANY : YOURS) + now[2];
		} else {
			id = now[2];
		}
		side = now[3] ? 'options' : 'home';
	} else {
		const before = url.pathname.match(/^\/(?:applet|action)\/([^/]+)(\/view)?$/);
		if (!before) return null;
		id = before[1];
		word = wordFor(id);
		side = !before[2] && (panel === 'info' || open) ? 'options' : 'home';
	}
	const home = `/${word}/${nameIn(id)}`;
	return { id, otherId, word, side, open, route: side === 'options' ? `${home}/options${open ? `?panel=${open}` : ''}` : home };
}
