/**
 * The addresses of skills and server tasks.
 *
 * Both are rows of one kind on the server. An address starts with a word and
 * then the id, which is the skill's name: `/skill/meeting-prep`,
 * `/server-task/embedding-index`, and
 * `/server-task/google-gmail-sync.<account id>` for one account's sync, each
 * with `/options` for the other side of the page.
 *
 * `/site/<name>` is the address a skill with a view had. It still opens,
 * because a link in a page's text or inside a view cannot be found and
 * rewritten. It is read as `/skill/<name>`, so the window finds the tab that
 * skill already has open and does not open a second one.
 */

/** The Skills page, which the sidebar's Skills door opens. */
export const SKILLS_ROUTE = '/skills';
/**
 * The two addresses that page replaced: the Sites page, and the Skills page
 * in Settings. Saved tabs and links still name them, so they open it.
 */
const EARLIER_SKILLS_ROUTES = ['/sites', '/virtues/assistant/skills'];

/** Whether a path is the Skills page's, under its address or an earlier one. */
export function opensSkillsPage(path: string): boolean {
	return path === SKILLS_ROUTE || EARLIER_SKILLS_ROUTES.includes(path);
}
/** The Server tasks page in Settings. */
export const SERVER_TASKS_ROUTE = '/virtues/server-tasks';

/** The first word of an address as it is read. Nothing writes `site`. */
export type AddressWord = 'site' | 'skill' | 'server-task';

/**
 * A skill's page. A caller that knows only the id leaves `serverTask` out,
 * and the page corrects its own address once it has loaded.
 */
export function homeRoute(id: string, serverTask = false): string {
	return `/${serverTask ? 'server-task' : 'skill'}/${id}`;
}

/** The options side of that page, with Run history or Technical details open when asked. */
export function optionsRoute(id: string, open?: 'history' | 'details' | null, serverTask = false): string {
	return `${homeRoute(id, serverTask)}/options${open ? `?panel=${open}` : ''}`;
}

export interface Address {
	/** The server's id. */
	id: string;
	word: AddressWord;
	side: 'home' | 'options';
	/** The part of Options to open, when the address names one. */
	open: 'history' | 'details' | null;
	/** The address as it is written today, so `/site/` gives `/skill/`, without other query parameters. */
	route: string;
}

/** Read a skill's or a server task's address, `/site/` included. Null for any other route. */
export function readAddress(route: string): Address | null {
	// A web page's URL can have the same path, and it is not a skill's page.
	if (!route.startsWith('/')) return null;
	const url = new URL(route, 'http://localhost');
	const panel = url.searchParams.get('panel');
	const open = panel === 'history' || panel === 'details' ? panel : null;
	const m = url.pathname.match(/^\/(site|skill|server-task)\/([^/]+)(\/options)?$/);
	if (!m) return null;
	const word = m[1] as AddressWord;
	const id = decodeURIComponent(m[2]);
	const side: Address['side'] = m[3] ? 'options' : 'home';
	// The window looks for an open tab by comparing routes as text.
	const home = `/${word === 'site' ? 'skill' : word}/${id}`;
	return { id, word, side, open, route: side === 'options' ? `${home}/options${open ? `?panel=${open}` : ''}` : home };
}

/**
 * Whether two routes open the same side of one skill's page, whichever word
 * each starts with. `/site/<name>` and `/skill/<name>` are one page, so a
 * pin kept under the earlier address still matches.
 */
export function sameAddress(a: string, b: string): boolean {
	const x = readAddress(a);
	const y = readAddress(b);
	return !!x && !!y && x.id === y.id && x.side === y.side && x.open === y.open;
}
