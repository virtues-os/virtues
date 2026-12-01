import { describe, expect, it } from 'vitest';
import type { Task, Waiting } from '$lib/api/client';
import type { InboxItem } from './items';
import { composeLetter, inSentence, letterStamp, type Letter } from './letter';
import type { Question } from './questions';

// Tuesday, November 24, 2026, mid-morning.
const NOW = new Date(2026, 10, 24, 10, 0);

const THREADS: Record<string, string> = { move: 'Moving to the new apartment', bread: 'Learning to bake bread', blank: '', rosa: 'Rosa Street garden' };

function task(key: string, title: string, ring: 0 | 1 | 2 | 3, opts: { thread?: string; due?: string | null } = {}): InboxItem {
	return {
		key: `task:${key}`,
		kind: 'task',
		ring,
		title,
		meta: '',
		threadId: opts.thread ?? null,
		task: { id: key, title, due_on: opts.due ?? null, status: 'open' } as Task,
	};
}

const note = (key: string, text: string, ring: 1 | 2 | 3): InboxItem => ({
	key: `note:${key}`,
	kind: 'insight',
	ring,
	title: 'Short title',
	meta: '',
	threadId: null,
	note: { key, kind: 'clash', text, subjects: [], about: '', when: '', action: '', action_route: '', until: '' },
});

const question: InboxItem = {
	key: 'ask:place:p1',
	kind: 'needs',
	ring: 0,
	title: 'Is this where you work?',
	meta: 'Springfield',
	threadId: null,
	question: { key: 'place:p1', text: 'Is this where you work?', about: 'Springfield', context: '', replies: [], typed: null } as unknown as Question,
};

const attention: InboxItem = {
	key: 'attention:backup',
	kind: 'needs',
	ring: 0,
	title: 'Your server has no backup',
	meta: 'Your server',
	threadId: null,
	attention: { key: 'backup', kind: 'backup', title: 'Your server has no backup', body: '', route: '/settings' },
};

const waiting = (key: string, kind: Waiting['kind'], who: string, title: string, occurred_at = '2026-11-24T09:00:00Z'): InboxItem => ({
	key: `waiting:${key}`,
	kind: 'needs',
	ring: 0,
	title,
	meta: who,
	threadId: null,
	waiting: { key, kind, who, title, occurred_at } as Waiting,
});

function letter(items: InboxItem[], now = NOW): Letter {
	return composeLetter({
		items,
		now,
		threadName: (id) => THREADS[id] ?? null,
		threadOrder: ['move', 'bread', 'blank'],
		// Only people, places and organizations: a thread's name is often a common word.
		names: (it) => (it.task?.person_id === 'p_rosa' ? ['Rosa Street'] : it.note?.subjects.includes('/person/p_david') ? ['David Okafor'] : []),
	});
}

/** A paragraph as the reader sees it. */
const said = (l: Letter, part: string) =>
	l.parts.find((p) => p.key === part)?.paras.map((p) => p.pieces.map((x) => x.text).join('')) ?? [];

describe('inSentence', () => {
	it('lowers the first letter of an ordinary title and drops a closing period', () => {
		expect(inSentence('Call the dentist.')).toBe('call the dentist');
	});
	it('keeps the capital of a word that looks like a name', () => {
		expect(inSentence('DMV appointment')).toBe('DMV appointment');
		expect(inSentence('iPhone backup')).toBe('iPhone backup');
		expect(inSentence('I should stretch')).toBe('I should stretch');
		expect(inSentence("Nick's birthday gift")).toBe("Nick's birthday gift");
		expect(inSentence('David Okafor dinner', ['David Okafor'])).toBe('David Okafor dinner');
		expect(inSentence('David Okafor dinner')).toBe('david Okafor dinner');
	});
	it('drops closing punctuation so the sentence ends once', () => {
		expect(inSentence('Buy milk!')).toBe('buy milk');
		expect(inSentence('Ask about the lease?')).toBe('ask about the lease');
	});
});

