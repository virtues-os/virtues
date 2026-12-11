import { describe, expect, it } from 'vitest';
import { chartForm, looksForText, tasksShape, type GoalShape } from './shape';

// An invented day: Wednesday, February 17, 2027.
const NOW = new Date(2027, 1, 17, 10);

describe('the shape of a project\'s tasks', () => {
	it('is every task by the end date, drawn as a rise toward it', () => {
		const shape = tasksShape(14, '2027-03-03');
		expect(chartForm(shape)).toBe('toward');
		expect(looksForText(shape, NOW)).toBe('Your server looks for 14 tasks done by Mar 3.');
	});

	it('is the tasks done each week when there is no end date', () => {
		const shape = tasksShape(14, null);
		expect(chartForm(shape)).toBe('periods');
		expect(looksForText(shape, NOW)).toBe('Your server counts the tasks done each week.');
	});

	it('says it counts when there are no tasks yet to look for', () => {
		expect(looksForText(tasksShape(0, '2027-03-03'), NOW)).toBe('Your server counts the tasks done by Mar 3.');
	});
});

describe('a goal read back as a sentence', () => {
	const shape = (over: Partial<GoalShape>): GoalShape => ({ counted: 'reading sessions', kind: 'total', line: { at: 'least', value: 3, upper: null }, each: 'week', until: null, ...over });

	it('reads a count for each period until a date', () => {
		expect(looksForText(shape({ until: '2027-05-15' }), NOW)).toBe('Your server looks for 3 reading sessions each week until May 15.');
		expect(chartForm(shape({ until: '2027-05-15' }))).toBe('periods');
	});

	it('reads a ceiling and a range', () => {
		expect(looksForText(shape({ counted: 'spent eating out', line: { at: 'most', value: '$300', upper: null }, each: 'month' }), NOW)).toBe(
			'Your server looks for at most $300 spent eating out each month.',
		);
		expect(looksForText(shape({ counted: 'hours of sleep', line: { at: 'between', value: 7, upper: 9 }, each: 'day' }), NOW)).toBe(
			'Your server looks for 7 to 9 hours of sleep each day.',
		);
	});

	it('reads a level or a time of day', () => {
		expect(looksForText(shape({ counted: 'a weight', kind: 'reading', line: { at: 'most', value: '180 lb', upper: null }, each: null, until: '2027-06-01' }), NOW)).toBe(
			'Your server looks for a weight of at most 180 lb by Jun 1.',
		);
	});
});
