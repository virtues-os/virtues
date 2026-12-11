// Where a skill stands, in words. Every skill, time and error here is invented.
import { describe, expect, it } from 'vitest';
import type { Skill } from '$lib/api/client';
import { whenInWords } from '$lib/utils/dateUtils';
import { actionOf, skillLine, skillsLead, groupServerTasks, lastMade, lastRunLine, needsYou, problemOf, troubleOf } from './standing';

const NOW = new Date('2026-10-06T12:00:00').getTime();
const at = (local: string) => new Date(local).toISOString();
const clock = (local: string) => new Date(local).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });

const skill = (over: Partial<Skill> = {}): Skill =>
	({
		id: 'tea-log',
		name: 'Morning examen',
		kind: 'skill',
		origin: 'user',
		schedule: '0 7 * * *',
		watch: null,
		enabled: true,
		archived_at: null,
		next_due_at: null,
		triggers: ['cron', 'manual'],
		last_run: { status: 'success', started_at: at('2026-10-06T07:00:00'), records_processed: null, error: null },
		...over,
	}) as Skill;

const failed = (error: string | null, over: Partial<Skill> = {}) =>
	skill({ last_run: { status: 'error', started_at: at('2026-10-06T06:00:00'), records_processed: null, error }, ...over });

describe('whenInWords', () => {
	it('says minutes up to an hour, then the day and the time', () => {
		expect(whenInWords(at('2026-10-06T11:56:00'), NOW)).toBe('4 minutes ago');
		expect(whenInWords(at('2026-10-06T12:20:00'), NOW)).toBe('in 20 minutes');
		expect(whenInWords(at('2026-10-06T07:00:00'), NOW)).toBe(`today at ${clock('2026-10-06T07:00:00')}`);
		expect(whenInWords(at('2026-10-05T23:00:00'), NOW)).toBe(`yesterday at ${clock('2026-10-05T23:00:00')}`);
		expect(whenInWords(at('2026-10-07T09:00:00'), NOW)).toMatch(/^tomorrow at /);
		expect(whenInWords(at('2026-10-02T09:00:00'), NOW)).toMatch(/^on \S+ at /);
		expect(whenInWords(at('2026-09-12T09:00:00'), NOW)).toMatch(/^on /);
		expect(whenInWords(at('2026-09-12T09:00:00'), NOW)).not.toMatch(/ at /);
	});
});

describe('needsYou', () => {
	const failedRun = { status: 'error', started_at: null, records_processed: null, error: 'x' } as Skill['last_run'];
	const bare = (over: Partial<Skill> = {}) => ({ id: 'tea-log', enabled: true, archived_at: null, next_due_at: null, ...over }) as Skill;

	it('is true for a failed last run and for a run more than an hour late', () => {
		expect(needsYou(bare({ last_run: failedRun }), NOW)).toBe(true);
		expect(needsYou(bare({ next_due_at: '2026-10-06T10:00:00' }), NOW)).toBe(true);
		expect(needsYou(bare({ next_due_at: '2026-10-06T11:30:00' }), NOW)).toBe(false);
	});

	it('leaves skills that are off or finished alone', () => {
		expect(needsYou(bare({ last_run: failedRun, enabled: false }), NOW)).toBe(false);
		expect(needsYou(bare({ last_run: failedRun, archived_at: '2026-10-01T00:00:00' }), NOW)).toBe(false);
	});
});

describe('lastRunLine', () => {
	const ran = (status: string) => ({ status, started_at: at('2026-10-06T07:00:00'), records_processed: null, error: null }) as Skill['last_run'];

	it('says what the last run did, and never "ran" for a run that did not', () => {
		const t = clock('2026-10-06T07:00:00');
		expect(lastRunLine(skill({ last_run: ran('success') }), NOW)).toBe(`Ran today at ${t}.`);
		expect(lastRunLine(skill({ last_run: ran('skipped') }), NOW)).toBe(`Checked today at ${t} and had nothing to do.`);
		expect(lastRunLine(skill({ last_run: ran('cancelled') }), NOW)).toBe(`Its last run was stopped today at ${t}.`);
		expect(lastRunLine(skill({ last_run: ran('budget_exceeded') }), NOW)).toBe(`Stopped at its spending limit today at ${t}.`);
		// Off, it does not need you, and a failed last run is still said.
		expect(lastRunLine(skill({ enabled: false, last_run: ran('error') }), NOW)).toBe(`Its last run didn't finish today at ${t}.`);
	});

	it('ends what needs you in one period, however the reason ended', () => {
		const cut = 'x'.repeat(130);
		const line = lastRunLine(skill({ last_run: { status: 'error', started_at: at('2026-10-06T06:00:00'), records_processed: null, error: cut } }), NOW);
		expect(line.endsWith('…')).toBe(true);
		expect(line.endsWith('….')).toBe(false);
	});
});

