// Where a task stands, in the words of its details line. Every task is invented.
import { describe, expect, it } from 'vitest';
import type { Task } from '$lib/api/client';
import { lowerFirst, stateWord } from './standing';

const task = (over: Partial<Task> = {}): Task =>
	({ id: 'task_1', title: 'Return the two library books', assignee: 'owner', status: 'open', next_run_at: null, applet_id: null, ...over }) as Task;

const NOW = new Date('2026-11-18T12:00:00').getTime();

describe('stateWord', () => {
	it('says nothing more about your own open task, and names a closed one', () => {
		expect(stateWord(task(), NOW)).toBeNull();
		expect(stateWord(task({ status: 'done' }), NOW)).toBe('done');
		expect(stateWord(task({ status: 'dismissed' }), NOW)).toBe('put away');
	});

	it('says where the assistant has got to', () => {
		const asked = (over: Partial<Task>) => stateWord(task({ assignee: 'assistant', ...over }), NOW);
		expect(asked({ status: 'active' })).toBe('in progress');
		expect(asked({ status: 'ready' })).toBe('ready');
		expect(asked({})).toBe('not started yet');
		expect(asked({ next_run_at: new Date(NOW + 20_000).toISOString() })).toBe('starting');
		expect(asked({ next_run_at: new Date('2026-11-18T18:30:00').toISOString() })).toBe('starts today 6:30 PM');
		// A start that never came is not called queued.
		expect(asked({ next_run_at: new Date('2026-11-18T09:15:00').toISOString() })).toBe('not started yet');
	});

	it('leaves a task that repeats to its site until it has something new', () => {
		expect(stateWord(task({ assignee: 'assistant', applet_id: 'applet_user__review' }), NOW)).toBeNull();
		expect(stateWord(task({ assignee: 'assistant', applet_id: 'applet_user__review', status: 'ready' }), NOW)).toBe('new result');
	});

	it('lowers a label for the middle of the line', () => {
		expect(lowerFirst('Due Friday')).toBe('due Friday');
		expect(lowerFirst('Was due Mon, Nov 16')).toBe('was due Mon, Nov 16');
	});
});
