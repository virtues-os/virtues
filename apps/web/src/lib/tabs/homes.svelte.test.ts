import { describe, expect, it } from 'vitest';
import { parseRoute } from './registry';

/**
 * The Inbox and Projects each answer their own addresses, and Tasks opens the Inbox. A type that
 * is in `tabRegistry` but missing from `parseRoute`'s order falls back to a
 * new chat, so each home is routed here.
 */
describe("a skill's earlier address", () => {
	it('opens as the address the skill has today, so a tab already open for it is found', () => {
		expect(parseRoute('/site/water-log')).toMatchObject({ type: 'skill', entityId: 'water-log', normalizedRoute: '/skill/water-log' });
		expect(parseRoute('/skill/water-log')).toMatchObject({ type: 'skill', entityId: 'water-log', normalizedRoute: '/skill/water-log' });
	});
});

describe('the three homes route to their own tabs', () => {
	it('opens the Inbox in its five views, and in its List for a view it does not have', () => {
		expect(parseRoute('/inbox')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox' });
		expect(parseRoute('/inbox?view=letter')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox' });
		expect(parseRoute('/inbox?view=calendar')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox?view=calendar' });
		expect(parseRoute('/inbox?view=graph')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox?view=graph' });
	});

	it('keeps the tab in the address, beside the view when there is one', () => {
		expect(parseRoute('/inbox?filter=later')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox?filter=later' });
		expect(parseRoute('/inbox?filter=waiting')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox' });
		expect(parseRoute('/inbox?filter=soon')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox' });
		expect(parseRoute('/inbox?filter=tasks')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox' });
		expect(parseRoute('/inbox?view=table&filter=done')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox?view=table&filter=done' });
		expect(parseRoute('/inbox?filter=later&view=calendar')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox?view=calendar&filter=later' });
	});

	it('opens the old Timeline address in the Inbox Map', () => {
		expect(parseRoute('/timeline/2026-03-04')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox?view=map' });
	});

	it('opens a task page and the Projects page in List or Graph', () => {
		expect(parseRoute('/task/task_abc')).toMatchObject({ type: 'task', entityId: 'task_abc' });
		expect(parseRoute('/projects')).toMatchObject({ type: 'project', normalizedRoute: '/projects' });
		expect(parseRoute('/projects?view=graph')).toMatchObject({ type: 'project', normalizedRoute: '/projects?view=graph' });
	});
});
