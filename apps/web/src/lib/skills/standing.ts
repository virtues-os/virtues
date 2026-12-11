/**
 * Where a skill stands, in words: whether it needs you and why, what fixes
 * it, and the line the Server tasks page writes under its name. A site's
 * Options and the Skills page use the same words, so the pages agree.
 *
 * A skill needs you when it's on and its last run failed, or a due run is
 * more than an hour late (`needsYou`). A late run is said as what happened
 * ("Hasn't run since yesterday at 6:00 AM"), never as being overdue.
 */
import type { Skill } from '$lib/api/client';
import { whenInWords } from '$lib/utils/dateUtils';
import { inYours, startsItself } from './kind';
import { describeTriggers, failureReason, runFix } from './palette';

/** How far past its due time a run can be before the skill needs you. */
const LATE_GRACE_MS = 60 * 60 * 1000;

/**
 * Whether a skill needs you now: it's on, and its last run failed or a due
 * run is more than an hour late. Stopping at a spending limit doesn't count:
 * the skill did what it was told.
 */
export function needsYou(skill: Skill, now = Date.now()): boolean {
	if (!skill.enabled || skill.archived_at) return false;
	return skill.last_run?.status === 'error' || isLate(skill, now);
}

/** Whether a run it was due to make is more than an hour late. */
export function isLate(skill: Skill, now = Date.now()): boolean {
	if (!skill.enabled || skill.archived_at) return false;
	return Boolean(skill.next_due_at && now - new Date(skill.next_due_at).getTime() > LATE_GRACE_MS);
}

export interface Trouble {
	/** `signin`: the run failed because an account's sign-in lapsed. */
	kind: 'failed' | 'signin' | 'late';
	/** What happened, without a subject or a final period. */
	text: string;
}

/** Why a skill needs you, or null when it doesn't. */
export function troubleOf(a: Skill, now = Date.now()): Trouble | null {
	if (!needsYou(a, now)) return null;
	const run = a.last_run;
	if (run?.status === 'error') {
		// Why it failed says more than when.
		const reason = run.error ? failureReason(run.error, 120) : null;
		const when = run.started_at ? ` ${whenInWords(run.started_at, now)}` : '';
		return { kind: fixOf(a) ? 'signin' : 'failed', text: reason ?? `Its last run didn't finish${when}` };
	}
	const last = run?.started_at;
	return { kind: 'late', text: last ? `Hasn't run since ${whenInWords(last, now)}` : "Hasn't run yet" };
}

/** What went wrong, in a sentence, or null when nothing did. */
export function problemOf(a: Skill, now = Date.now()): string | null {
	return troubleOf(a, now)?.text ?? null;
}

/** The fix when running again can't help: reconnecting an account whose sign-in lapsed. */
export function fixOf(a: Skill): { label: string; href: string } | null {
	return a.last_run?.status === 'error' ? runFix(a.last_run.error ?? null) : null;
}

/** Whether "Run now" can work. The server refuses it unless the skill lists the manual trigger. */
export function canRun(a: Skill): boolean {
	return a.enabled && !a.archived_at && a.triggers.includes('manual');
}

export type SkillAction = { kind: 'fix'; label: string; href: string } | { kind: 'run'; label: 'Retry' | 'Run now' };

/** The button beside a skill that needs you, or null when there is nothing to press. */
export function actionOf(a: Skill, now = Date.now()): SkillAction | null {
	const trouble = troubleOf(a, now);
	if (!trouble) return null;
	const fix = fixOf(a);
	if (fix) return { kind: 'fix', ...fix };
	if (!canRun(a)) return null;
	return { kind: 'run', label: trouble.kind === 'late' ? 'Run now' : 'Retry' };
}

/** A sentence ends in one period, even when the text it ends with brought its own. */
export function sentence(text: string): string {
	return /[.!?…]$/.test(text) ? text : `${text}.`;
}

