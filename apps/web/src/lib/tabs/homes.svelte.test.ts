import { describe, expect, it } from 'vitest';
import { parseRoute } from './registry';

/**
 * The Inbox, Tasks and Projects each answer their own addresses. A type that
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

	it('opens Tasks in its four views, and the old Timeline and week addresses in Map and Calendar', () => {
		expect(parseRoute('/tasks')).toMatchObject({ type: 'tasks', normalizedRoute: '/tasks' });
		expect(parseRoute('/tasks?view=table')).toMatchObject({ type: 'tasks', normalizedRoute: '/tasks?view=table' });
		expect(parseRoute('/tasks?view=letter')).toMatchObject({ type: 'tasks', normalizedRoute: '/tasks' });
		expect(parseRoute('/tasks?view=week')).toMatchObject({ type: 'tasks', normalizedRoute: '/tasks?view=calendar' });
		expect(parseRoute('/timeline/2026-03-04')).toMatchObject({ type: 'tasks', normalizedRoute: '/tasks?view=map' });
	});

	it('opens a task under Tasks and the Projects page in List or Graph', () => {
		expect(parseRoute('/task/task_abc')).toMatchObject({ type: 'task', entityId: 'task_abc' });
		expect(parseRoute('/projects')).toMatchObject({ type: 'project', normalizedRoute: '/projects' });
		expect(parseRoute('/projects?view=graph')).toMatchObject({ type: 'project', normalizedRoute: '/projects?view=graph' });
	});
});
