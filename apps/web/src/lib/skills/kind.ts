/**
 * What a skill is to the person who meets it, and whose it is.
 *
 * The app shows three words: a site, a task and a skill. A task is your
 * server's, and a prompt is a skill whether a chat or a schedule starts it.
 * The server says which, as `kind` (`derived_kind` in virtues-core/src/scheduler/skills.rs),
 * and the app reads it: the rule is not repeated here. The server ships this
 * app, so there is no older server that leaves the field out.
 *
 * Whose it is (`origin`) is a separate fact. A site can come with the
 * server, and you can set up a task.
 */
import type { Skill, SkillKind } from '$lib/api/client';
import { homeRoute, optionsRoute } from './routes';

type Parts = Pick<Skill, 'kind'>;

/**
 * Whether something other than a person starts it: a time, new data, or a
 * post from outside. Server tasks are grouped by it, and a site that starts
 * itself has a refresh to turn on and off.
 */
export function startsItself(a: Pick<Skill, 'schedule' | 'triggers'> & { watch?: Skill['watch'] }): boolean {
	return !!a.schedule?.trim() || !!a.watch || !!a.triggers?.includes('webhook');
}

/**
 * A site that only shows something: no refresh, no prompt and no program.
 * It has nothing to run, so nothing to turn on or off and no options worth a
 * side of its page. A chart of your sleep is one; a water log you add a
 * glass to from a chat is not, since it has a prompt.
 */
export function isPlainSite(a: Pick<Skill, 'kind' | 'schedule' | 'triggers' | 'agent' | 'command'> & { watch?: Skill['watch'] }): boolean {
	return a.kind === 'site' && !startsItself(a) && !a.agent?.trim() && !a.command?.length;
}

/**
 * A skill nothing starts (`trigger: never` in its file): its text is read by
 * another part of your server, such as how the assistant talks in a voice
 * conversation. It has no way to start, so there is nothing to run, switch
 * or schedule, and its page is the text.
 */
export function neverRuns(a: Pick<Skill, 'kind' | 'triggers' | 'agent'>): boolean {
	return a.kind === 'skill' && !!a.agent?.trim() && (a.triggers?.length ?? 0) === 0;
}

/** The word a person sees for each kind. */
export const KIND_WORD: Record<SkillKind, 'Site' | 'Task' | 'Skill'> = {
	site: 'Site',
	server_task: 'Task',
	skill: 'Skill',
};

/** Whether you set it up, or the assistant did for you, and it did not come with the server or an account. */
export const isYours = (a: Pick<Skill, 'origin'>) => a.origin === 'user' || a.origin === 'ai';

/**
 * Whether the Skills page lists it under Yours: anything you set up that is
 * still going, whatever its kind.
 */
export function inYours(a: Pick<Skill, 'origin' | 'archived_at'>): boolean {
	return isYours(a) && !a.archived_at;
}

/**
 * Whether the Skills page lists it under Virtues: a skill that came with
 * your server. The server's tasks are on the Server tasks page in Settings.
 */
export function cameWithServer(a: Parts & Pick<Skill, 'origin' | 'archived_at'>): boolean {
	return !isYours(a) && !a.archived_at && a.kind === 'skill';
}

type Addressed = Parts & Pick<Skill, 'id'>;

/** A skill's own page, where it opens: its view or what it made, with its options on the other side. */
export const pageOf = (a: Addressed) => homeRoute(a.id, a.kind);

/** The options side of that page, with Run history or Technical details open when asked. */
export const optionsOf = (a: Addressed, open?: 'history' | 'details') => optionsRoute(a.id, open, a.kind);
