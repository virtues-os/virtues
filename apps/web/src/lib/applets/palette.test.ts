import { describe, expect, it, vi, afterEach } from 'vitest';
import {
	appletDestination,
	appletGlyph,
	describeSchedule,
	describeTriggers,
	errorHeadline,
	failureReason,
	plainReason,
	limitsOf,
	relativeTime,
	runFix,
	runLine
} from './palette';

describe('describeSchedule', () => {
	it('reads daily and interval schedules as before', () => {
		expect(describeSchedule('0 */15 * * * *')).toBe('Every 15 min');
		expect(describeSchedule('0 0 7 * * *')).toBe('Daily at 7am');
		expect(describeSchedule('0 30 4 * * *')).toBe('Daily at 4:30am');
		expect(describeSchedule(null)).toBe('On demand');
	});

	it('reads weekly schedules in words', () => {
		expect(describeSchedule('0 0 18 * * 1')).toBe('Mondays at 6pm');
		expect(describeSchedule('0 0 17 * * FRI')).toBe('Fridays at 5pm');
		expect(describeSchedule('0 0 9 * * 1-5')).toBe('Weekdays at 9am');
		expect(describeSchedule('0 30 10 * * 0,6')).toBe('Weekends at 10:30am');
		expect(describeSchedule('0 0 8 * * 1,4')).toBe('Mondays and Thursdays at 8am');
		expect(describeSchedule('0 0 8 * * 1,3,5')).toBe('Mondays, Wednesdays and Fridays at 8am');
	});

	it('reads monthly schedules in words', () => {
		expect(describeSchedule('0 0 8 1 * *')).toBe('Monthly on the 1st at 8am');
		expect(describeSchedule('0 9 25 * *')).toBe('Monthly on the 25th at 9am');
		expect(describeSchedule('0 0 9 12 * *')).toBe('Monthly on the 12th at 9am');
		expect(describeSchedule('0 0 9 22 * *')).toBe('Monthly on the 22nd at 9am');
	});

	it('returns the cron unchanged for syntax it does not read', () => {
		expect(describeSchedule('0 0 8 * * 1#2')).toBe('0 0 8 * * 1#2');
		expect(describeSchedule('0 0 8 1,15 * *')).toBe('0 0 8 1,15 * *');
		expect(describeSchedule('0 0 8 1 6 *')).toBe('0 0 8 1 6 *');
	});
});

describe('describeTriggers', () => {
	const watch = (kind: 'new' | 'before' | 'after_end', minutes: number) => ({
		table: 'data_calendar_event',
		kind,
		minutes,
		label: 'calendar events'
	});

	it('says what data starts it, beside its schedule', () => {
		expect(describeTriggers({ schedule: null, watch: watch('new', 0) })).toBe('On new calendar events');
		expect(describeTriggers({ schedule: null, watch: watch('before', 30) })).toBe('30 min before calendar events');
		expect(describeTriggers({ schedule: null, watch: watch('after_end', 60) })).toBe('1h after calendar events end');
		expect(describeTriggers({ schedule: '0 0 7 * * *', watch: watch('new', 0) })).toBe(
			'Daily at 7am · On new calendar events'
		);
		expect(describeTriggers({ schedule: null, watch: null })).toBe('On demand');
	});
});

describe('relativeTime', () => {
	afterEach(() => vi.useRealTimers());

	it('reads future times forward instead of as "now"', () => {
		vi.useFakeTimers();
		vi.setSystemTime(new Date('2026-10-06T12:00:00Z'));
		expect(relativeTime('2026-10-06T15:00:00Z')).toBe('in 3h');
		expect(relativeTime('2026-10-06T12:20:00Z')).toBe('in 20m');
		expect(relativeTime('2026-10-07T12:00:00Z')).toBe('tomorrow');
		expect(relativeTime('2026-10-06T09:00:00Z')).toBe('3h ago');
		expect(relativeTime('2026-10-05T12:00:00Z')).toBe('yesterday');
	});
});

describe('limitsOf', () => {
	it('names the unit of every ceiling', () => {
		expect(
			limitsOf({ limits: { max_llm_cost: 0.5, max_llm_cost_per_day: 2, max_runs_per_day: 1, max_runs_per_hour: 6 } })
		).toEqual(['$0.50 a run', '$2.00 a day', '1 run a day', '6 runs an hour']);
	});

	it('is empty when nothing is set', () => {
		expect(limitsOf({})).toEqual([]);
		expect(limitsOf(null)).toEqual([]);
	});
});

describe('appletGlyph', () => {
	const a = (over: Record<string, unknown>) =>
		({ origin: 'user', has_face: false, config: {}, ...over }) as Parameters<typeof appletGlyph>[0];

	it('names where the work goes, as far as the server knows', () => {
		expect(appletGlyph(a({ origin: 'system' }))).toBe('settings');
		expect(appletGlyph(a({ origin: 'source', has_face: true }))).toBe('settings');
		expect(appletGlyph(a({ has_face: true, config: { chat_id: 'chat_1' } }))).toBe('dashboard');
		expect(appletGlyph(a({ config: { chat_id: 'chat_1' } }))).toBe('chats');
		expect(appletGlyph(a({}))).toBe('applets');
	});

	it('takes what the applet says it makes first', () => {
		expect(appletGlyph(a({ config: { delivers: { kind: 'page' }, chat_id: 'chat_1' } }))).toBe('pages');
		expect(appletGlyph(a({ config: { delivers: { kind: 'dashboard' } } }))).toBe('dashboard');
		expect(appletGlyph(a({ config: { delivers: { kind: 'text' } } }))).toBe('applets');
	});
});

