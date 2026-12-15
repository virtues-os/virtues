// Where a skill opens, where it is listed and what it is called, from
// whether it has a view and whether it is the server's task. Every name is
// invented.
import { describe, expect, it } from 'vitest';
import { cameWithServer, hasView, inYours, isOff, isServerTask, neverRuns, nounOf, onlyShows, optionsOf, pageOf } from './kind';

const parts = (over: Record<string, unknown> = {}) =>
	({
		kind: 'skill',
		has_face: false,
		enabled: true,
		schedule: null,
		watch: null,
		triggers: ['manual', 'message'],
		command: null,
		agent: null,
		...over,
	}) as Parameters<typeof isOff>[0] & Parameters<typeof neverRuns>[0];

// What the server sends for a skill with a view: the view, and the kind
// it still calls `site`.
const viewed = (over: Record<string, unknown> = {}) => parts({ kind: 'site', has_face: true, ...over });

describe('what a skill is', () => {
	it('opens a skill at /skill, with or without a view, and a task at /server-task', () => {
		expect(pageOf({ ...viewed(), id: 'water-log' })).toBe('/skill/water-log');
		expect(pageOf({ ...parts(), id: 'meeting-prep' })).toBe('/skill/meeting-prep');
		expect(pageOf({ ...parts({ kind: 'server_task' }), id: 'embedding-index' })).toBe('/server-task/embedding-index');
		expect(optionsOf({ ...parts(), id: 'packing-list' }, 'history')).toBe('/skill/packing-list/options?panel=history');
		expect(optionsOf({ ...viewed(), id: 'water-log' })).toBe('/skill/water-log/options');
	});

	it('reads the view from the server\'s own fact, and a kind it does not know as a skill', () => {
		expect(hasView(viewed())).toBe(true);
		expect(hasView(parts())).toBe(false);
		// `has_view` is the fact's current name, and it wins where both are sent.
		expect(hasView(parts({ has_view: true }))).toBe(true);
		expect(hasView(viewed({ has_view: false }))).toBe(false);
		// A view decides nothing about the kind: the server sends both.
		expect(hasView(parts({ kind: 'site' }))).toBe(false);
		expect(isServerTask(parts({ kind: 'server_task' }))).toBe(true);
		expect(isServerTask(viewed())).toBe(false);
		expect(isServerTask(parts({ kind: 'something-new' }))).toBe(false);
	});

	it('calls it a skill unless it is the server\'s task', () => {
		expect(nounOf(viewed())).toBe('skill');
		expect(nounOf(parts())).toBe('skill');
		expect(nounOf(parts({ kind: 'server_task' }))).toBe('task');
	});

	it('lists what you set up under Yours, and the skills that came with your server under Virtues', () => {
		const yours = (over: Record<string, unknown>) => ({ ...parts(over), origin: 'ai', archived_at: null }) as Parameters<typeof cameWithServer>[0];
		// Yours holds everything you set up, a task included.
		expect(inYours(yours({ kind: 'site', has_face: true }))).toBe(true);
		expect(inYours(yours({ schedule: '0 0 18 * * 0' }))).toBe(true);
		expect(inYours(yours({ kind: 'server_task' }))).toBe(true);
		expect(cameWithServer(yours({}))).toBe(false);
		// What came with the server is under Virtues, with or without a view. Its tasks are in Settings.
		const shipped = (over: Record<string, unknown> = {}) => ({ ...yours(over), origin: 'system' }) as Parameters<typeof cameWithServer>[0];
		expect(inYours(shipped())).toBe(false);
		expect(cameWithServer(shipped())).toBe(true);
		expect(cameWithServer(shipped({ kind: 'site', has_face: true }))).toBe(true);
		expect(cameWithServer(shipped({ kind: 'server_task' }))).toBe(false);
		// What has finished is in neither list.
		expect(inYours({ ...yours({}), archived_at: '2026-11-01T09:00:00Z' })).toBe(false);
		expect(cameWithServer({ ...shipped(), archived_at: '2026-11-01T09:00:00Z' })).toBe(false);
	});

	it('says a skill only shows something when it has a view and nothing to run', () => {
		expect(onlyShows(viewed())).toBe(true);
		expect(onlyShows(viewed({ schedule: '0 0 6 * * *' }))).toBe(false);
		expect(onlyShows(viewed({ agent: 'Add a glass.' }))).toBe(false);
		expect(onlyShows(viewed({ command: ['refresh'] }))).toBe(false);
		expect(onlyShows(viewed({ triggers: ['webhook'] }))).toBe(false);
		expect(onlyShows(parts())).toBe(false);
	});

	it('counts a skill as off only when it has something to run', () => {
		expect(isOff(parts({ enabled: false }))).toBe(true);
		expect(isOff(viewed({ enabled: false, schedule: '0 0 6 * * *' }))).toBe(true);
		expect(isOff(viewed({ enabled: false }))).toBe(false);
		expect(isOff(parts())).toBe(false);
	});

	it('says nothing runs a skill only when it has text, no way to start and no view', () => {
		expect(neverRuns(parts({ agent: 'Speak plainly.', triggers: [] }))).toBe(true);
		expect(neverRuns(parts({ agent: 'Speak plainly.' }))).toBe(false);
		expect(neverRuns(parts({ agent: 'Speak plainly.', triggers: ['tool'] }))).toBe(false);
		expect(neverRuns(parts({ agent: null, triggers: [] }))).toBe(false);
		// A view keeps showing even when nothing starts the prompt.
		expect(neverRuns(viewed({ agent: 'Add a glass.', triggers: [] }))).toBe(false);
		expect(neverRuns(parts({ kind: 'server_task', agent: 'Sort the mail.', triggers: [] }))).toBe(false);
	});
});