/** The first line of what a run said, without the marks a heading or a list item starts with. */
function firstLine(text: string | null | undefined): string {
	const line = (text ?? '').split('\n').map((l) => l.trim()).find(Boolean) ?? '';
	return line.replace(/^(?:#+|[-*>])\s+/, '').replace(/\*\*/g, '');
}

/** The longest first line a card shows. A longer one is a paragraph, which the card would cut off. */
const CARD_LINE_MAX = 120;

/**
 * What a skill's latest run left, for the card of a skill with no page of
 * its own: the page it wrote, else the first line of what it said when
 * that is short enough to read as a line. Empty otherwise, and the card
 * says what the skill is for. The Inbox words a run the same two ways
 * (`new_skill_items` on the server).
 */
export function lastMade(a: Pick<Skill, 'last_success_page' | 'last_success_summary'>): string {
	if (a.last_success_page) return `Wrote ${a.last_success_page}`;
	const line = firstLine(a.last_success_summary);
	return line.length <= CARD_LINE_MAX ? line : '';
}

/**
 * The line under a skill's name: when it runs, then how its last run went.
 * "Daily at 7am. Ran today at 7:00 AM."
 */
export function skillLine(a: Skill, now = Date.now()): string {
	if (a.archived_at) return `Finished ${whenInWords(a.archived_at, now)}.`;
	if (!a.enabled) return 'Off.';
	return `${describeTriggers(a)}. ${lastRunLine(a, now)}`;
}

/**
 * How its last run went, in one sentence: what needs you, or what the run
 * did, or when the next one is. Its Options and its line on Server tasks say
 * the same. "Ran today at 7:00 AM."
 */
export function lastRunLine(a: Skill, now = Date.now()): string {
	const trouble = troubleOf(a, now);
	if (trouble) return sentence(trouble.text);
	const run = a.last_run;
	if (run?.status === 'running') return 'Running now.';
	if (run?.started_at) {
		const at = whenInWords(run.started_at, now);
		switch (run.status) {
			case 'error':
				return `Its last run didn't finish ${at}.`;
			case 'budget_exceeded':
				return `Stopped at its spending limit ${at}.`;
			case 'skipped':
				return `Checked ${at} and had nothing to do.`;
			case 'cancelled':
				return `Its last run was stopped ${at}.`;
			default:
				return `Ran ${at}.`;
		}
	}
	if (a.next_due_at && new Date(a.next_due_at).getTime() > now) {
		return `Next run ${whenInWords(a.next_due_at, now)}.`;
	}
	return "Hasn't run yet.";
}

/** The server's tasks that one connected account or device brought with it. */
export interface AccountTasks {
	kind: 'credential' | 'device';
	/** The credential's or the device's id. */
	id: string;
	tasks: Skill[];
}

export interface ServerTaskGroups {
	/** One entry per connected account or device, in the order first met. */
	accounts: AccountTasks[];
	/** The server's own tasks that start themselves. */
	server: Skill[];
	/** The server's own tasks that nothing starts: they run when asked. */
	whenAsked: Skill[];
	/** One-time ones that already ran, yours included. */
	finished: Skill[];
	/** Sites and skills of yours that need you. Your own tasks are in the groups above. */
	yoursNeedingYou: Skill[];
}

/**
 * The server's tasks that still run: what the Server tasks page lists. A
 * skill that starts on a schedule is on the Skills page.
 */
export function serverTasks(skills: Skill[]): Skill[] {
	return skills.filter((a) => !a.archived_at && a.kind === 'server_task');
}

/**
 * The groups the Server tasks page lists, each sorted by name. A task that
 * needs you stays in its group, so the list keeps its order when something
 * breaks.
 */
export function groupServerTasks(skills: Skill[], now = Date.now()): ServerTaskGroups {
	const byName = (list: Skill[]) => [...list].sort((a, b) => a.name.localeCompare(b.name));
	const accounts: AccountTasks[] = [];
	const own: Skill[] = [];
	for (const a of byName(serverTasks(skills))) {
		const id = a.credential_id ?? a.device_id;
		if (!id) {
			own.push(a);
			continue;
		}
		const kind = a.credential_id ? 'credential' : 'device';
		const group = accounts.find((g) => g.kind === kind && g.id === id);
		if (group) group.tasks.push(a);
		else accounts.push({ kind, id, tasks: [a] });
	}
	return {
		accounts,
		server: own.filter(startsItself),
		whenAsked: own.filter((a) => !startsItself(a)),
		finished: byName(skills.filter((a) => a.archived_at)),
		yoursNeedingYou: byName(skills.filter((a) => inYours(a) && a.kind !== 'server_task' && needsYou(a, now))),
	};
}

/** One skill's trouble as a clause with the skill as its subject. */
function clause(a: Skill, trouble: Trouble, now: number): string {
	switch (trouble.kind) {
		case 'signin': {
			const account = fixOf(a)?.label.replace(/^Reconnect\s*/, '') || 'its account';
			return `${a.name} needs you to reconnect ${account}`;
		}
		case 'failed':
			return `${a.name} didn't finish its last run`;
		case 'late': {
			const last = a.last_run?.started_at;
			return last ? `${a.name} hasn't run since ${whenInWords(last, now)}` : `${a.name} hasn't run yet`;
		}
	}
}

/** The sentence the Server tasks page opens with, and the one under it. */
export function skillsLead(skills: Skill[], now = Date.now()): { sentence: string; sub: string } {
	const living = skills.filter((a) => !a.archived_at);
	const needing = living
		.map((a) => ({ a, trouble: troubleOf(a, now) }))
		.filter((n): n is { a: Skill; trouble: Trouble } => n.trouble !== null)
		.sort((x, y) => x.a.name.localeCompare(y.a.name));
	const others = living.length > needing.length ? ' Everything else is running on schedule.' : '';

	if (needing.length === 0) {
		const last = living
			.filter((a) => a.last_run?.started_at)
			.reduce<Skill | null>((newest, a) => (!newest || a.last_run!.started_at! > newest.last_run!.started_at! ? a : newest), null);
		if (!last) {
			return living.length
				? { sentence: 'Everything is running on schedule.', sub: 'Nothing has run yet.' }
				: { sentence: 'Nothing runs on your server yet.', sub: 'Its tasks appear here once it has run one.' };
		}
		return {
			sentence: 'Everything is running on schedule.',
			sub: `The last run was ${last.name}, ${whenInWords(last.last_run!.started_at!, now)}.`,
		};
	}

	if (needing.length === 1) {
		const [{ a, trouble }] = needing;
		return { sentence: `${a.name} needs you.`, sub: `${clause(a, trouble, now)}.${others}` };
	}

	if (needing.length === 2) {
		const [x, y] = needing;
		return {
			sentence: `${x.a.name} and ${y.a.name} need you.`,
			sub: `${clause(x.a, x.trouble, now)}, and ${clause(y.a, y.trouble, now)}.${others}`,
		};
	}

	return { sentence: 'Some of what your server runs needs you.', sub: `Each one below says what happened.${others}` };
}
