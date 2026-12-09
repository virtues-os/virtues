import { describe, expect, it } from 'vitest';
import { lookingAt } from './looking';

const tab = (over: Partial<Parameters<typeof lookingAt>[0] & object>) => ({
	type: 'task',
	entityId: 'task_1',
	label: 'Task',
	title: 'Order the cake',
	sessionChat: false,
	...over,
});

describe('lookingAt', () => {
	it('names a task by its kind and title', () => {
		expect(lookingAt(tab({}))).toEqual({ line: 'Looking at: task "Order the cake"', page: null });
	});

	it('sends a page with its id and title', () => {
		expect(lookingAt(tab({ type: 'page', entityId: 'page_trip', label: 'Page', title: 'Trip' }))).toEqual({
			line: 'Looking at: page "Trip"',
			page: { page_id: 'page_trip', page_title: 'Trip' },
		});
	});

	it("says the chat when it is the session's own", () => {
		expect(lookingAt(tab({ type: 'chat', sessionChat: true })).line).toBe('Looking at: the chat');
	});

	it('names a list by its title', () => {
		expect(lookingAt(tab({ type: 'inbox', entityId: undefined, label: 'Inbox', title: 'Inbox' })).line).toBe(
			'Looking at: Inbox',
		);
	});

	it('uses the word for kinds whose label is not it', () => {
		expect(lookingAt(tab({ type: 'org', label: 'Org', title: 'Okafor Bakery' })).line).toBe(
			'Looking at: organization "Okafor Bakery"',
		);
	});

	it('says nothing with no tab open', () => {
		expect(lookingAt(null)).toEqual({ line: null, page: null });
	});
});
