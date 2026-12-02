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
		expect(eventLine(event('edited', { person_id: null, project_id: 'nb_1', also_about: [] }))).toBe(
			'You changed its home and its links',
		);
		expect(eventLine(event('edited', { due_on: '2030-01-03', planned_at: null }))).toBe('You changed the due date and the planned time');
		// Events from before the planned time had its own name.
		expect(eventLine(event('edited', { due_at: null }))).toBe('You changed the planned time');
	});

	it('says who changed its status', () => {
		expect(eventLine(event('status', { to: 'done' }, 'assistant'))).toBe('The assistant finished it');
		expect(eventLine(event('status', { to: 'open' }))).toBe('You reopened it');
	});

	it('writes a note as its text', () => {
		expect(eventLine(event('note', { text: 'Asked the shop again.' }, 'assistant'))).toBe('Asked the shop again.');
	});
});
