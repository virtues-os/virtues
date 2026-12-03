import { describe, expect, it } from 'vitest';
import { parseRoute } from './registry';

/**
 * The Inbox and Projects each answer their own addresses, and Tasks opens the Inbox. A type that
 * is in `tabRegistry` but missing from `parseRoute`'s order falls back to a
 * new chat, so each home is routed here.
 */
describe('the three homes route to their own tabs', () => {
	it('opens the Inbox in its four views, and in its List for a view it does not have', () => {
		expect(parseRoute('/inbox')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox' });
		expect(parseRoute('/inbox?view=letter')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox' });
		expect(parseRoute('/inbox?view=calendar')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox?view=calendar' });
		expect(parseRoute('/inbox?view=graph')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox' });
	});

	it('keeps the List filter in the address, and drops it for another view', () => {
		expect(parseRoute('/inbox?filter=later')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox?filter=later' });
		expect(parseRoute('/inbox?filter=waiting')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox' });
		expect(parseRoute('/inbox?filter=soon')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox' });
		expect(parseRoute('/inbox?view=table&filter=done')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox?view=table' });
	});

	it('opens Tasks as the Inbox: All tasks, its views, and the old Timeline and week addresses in Map and Calendar', () => {
		expect(parseRoute('/tasks')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox?filter=tasks' });
		expect(parseRoute('/tasks?view=table')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox?view=table' });
		expect(parseRoute('/tasks?view=letter')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox?filter=tasks' });
		expect(parseRoute('/tasks?view=week')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox?view=calendar' });
		expect(parseRoute('/timeline/2026-03-04')).toMatchObject({ type: 'inbox', normalizedRoute: '/inbox?view=map' });
	});

	it('opens a task under Tasks and the Projects page in List or Graph', () => {
		expect(parseRoute('/task/task_abc')).toMatchObject({ type: 'task', entityId: 'task_abc' });
		expect(parseRoute('/projects')).toMatchObject({ type: 'project', normalizedRoute: '/projects' });
		expect(parseRoute('/projects?view=graph')).toMatchObject({ type: 'project', normalizedRoute: '/projects?view=graph' });
	});
});
