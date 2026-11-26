import { describe, expect, it } from 'vitest';
import type { TaskEvent } from '$lib/api/client';
import { eventLine } from './history';

const event = (
	kind: TaskEvent['kind'],
	body: Record<string, unknown>,
	author: TaskEvent['author'] = 'owner',
): TaskEvent => ({
	id: 1,
	task_id: 'task_1',
	author,
	kind,
	body,
	chat_id: null,
	created_at: '2030-01-02T09:00:00Z',
});

describe('eventLine', () => {
	it('names each edited field once, with its own words', () => {
		expect(eventLine(event('edited', { person_id: null, thread_id: 'nb_1', also_about: [] }))).toBe(
			'You changed its home and its links',
		);
		expect(eventLine(event('edited', { due_on: '2030-01-03', due_at: null }))).toBe('You changed the date and the time');
	});

	it('says who handed a task over', () => {
		expect(eventLine(event('edited', { assignee: 'assistant' }))).toBe('You handed it to the assistant');
		expect(eventLine(event('status', { to: 'done' }, 'assistant'))).toBe('The assistant finished it');
	});

	it('says the assistant gave a task back, in its own words', () => {
		expect(eventLine(event('note', { text: 'It needs you at the library in person.', given_back: true }, 'assistant'))).toBe(
			'The assistant gave this back to you. It needs you at the library in person.',
		);
		expect(eventLine(event('note', { given_back: true }, 'assistant'))).toBe('The assistant gave this back to you');
		expect(eventLine(event('note', { text: 'Asked the shop again.' }, 'assistant'))).toBe('Asked the shop again.');
	});
});
