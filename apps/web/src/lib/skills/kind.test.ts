// Where a skill opens and where it is listed, from the kind the server
// gives it. Every name is invented.
import { describe, expect, it } from 'vitest';
import { cameWithServer, inYours, isPlainSite, neverRuns, optionsOf, pageOf } from './kind';

const parts = (over: Record<string, unknown> = {}) =>
	({ kind: 'skill', schedule: null, watch: null, triggers: ['manual', 'message'], command: null, agent: null, ...over }) as Parameters<typeof isPlainSite>[0];

describe('the kind of a skill', () => {
	it('opens each kind at an address that says the word', () => {
		expect(pageOf({ ...parts({ kind: 'site' }), id: 'water-log' })).toBe('/site/water-log');
		expect(pageOf({ ...parts({ kind: 'skill' }), id: 'meeting-prep' })).toBe('/skill/meeting-prep');
		expect(pageOf({ ...parts({ kind: 'server_task' }), id: 'embedding-index' })).toBe('/server-task/embedding-index');
		expect(optionsOf({ ...parts({ kind: 'skill' }), id: 'packing-list' }, 'history')).toBe(
			'/skill/packing-list/options?panel=history'
		);
	});

	it('lists what you set up under Yours, and the skills that came with your server under Virtues', () => {
		const yours = (over: Record<string, unknown>) => ({ ...parts(over), origin: 'ai', archived_at: null }) as Parameters<typeof cameWithServer>[0];
		// Yours holds every kind you set up.
		expect(inYours(yours({ kind: 'site' }))).toBe(true);
		expect(inYours(yours({ kind: 'skill', schedule: '0 0 18 * * 0' }))).toBe(true);
		expect(inYours(yours({ kind: 'server_task' }))).toBe(true);
		expect(cameWithServer(yours({ kind: 'skill' }))).toBe(false);
		// What came with the server is under Virtues when it is a skill. Its tasks are in Settings.
		const shipped = (kind: string) => ({ ...yours({ kind }), origin: 'system' }) as Parameters<typeof cameWithServer>[0];
		expect(inYours(shipped('skill'))).toBe(false);
		expect(cameWithServer(shipped('skill'))).toBe(true);
		expect(cameWithServer(shipped('server_task'))).toBe(false);
		// What has finished is in neither list.
		expect(inYours({ ...yours({ kind: 'site' }), archived_at: '2026-11-01T09:00:00Z' })).toBe(false);
		expect(cameWithServer({ ...shipped('skill'), archived_at: '2026-11-01T09:00:00Z' })).toBe(false);
	});

	it('opens a skill that starts on a schedule on its own page', () => {
		const review = { ...parts({ kind: 'skill', schedule: '0 0 18 * * 0' }), id: 'week-in-review' };
		expect(pageOf(review)).toBe('/skill/week-in-review');
		expect(optionsOf(review)).toBe('/skill/week-in-review/options');
	});

	it('calls a site plain only when it has nothing to run', () => {
		expect(isPlainSite(parts({ kind: 'site' }))).toBe(true);
		expect(isPlainSite(parts({ kind: 'site', schedule: '0 0 6 * * *' }))).toBe(false);
		expect(isPlainSite(parts({ kind: 'site', agent: 'Add a glass.' }))).toBe(false);
		expect(isPlainSite(parts({ kind: 'site', command: ['refresh'] }))).toBe(false);
		expect(isPlainSite(parts({ kind: 'site', triggers: ['webhook'] }))).toBe(false);
		expect(isPlainSite(parts({ kind: 'skill' }))).toBe(false);
	});

	it('says nothing runs a skill only when it has text and no way to start', () => {
		expect(neverRuns(parts({ agent: 'Speak plainly.', triggers: [] }))).toBe(true);
		expect(neverRuns(parts({ agent: 'Speak plainly.' }))).toBe(false);
		expect(neverRuns(parts({ agent: 'Speak plainly.', triggers: ['tool'] }))).toBe(false);
		expect(neverRuns(parts({ agent: null, triggers: [] }))).toBe(false);
		expect(neverRuns(parts({ kind: 'site', agent: 'Add a glass.', triggers: [] }))).toBe(false);
	});
});