describe('troubleOf', () => {
	it("gives a failed run's own reason when it has one", () => {
		expect(problemOf(failed('The weather service did not answer'), NOW)).toBe('The weather service did not answer');
		expect(problemOf(failed('failed to spawn action command: No such file or directory (os error 2)'), NOW)).toBe("Its program couldn't start");
		expect(problemOf(failed(null), NOW)).toBe(`Its last run didn't finish today at ${clock('2026-10-06T06:00:00')}`);
	});

	it('tells a lapsed sign-in from other failures', () => {
		expect(troubleOf(failed('Gmail is disconnected'), NOW)?.kind).toBe('signin');
		expect(troubleOf(failed('timed out'), NOW)?.kind).toBe('failed');
	});

	it('says a late run as what happened, not as overdue', () => {
		const late = skill({ next_due_at: at('2026-10-06T10:00:00'), last_run: { status: 'success', started_at: at('2026-10-05T07:00:00'), records_processed: null, error: null } });
		expect(problemOf(late, NOW)).toBe(`Hasn't run since yesterday at ${clock('2026-10-05T07:00:00')}`);
		expect(problemOf(skill({ next_due_at: at('2026-10-06T10:00:00'), last_run: null }), NOW)).toBe("Hasn't run yet");
	});

	it('leaves a skill that is off, finished, or stopped at its limit alone', () => {
		expect(troubleOf(failed('timed out', { enabled: false }), NOW)).toBeNull();
		expect(troubleOf(failed('timed out', { archived_at: at('2026-10-01T09:00:00') }), NOW)).toBeNull();
		expect(troubleOf(skill({ last_run: { status: 'budget_exceeded', started_at: at('2026-10-06T07:00:00'), records_processed: null, error: null } }), NOW)).toBeNull();
	});
});

describe('actionOf', () => {
	it('offers Reconnect for a lapsed sign-in, Retry for a failure, Run now for a late run', () => {
		expect(actionOf(failed('Gmail is disconnected'), NOW)).toEqual({ kind: 'fix', label: 'Reconnect Gmail', href: '/sources' });
		expect(actionOf(failed('timed out'), NOW)).toEqual({ kind: 'run', label: 'Retry' });
		expect(actionOf(skill({ next_due_at: at('2026-10-06T10:00:00') }), NOW)).toEqual({ kind: 'run', label: 'Run now' });
	});

	it('offers nothing to run when the skill has no manual trigger', () => {
		expect(actionOf(failed('timed out', { triggers: ['cron'] }), NOW)).toBeNull();
	});

	it('offers nothing for a skill that is fine', () => {
		expect(actionOf(skill(), NOW)).toBeNull();
	});
});

describe('lastMade', () => {
	it('names the page a run wrote before what the run said', () => {
		expect(lastMade({ last_success_page: 'Ridge loop', last_success_summary: 'I wrote the page.' })).toBe('Wrote Ridge loop');
	});

	it('gives the first line of what the run said, without heading or list marks', () => {
		expect(lastMade({ last_success_summary: '\n## Three runs this week\n\n14 miles in all.' })).toBe('Three runs this week');
		expect(lastMade({ last_success_summary: '- **High tide** at 6:40' })).toBe('High tide at 6:40');
	});

	it('is empty when no run has left anything', () => {
		expect(lastMade({ last_success_page: null, last_success_summary: null })).toBe('');
		expect(lastMade({ last_success_summary: '  \n' })).toBe('');
	});

	it('is empty when the first line is a paragraph', () => {
		const paragraph = 'The ridge loop is open again after the storm, and the creek trail is still closed past the second bridge. '.repeat(2);
		expect(lastMade({ last_success_summary: paragraph })).toBe('');
		expect(lastMade({ last_success_summary: `Trails this week\n\n${paragraph}` })).toBe('Trails this week');
	});
});

