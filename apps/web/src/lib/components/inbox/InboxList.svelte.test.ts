/**
 * The Inbox's list draws each kind of row its own way. These check a
 * message, which reads sender first and then what they said, a task your
 * server suggests, which wears the star, and a task that repeats, which
 * says how often beside its reason.
 */

import { afterEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import type { Suggestion, Task, Waiting } from '$lib/api/client';
import { changeItem, waitingItem, type InboxItem, type ListSection } from '$lib/inbox/items';

// A row asks the stores it reads for nothing here; no server is running.
vi.stubGlobal('fetch', vi.fn(async () => new Response('null', { headers: { 'content-type': 'application/json' } })));

const { default: InboxList } = await import('./InboxList.svelte');

const message: Waiting = {
	key: 'message:c_run:m2',
	kind: 'message',
	who: 'Maya',
	person_id: null,
	sender: '+15125550101',
	title: 'Does Sunday still work?',
	occurred_at: '2026-03-12T09:00:00Z',
	project_id: null,
	why: 'She asked you a question.',
	brought: false,
	open_url: null,
	turns: [],
	preview: null,
	ended_at: null,
} as unknown as Waiting;

const suggested = {
	id: 's1',
	kind: 'task',
	sentence: 'Return the moving boxes',
	payload: { title: 'Return the moving boxes' },
	evidence: [],
	project_id: null,
	project_name: null,
} as unknown as Suggestion;

/** A task that repeats every day, as a row. */
const daily: InboxItem = {
	key: 'task:dog',
	kind: 'task',
	ring: 3,
	title: 'Walk the dog',
	meta: '',
	projectId: null,
	task: { id: 'dog', title: 'Walk the dog', status: 'open', due_on: null, planned_at: null, recur_every: 1, recur_unit: 'day', origin: 'owner' } as unknown as Task,
};

let mounted: ReturnType<typeof mount> | null = null;
afterEach(() => {
	if (mounted) void unmount(mounted);
	mounted = null;
	document.body.innerHTML = '';
});

function show(more: Record<string, unknown> = {}): HTMLElement {
	const rows = [waitingItem(message, new Set()), changeItem(suggested), daily];
	const sections: ListSection[] = [{ key: 'now', name: '', rows, total: rows.length }];
	const target = document.createElement('div');
	document.body.append(target);
	mounted = mount(InboxList, {
		target,
		props: { sections, folded: new Set<string>(), projectOf: () => null, projectById: () => null, onPick: () => {}, onProject: () => {}, ...more },
	});
	flushSync();
	return target;
}

describe('the Inbox list', () => {
	it('reads a message as its sender, then what they said', () => {
		const row = show().querySelector('[data-inbox-key="waiting:message:c_run:m2"]')!;
		const title = row.querySelector('.title')!;
		expect(title.querySelector('.who')?.textContent).toBe('Maya');
		expect(title.getAttribute('data-tip')).toBe('Maya: Does Sunday still work?');
		expect(title.textContent?.replace(/\s+/g, ' ').trim()).toBe('Maya Does Sunday still work?');
	});

	it('says how a task repeats beside its reason, and nothing for one that does not', () => {
		const list = show();
		expect(list.querySelector('[data-inbox-key="task:dog"] .again')?.textContent?.trim()).toBe('Every day');
		expect(list.querySelector('[data-inbox-key="change:s1"] .again')).toBeNull();
	});

	it('draws the check on a task you are finishing, before its row leaves', () => {
		const before = show();
		expect(before.querySelector('[data-inbox-key="task:dog"] [role="checkbox"]')?.getAttribute('aria-checked')).toBe('false');
		void unmount(mounted!);
		const list = show({ finishing: 'task:dog' });
		const row = list.querySelector('[data-inbox-key="task:dog"]');
		expect(row?.classList.contains('finishing')).toBe(true);
		expect(row?.querySelector('[role="checkbox"]')?.getAttribute('aria-checked')).toBe('true');
	});

	it('marks a task your server suggests with the star', () => {
		expect(changeItem(suggested).glyph).toBe('virtues:star');
		const row = show().querySelector('[data-inbox-key="change:s1"]')!;
		expect(row.querySelector('.title')?.classList.contains('from')).toBe(false);
	});
});