describe('appletDestination', () => {
	const a = (over: Record<string, unknown>) =>
		({ origin: 'user', has_face: false, config: {}, ...over }) as Parameters<typeof appletDestination>[0];

	it('says where the work goes in the words the icon means', () => {
		expect(appletDestination(a({ config: { delivers: { kind: 'page', title: 'Morning Examen pages' } } }))).toBe(
			'Morning Examen pages'
		);
		expect(appletDestination(a({ config: { delivers: { kind: 'page' } } }))).toBe('Pages');
		expect(appletDestination(a({ origin: 'system' }))).toBe('-');
		expect(appletDestination(a({ has_face: true }))).toBe('Its dashboard');
		expect(appletDestination(a({ config: { chat_id: 'c' } }))).toBe('Its conversation');
		expect(appletDestination(a({}))).toBe('-');
	});
});

describe('plainReason', () => {
	it('says the kind of failure in a sentence', () => {
		expect(plainReason('failed to spawn action command: No such file or directory (os error 2)')).toBe("Its program couldn't start");
		expect(plainReason('action subprocess timed out after 310s')).toBe('It took too long and was stopped');
		expect(plainReason('subprocess exited with status exit status: 1')).toBe('Its program stopped with an error');
		expect(plainReason('HTTP client error: error sending request for url (https://api.example.com/v1)')).toBe("It couldn't reach a service it needs");
		expect(plainReason('External API error: 429 Too Many Requests')).toBe('A service it uses asked it to slow down');
		expect(plainReason('External API error: 503 Service Unavailable')).toBe('A service it uses had a problem');
		expect(plainReason('Database error: condition sql failed: column "steps" does not exist')).toBe('A query it runs has an error');
	});

	it('names a model call the server refused, ahead of the program error it caused', () => {
		expect(plainReason('subprocess exited with status 1: 403 {"error":{"code":"skill_model_undeclared"}}')).toBe(
			"Its program called a model its SKILL.md doesn't list"
		);
		expect(plainReason('subprocess exited with status 1: {"code":"skill_run_limit"}')).toBe('It reached its spending limit for one run');
	});

	it('puts an expired sign-in ahead of the failed request it caused', () => {
		expect(plainReason('HTTP error: 401 Unauthorized: error sending request')).toBe('An account it uses needs you to sign in again');
	});

	it('leaves an error it does not recognize alone', () => {
		expect(plainReason('Add OPENAI_API_KEY in Settings, under Keys.')).toBeNull();
	});
});

describe('failureReason', () => {
	it('keeps a sentence the server wrote for a person, without its period', () => {
		expect(failureReason('Add OPENAI_API_KEY in Settings, under Keys.\n  at run')).toBe('Add OPENAI_API_KEY in Settings, under Keys');
		expect(failureReason('action subprocess timed out after 310s')).toBe('It took too long and was stopped');
	});
});

describe('runLine', () => {
	const entry = (over: Record<string, unknown>) => ({ status: 'success', summary: null, error: null, occurrences: 1, ...over }) as never;

	it('says why a run failed in a sentence and counts nothing', () => {
		expect(runLine(entry({ status: 'error', error: 'action subprocess timed out after 310s' }))).toBe('It took too long and was stopped');
		expect(runLine(entry({ status: 'error' }))).toBe('It failed');
		expect(runLine(entry({ summary: 'Nothing new.', occurrences: 12 }))).toBe('Nothing new. (more than once)');
		expect(runLine(entry({ summary: 'Six glasses.', occurrences: 12 }))).not.toMatch(/\d+ times/);
	});
});

describe('errorHeadline', () => {
	it('keeps the reason and drops the trace', () => {
		expect(errorHeadline('Gmail is disconnected.\n  at sync (gmail.rs:42)')).toBe('Gmail is disconnected.');
		expect(errorHeadline('x'.repeat(200), 10)).toBe('xxxxxxxxx…');
	});
});

describe('runFix', () => {
	it('names the account to reconnect when the sign-in lapsed', () => {
		expect(runFix('Gmail is disconnected: the sign-in expired.')).toEqual({ label: 'Reconnect Gmail', href: '/sources' });
		expect(runFix('upstream said invalid_grant')).toEqual({ label: 'Reconnect', href: '/sources' });
	});
	it('leaves every other failure to Retry', () => {
		expect(runFix('The run ended without writing its page.')).toBeNull();
		expect(runFix('No backup drive is plugged in, so this box has the only copy of your data.')).toBeNull();
		expect(runFix(null)).toBeNull();
	});
});