describe('skillLine', () => {
	it('says when it runs, then how the last run went', () => {
		expect(skillLine(skill(), NOW)).toBe(`Daily at 7am. Ran today at ${clock('2026-10-06T07:00:00')}.`);
		expect(skillLine(failed('The weather service did not answer.'), NOW)).toBe('Daily at 7am. The weather service did not answer.');
		expect(skillLine(skill({ last_run: { status: 'running', started_at: at('2026-10-06T11:59:00'), records_processed: null, error: null } }), NOW)).toBe('Daily at 7am. Running now.');
	});

	it('gives the next run when it has never run', () => {
		const monthly = skill({ schedule: '0 9 25 * *', last_run: null, next_due_at: at('2026-10-25T09:00:00') });
		expect(skillLine(monthly, NOW)).toMatch(/\. Next run on .+\.$/);
		expect(skillLine(skill({ last_run: null }), NOW)).toBe("Daily at 7am. Hasn't run yet.");
	});

	it('says Off and Finished without a schedule', () => {
		expect(skillLine(skill({ enabled: false }), NOW)).toBe('Off.');
		expect(skillLine(skill({ archived_at: at('2026-10-06T07:05:00') }), NOW)).toBe(`Finished today at ${clock('2026-10-06T07:05:00')}.`);
	});
});

describe('groupServerTasks', () => {
	it('lists the server\'s tasks by account, and leaves skills and what you set up to their own pages', () => {
		const program = { command: ['run'], kind: 'server_task' as const };
		const groups = groupServerTasks(
			[
				skill({ id: 'a', name: 'Rent reminder' }),
				skill({ id: 'b', name: 'Garden watering', kind: 'site', ...failedRun('timed out') }),
				skill({ id: 'c', name: 'Backup', origin: 'system', schedule: '0 0 4 * * *', ...program }),
				skill({ id: 'd', name: 'Mail sync', origin: 'source', credential_id: 'cred_1', schedule: '0 */15 * * * *', ...program }),
				skill({ id: 'e', name: 'Calendar sync', origin: 'source', credential_id: 'cred_1', ...program, ...failedRun('timed out') }),
				skill({ id: 'f', name: 'Phone', origin: 'source', device_id: 'dev_1', schedule: null, triggers: ['webhook'], ...program }),
				skill({ id: 'g', name: 'Trip planner', kind: 'skill', origin: 'system', schedule: null }),
				skill({ id: 'h', name: 'Trip reminder', archived_at: at('2026-10-01T09:00:00') }),
				skill({ id: 'i', name: 'Chat import', origin: 'system', schedule: null, ...program }),
				skill({ id: 'j', name: 'Morning examen', origin: 'system' }),
			],
			NOW,
		);
		expect(groups.accounts.map((g) => [g.kind, g.id, g.tasks.map((a) => a.id)])).toEqual([
			['credential', 'cred_1', ['e', 'd']],
			['device', 'dev_1', ['f']],
		]);
		// A shipped skill that starts on a schedule is under Skills.
		expect(groups.server.map((a) => a.id)).toEqual(['c']);
		expect(groups.whenAsked.map((a) => a.id)).toEqual(['i']);
		expect(groups.finished.map((a) => a.id)).toEqual(['h']);
		expect(groups.yoursNeedingYou.map((a) => a.id)).toEqual(['b']);
	});
});

function failedRun(error: string): Partial<Skill> {
	return { last_run: { status: 'error', started_at: at('2026-10-06T06:00:00'), records_processed: null, error } };
}

describe('skillsLead', () => {
	const fine = skill({ id: 'a', name: 'Search index', origin: 'system', last_run: { status: 'success', started_at: at('2026-10-06T11:56:00'), records_processed: null, error: null } });

	it('names the last run when nothing needs you', () => {
		expect(skillsLead([fine, skill({ id: 'b' })], NOW)).toEqual({
			sentence: 'Everything is running on schedule.',
			sub: 'The last run was Search index, 4 minutes ago.',
		});
	});

	it('names one or two skills that need you, and why', () => {
		const garden = skill({ id: 'g', name: 'Garden watering', ...failedRun('timed out') });
		const invoices = skill({ id: 'i', name: 'Studio invoices', ...failedRun('Gmail is disconnected') });
		expect(skillsLead([garden, fine], NOW)).toEqual({
			sentence: 'Garden watering needs you.',
			sub: "Garden watering didn't finish its last run. Everything else is running on schedule.",
		});
		expect(skillsLead([invoices, garden, fine], NOW)).toEqual({
			sentence: 'Garden watering and Studio invoices need you.',
			sub: "Garden watering didn't finish its last run, and Studio invoices needs you to reconnect Gmail. Everything else is running on schedule.",
		});
	});

	it('stops naming them at three', () => {
		const three = ['A', 'B', 'C'].map((n) => skill({ id: n, name: n, ...failedRun('timed out') }));
		expect(skillsLead(three, NOW).sentence).toBe('Some of what your server runs needs you.');
		expect(skillsLead(three, NOW).sub).not.toMatch(/Everything else/);
	});
});