describe('composeLetter', () => {
	it('writes a short day as one sentence', () => {
		const l = letter([task('a', 'Call the dentist', 1), task('b', 'Measure the hallway trim', 1)]);
		expect(said(l, 'today')).toEqual(['Today you meant to call the dentist and measure the hallway trim.']);
	});

	it('ends a sentence once when a title has its own punctuation', () => {
		expect(said(letter([task('a', 'Buy milk!', 1)]), 'today')).toEqual(['Today you meant to buy milk.']);
	});

	it('keeps the capital of a name the task is tied to, and lowers a contraction', () => {
		const rosa = task('a', 'Rosa Street planting plan', 1);
		rosa.task!.person_id = 'p_rosa';
		expect(said(letter([rosa]), 'today')).toEqual(['Today you meant to Rosa Street planting plan.']);
		expect(inSentence("What's left for the move")).toBe("what's left for the move");
	});

	it('writes a thread with no name as an untitled thread', () => {
		const l = letter([
			task('a', 'Sand the frame', 1, { thread: 'blank' }),
			task('b', 'Prime the frame', 1, { thread: 'blank' }),
			task('c', 'Confirm the movers', 1, { thread: 'move' }),
			task('d', 'Pack the kitchen', 1, { thread: 'move' }),
		]);
		expect(said(l, 'today')).toEqual([
			'Today, for Moving to the new apartment, you meant to confirm the movers and pack the kitchen.',
			'For Untitled thread, you meant to sand the frame and prime the frame.',
		]);
	});

	it('names threads in the lede only when they hold more than half of the letter', () => {
		const mostly = letter([task('a', 'Confirm the movers', 1, { thread: 'move' }), task('b', 'Pack the kitchen', 1, { thread: 'move' }), task('c', 'Water the plants', 1)]);
		expect(mostly.lede).toBe('Today is mostly about Moving to the new apartment.');
		const half = letter([task('a', 'Confirm the movers', 1, { thread: 'move' }), task('b', 'Water the plants', 1)]);
		expect(half.lede).toBe('Here is what today holds.');
	});

	it('links every thing it names to its item', () => {
		const items = [task('a', 'Call the dentist', 1), task('b', 'Measure the hallway trim', 1)];
		const linked = letter(items).parts[0].paras[0].pieces.filter((p) => p.item).map((p) => p.item!.key);
		expect(linked).toEqual(['task:a', 'task:b']);
	});

	it('gives a longer day a sentence per thread, with the tasks in no thread last', () => {
		const l = letter([
			task('a', 'Water the plants', 1),
			task('b', 'Feed the starter', 1, { thread: 'bread' }),
			task('c', 'Confirm the movers', 1, { thread: 'move' }),
			task('d', 'Pack the kitchen', 1, { thread: 'move' }),
		]);
		expect(said(l, 'today')).toEqual([
			'Today, for Moving to the new apartment, you meant to confirm the movers and pack the kitchen.',
			'For Learning to bake bread, you meant to feed the starter.',
			'Apart from those, you meant to water the plants.',
		]);
		expect(l.lede).toBe('Today is mostly about Moving to the new apartment and Learning to bake bread.');
	});

	it('splits a long run into sentences of four', () => {
		const items = ['A one', 'B two', 'C three', 'D four', 'E five'].map((t, i) => task(String(i), t, 1));
		expect(said(letter(items), 'today')).toEqual(['Today you meant to a one, b two, c three and d four. You also meant to e five.']);
	});

	it('says what your server noticed, and its questions', () => {
		const l = letter([note('n', 'The movers come the morning after the dinner.', 1), question]);
		expect(said(l, 'today')).toEqual([
			'Your server noticed that the movers come the morning after the dinner.',
			'Your server has a question about a place in Springfield. Is this where you work?',
		]);
		expect(l.parts[0].paras[1].ask?.key).toBe('ask:place:p1');
	});

	it("keeps the capital of a name that starts your server's note", () => {
		const david = note('n', 'David Okafor replied about the lease.', 1);
		david.note!.subjects = ['/person/p_david'];
		const l = letter([david, note('m', 'The movers come at nine.', 1)]);
		expect(said(l, 'today')).toEqual(['Your server noticed that David Okafor replied about the lease. It also noticed that the movers come at nine.']);
	});

	it('ends a quoted request with a period, and dates an invite by how far ahead it is', () => {
		const l = letter([
			waiting('m1', 'message', 'Maya', 'Can you sign page two by Friday'),
			waiting('i1', 'invite', 'Nick', 'Lunch', new Date(2026, 10, 24, 13).toISOString()),
			waiting('i2', 'invite', 'Nick', 'Dinner', new Date(2026, 10, 25, 19).toISOString()),
			waiting('i3', 'invite', 'Nick', 'The party', new Date(2026, 11, 15, 19).toISOString()),
		]);
		expect(said(l, 'people')).toEqual([
			'Maya wrote “Can you sign page two by Friday.” Nick invited you to lunch today. Nick invited you to dinner tomorrow. Nick invited you to the party on Tuesday, December 15.',
		]);
	});

	it('writes the changes your server suggests as its own sentences', () => {
		const change: InboxItem = {
			key: 'change:s1',
			kind: 'insight',
			ring: 2,
			title: 'David replied about the lease, so add a task to answer him.',
			meta: '',
			threadId: null,
			change: { id: 's1', sentence: 'David replied about the lease, so add a task to answer him.' } as InboxItem['change'],
		};
		expect(said(letter([change]), 'today')).toEqual(['Your server has a suggestion. David replied about the lease, so add a task to answer him.']);
	});

	it('closes with what your server needs', () => {
		expect(said(letter([attention]), 'server')).toEqual(['Your server has no backup.']);
		const second: InboxItem = { ...attention, key: 'attention:sync', title: 'Weather sync did not finish its last run' };
		expect(said(letter([attention, second]), 'server')).toEqual(['A few things on your server need a look.']);
	});

	it('writes the people waiting on you in a part of their own, with their words', () => {
		const l = letter([
			task('a', 'Call the dentist', 1),
			waiting('m1', 'message', 'Maya', 'Does Sunday still work?'),
			waiting('e1', 'email', 'David Okafor', 'Re: Lease renewal.'),
			waiting('i1', 'invite', 'Nick', 'Board game night', new Date(2026, 10, 27, 19).toISOString()),
		]);
		expect(l.parts.map((p) => p.key)).toEqual(['today', 'people']);
		expect(said(l, 'people')).toEqual([
			'Maya wrote “Does Sunday still work?” David Okafor wrote back about lease renewal. Nick invited you to board game night on Friday.',
		]);
		const linked = l.parts[1].paras[0].pieces.filter((p) => p.item).map((p) => p.item!.key);
		expect(linked).toEqual(['waiting:m1', 'waiting:e1', 'waiting:i1']);
		expect(l.lede).toBe('Here is what today holds.');
	});

	it('never counts days or calls a task late', () => {
		const l = letter([task('a', 'Call the dentist', 1, { due: '2026-11-17' })]);
		const text = said(l, 'today').join(' ');
		expect(text).toBe('Today you meant to call the dentist.');
		expect(text).not.toMatch(/ago|late|overdue|\d/);
	});

	it('leaves out a task you asked to be reminded of later', () => {
		const hidden = { ...task('a', 'Call the dentist', 1), reminded: { until: NOW, label: 'Tomorrow' } };
		expect(letter([hidden]).parts).toEqual([]);
	});
});

describe('letterStamp', () => {
	it('stamps the day', () => {
		expect(letterStamp(NOW)).toBe('Tuesday, November 24');
	});
});
