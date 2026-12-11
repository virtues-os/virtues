/**
 * The addresses of sites, skills and server tasks.
 *
 * All three are rows of one kind on the server. An address starts with the
 * word a person sees and then the id, which is the skill's name:
 * `/site/water-log`, `/skill/meeting-prep`, `/server-task/embedding-index`,
 * and `/server-task/google-gmail-sync.<account id>` for one account's sync,
 * each with `/options` for the other side of the page.
 */
import type { SkillKind } from '$lib/api/client';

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

/** The first word of an address. */
export type AddressWord = 'site' | 'skill' | 'server-task';

/** The word an address starts with, from what the skill is. */
function wordFor(kind?: SkillKind | null): AddressWord {
	if (kind === 'skill') return 'skill';
	if (kind === 'server_task') return 'server-task';
	// A site, or a caller that knows only the id. The page corrects its own
	// address once it has loaded.
	return 'site';
}

/** A skill's page. Pass its kind when it is known; the page corrects its own address once it has loaded. */
export function homeRoute(id: string, kind?: SkillKind | null): string {
	return `/${wordFor(kind)}/${id}`;
}

/** The options side of that page, with Run history or Technical details open when asked. */
export function optionsRoute(id: string, open?: 'history' | 'details' | null, kind?: SkillKind | null): string {
	return `${homeRoute(id, kind)}/options${open ? `?panel=${open}` : ''}`;
}

export interface Address {
	/** The server's id. */
	id: string;
	word: AddressWord;
	side: 'home' | 'options';
	/** The part of Options to open, when the address names one. */
	open: 'history' | 'details' | null;
	/** The address as it is written, without other query parameters. */
	route: string;
}

/** Read a site's, a skill's or a server task's address. Null for any other route. */
export function readAddress(route: string): Address | null {
	const url = new URL(route, 'http://localhost');
	const panel = url.searchParams.get('panel');
	const open = panel === 'history' || panel === 'details' ? panel : null;
	const m = url.pathname.match(/^\/(site|skill|server-task)\/([^/]+)(\/options)?$/);
	if (!m) return null;
	const word = m[1] as AddressWord;
	const id = decodeURIComponent(m[2]);
	const side: Address['side'] = m[3] ? 'options' : 'home';
	const home = `/${word}/${id}`;
	return { id, word, side, open, route: side === 'options' ? `${home}/options${open ? `?panel=${open}` : ''}` : home };
}
