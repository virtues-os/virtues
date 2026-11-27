import { describe, expect, it } from 'vitest';
import type { Task } from '$lib/api/client';
import type { InboxItem } from './items';
import { composeLetter, inSentence, letterStamp, moreBeyond, type Letter, type LetterRange } from './letter';
import type { Question } from './questions';

// Tuesday, November 24, 2026, mid-morning.
const NOW = new Date(2026, 10, 24, 10, 0);

const THREADS: Record<string, string> = { move: 'Moving to the new apartment', bread: 'Learning to bake bread', blank: '', rosa: 'Rosa Street garden' };

function task(key: string, title: string, ring: 0 | 1 | 2 | 3, opts: { thread?: string; due?: string | null; ready?: boolean } = {}): InboxItem {
	return {
		key: `task:${key}`,
		kind: opts.ready ? 'needs' : 'task',
		ring,
		title,
		meta: '',
		threadId: opts.thread ?? null,
		task: { id: key, title, due_on: opts.due ?? null, status: opts.ready ? 'ready' : 'open' } as Task,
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

function letter(items: InboxItem[], range: LetterRange = 'day', now = NOW): Letter {
	return composeLetter({
		items,
		range,
		now,
		threadName: (id) => THREADS[id] ?? null,
		threadOrder: ['move', 'bread', 'blank'],
		// Only people, places and organizations: a thread's name is often a common word.
		names: (it) => (it.task?.person_id === 'p_rosa' ? ['Rosa Street'] : []),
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

	it('names threads in the lede only when they hold more than half the range', () => {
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

	it('says what is ready, what your server noticed, and its questions', () => {
		const l = letter([task('r', 'Weekly grocery prices', 0, { ready: true }), note('n', 'The movers come the morning after the dinner.', 1), question]);
		expect(said(l, 'today')).toEqual([
			'There is a new result for weekly grocery prices.',
			'Your server noticed that the movers come the morning after the dinner.',
			'Your server has a question about a place in Springfield. Is this where you work?',
		]);
		expect(l.parts[0].paras[2].ask?.key).toBe('ask:place:p1');
	});

	it('closes with what your server needs, in every range', () => {
		for (const range of ['day', 'week', 'month'] as const) {
			expect(said(letter([attention], range), 'server')).toEqual(['Your server has no backup.']);
			const second: InboxItem = { ...attention, key: 'attention:sync', title: 'Weather sync did not finish its last run' };
			expect(said(letter([attention, second], range), 'server')).toEqual(['A few things on your server need a look.']);
		}
	});

	it('leaves the week and later out of a day, and adds them as the range widens', () => {
		const items = [task('w', 'Return the ladder', 2, { due: '2026-11-26' }), task('t', 'Renew the library card', 2, { due: '2026-11-25' }), task('l', 'Fix the hallway door', 3)];
		expect(letter(items, 'day').parts).toEqual([]);
		expect(letter(items, 'day').lede).toBe('Nothing is set for today.');
		expect(said(letter(items, 'week'), 'week')).toEqual(['Tomorrow you plan to renew the library card. On Thursday you plan to return the ladder.']);
		expect(said(letter(items, 'month'), 'later')).toEqual(['With no date yet, you want to fix the hallway door.']);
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

describe('letterStamp and moreBeyond', () => {
	it('stamps the day, today through Sunday, and everything from today on', () => {
		expect(letterStamp('day', NOW)).toBe('Tuesday, November 24');
		expect(letterStamp('week', NOW)).toBe('Tuesday, November 24 to Sunday, November 29');
		expect(letterStamp('week', new Date(2026, 10, 29, 10, 0))).toBe('Sunday, November 29 to Monday, November 30');
		expect(letterStamp('month', NOW)).toBe('From Tuesday, November 24 on');
	});
	it('knows when a wider range holds more', () => {
		const later = [task('l', 'Fix the hallway door', 3)];
		expect(moreBeyond(later, 'day')).toBe(true);
		expect(moreBeyond(later, 'month')).toBe(false);
	});
});
