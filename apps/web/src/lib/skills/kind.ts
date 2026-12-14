/**
 * What a skill is to the person who meets it, and whose it is.
 *
 * Everything the Skills page lists is a skill. Two facts decide how the app
 * treats one: whether it has a view, and whether it is one of your server's
 * tasks. The server sends a `kind` with each row (`derived_kind` in
 * virtues-core/src/scheduler/skills.rs), and the app reads it in one place,
 * `isServerTask`. Nothing else in the app reads `kind`.
 *
 * Whose it is (`origin`) is a separate fact. A skill with a view can come
 * with the server, and you can set up a task.
 */
import type { Skill } from '$lib/api/client';
import { homeRoute, optionsRoute } from './routes';

type Viewed = Pick<Skill, 'has_face' | 'has_view'>;
type Kinded = Pick<Skill, 'kind'>;

/**
 * Whether it has a view: its own screen, which its page opens to. A server
 * at API version 28 or above sends `has_view`. An older one sends only
 * `has_face`, the same fact under its earlier name.
 */
export const hasView = (a: Viewed): boolean => a.has_view ?? a.has_face;

/** Whether it is one of your server's tasks, which Settings lists. */
export const isServerTask = (a: Kinded): boolean => a.kind === 'server_task';

/**
 * Whether something other than a person starts it: a time, new data, or a
 * post from outside. Server tasks are grouped by it, and a skill with a view
 * that starts itself has a refresh to turn on and off.
 */
export function startsItself(a: Pick<Skill, 'schedule' | 'triggers'> & { watch?: Skill['watch'] }): boolean {
	return !!a.schedule?.trim() || !!a.watch || !!a.triggers?.includes('webhook');
}

/**
 * A skill that only shows something: a view, and no refresh, prompt or
 * program. It has nothing to run, so nothing to turn on or off and no
 * options worth a side of its page. A chart of your sleep is one. A water
 * log you add a glass to from a chat has a prompt, so it is not one.
 */
export function onlyShows(a: Viewed & Pick<Skill, 'schedule' | 'triggers' | 'agent' | 'command'> & { watch?: Skill['watch'] }): boolean {
	return hasView(a) && !startsItself(a) && !a.agent?.trim() && !a.command?.length;
}

/** Turned off, for one that has something to run. A skill that only shows something counts as on. */
export function isOff(a: Parameters<typeof onlyShows>[0] & Pick<Skill, 'enabled'>): boolean {
	return !a.enabled && !onlyShows(a);
}

/**
 * A skill nothing starts (`trigger: never` in its file): its text is read by
 * another part of your server, such as how the assistant talks in a voice
 * conversation. It has no way to start, so there is nothing to run, switch
 * or schedule, and its page is the text. One with a view keeps showing its
 * view, so it is not one of these.
 */
export function neverRuns(a: Viewed & Kinded & Pick<Skill, 'triggers' | 'agent'>): boolean {
	return !hasView(a) && !isServerTask(a) && !!a.agent?.trim() && (a.triggers?.length ?? 0) === 0;
}

/** The word for it where it is named or deleted: a task when it is your server's, a skill otherwise. */
export const nounOf = (a: Kinded): 'task' | 'skill' => (isServerTask(a) ? 'task' : 'skill');

/** Whether you set it up, or the assistant did for you, and it did not come with the server or an account. */
export const isYours = (a: Pick<Skill, 'origin'>) => a.origin === 'user' || a.origin === 'ai';

/**
 * Whether the Skills page lists it under Yours: anything you set up that is
 * still going, a task included.
 */
export function inYours(a: Pick<Skill, 'origin' | 'archived_at'>): boolean {
	return isYours(a) && !a.archived_at;
}

/**
 * Whether the Skills page lists it under Virtues: a skill that came with
 * your server, with or without a view. The server's tasks are on the Server
 * tasks page in Settings.
 */
export function cameWithServer(a: Kinded & Pick<Skill, 'origin' | 'archived_at'>): boolean {
	return !isYours(a) && !a.archived_at && !isServerTask(a);
}

type Addressed = Kinded & Pick<Skill, 'id'>;

/** A skill's own page, where it opens: its view or what it made, with its options on the other side. */
export const pageOf = (a: Addressed) => homeRoute(a.id, isServerTask(a));

/** The options side of that page, with Run history or Technical details open when asked. */
export const optionsOf = (a: Addressed, open?: 'history' | 'details') => optionsRoute(a.id, open, isServerTask(a));
