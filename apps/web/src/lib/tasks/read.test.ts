import { describe, expect, it } from 'vitest';
import { readLines, readTask } from './read';

// A Wednesday morning, local time.
const NOW = new Date(2030, 0, 2, 9, 0);
const words = (input: string, marks: [number, number][]) => marks.map(([a, b]) => input.slice(a, b));

describe('readTask', () => {
	it('reads a day and a priority, and says where each sat', () => {
		const input = 'Pick up dry cleaning tomorrow, low priority';
		const read = readTask(input, {}, NOW);
		expect(read).toMatchObject({ title: 'Pick up dry cleaning', priority: 'low', due: { due_on: '2030-01-03', planned_at: null } });
		expect(words(input, read.marks)).toEqual(['tomorrow', 'low priority']);
	});

	it('reads a length in the middle and mends the commas', () => {
		const input = 'Call Nick about the tile, 30 min, friday';
		const read = readTask(input, {}, NOW);
		expect(read).toMatchObject({ title: 'Call Nick about the tile', minutes: 30, due: { due_on: '2030-01-04' } });
		expect(words(input, read.marks)).toEqual(['30 min', 'friday']);
	});

	it('reads hours and "an hour", and drops a dangling "for"', () => {
		expect(readTask('Paint the fence for 2 hours', {}, NOW)).toMatchObject({ title: 'Paint the fence', minutes: 120 });
		expect(readTask('Clean the garage for an hour', {}, NOW)).toMatchObject({ title: 'Clean the garage', minutes: 60 });
	});

	it('reads a planned time', () => {
		const read = readTask('Groceries tomorrow 5pm', {}, NOW);
		expect(read.due?.planned_at).toBe(new Date(2030, 0, 3, 17, 0).toISOString());
		expect(read.title).toBe('Groceries');
	});

	it('keeps the words of a property you picked yourself', () => {
		const read = readTask('Pick up dry cleaning tomorrow, low priority', { due: true }, NOW);
		expect(read).toMatchObject({ title: 'Pick up dry cleaning tomorrow', due: null, priority: 'low' });
	});

	it('leaves a title with nothing to read alone', () => {
		expect(readTask('Run 5 miles', {}, NOW)).toEqual({ title: 'Run 5 miles', due: null, priority: null, minutes: null, marks: [] });
	});
});

describe('readLines', () => {
	it('reads each line as its own task, with marks in the whole text', () => {
		const text = 'Buy tape tomorrow\n\nCall Nick about the tile, 30 min\n- Water the plants, low priority';
		const { lines, marks } = readLines(text, NOW);
		expect(lines.map((l) => l.read.title)).toEqual(['Buy tape', 'Call Nick about the tile', 'Water the plants']);
		expect(lines[0].read.due?.due_on).toBe('2030-01-03');
		expect(lines[1].read.minutes).toBe(30);
		expect(lines[2].read.priority).toBe('low');
		expect(marks.map(([s, e]) => text.slice(s, e))).toEqual(['tomorrow', '30 min', '-', 'low priority']);
	});

	it('skips empty lines and lines that are only a bullet', () => {
		expect(readLines('1. Mail the forms\n2. \n   \n[ ] Return the drill', NOW).lines.map((l) => l.read.title)).toEqual(['Mail the forms', 'Return the drill']);
	});
});
