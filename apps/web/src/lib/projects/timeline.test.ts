import { describe, expect, it } from 'vitest';
import { timeGroups } from './timeline';

/** Wednesday, February 17, 2027, in the afternoon. */
const NOW = new Date(2027, 1, 17, 15, 0);
const row = (id: string, at: string) => ({ id, at });
const shape = (rows: { id: string; at: string }[]) =>
	timeGroups(rows, NOW).map((g) => [g.label, g.rows.map((r) => r.id).join(' ')]);

describe('timeGroups', () => {
	it('lists newest first, by this week, last week, the rest of the month and earlier months', () => {
		expect(
			shape([
				row('invite', '2027-02-03T09:00:00'),
				row('notes', '2027-02-16T18:00:00'),
				row('dry-run', '2027-02-12T17:30:00'),
				row('today', '2027-02-17T08:00:00'),
				row('january', '2027-01-20T10:00:00'),
				row('last-year', '2026-11-02T10:00:00'),
			]),
		).toEqual([
			['This week', 'today notes'],
			['Last week', 'dry-run'],
			['Earlier in February', 'invite'],
			['January', 'january'],
			['November 2026', 'last-year'],
		]);
	});

	it('starts the week on Monday', () => {
		expect(shape([row('monday', '2027-02-15T00:30:00'), row('sunday', '2027-02-14T23:30:00')])).toEqual([
			['This week', 'monday'],
			['Last week', 'sunday'],
		]);
	});

	it('names the month alone when no week of it is listed', () => {
		expect(shape([row('invite', '2027-02-03T09:00:00')])).toEqual([['February', 'invite']]);
	});

	it('puts what is still ahead first, soonest first', () => {
		expect(
			shape([
				row('conference', '2027-03-03T09:00:00'),
				row('tonight', '2027-02-17T20:00:00'),
				row('train', '2027-03-02T07:10:00'),
			]),
		).toEqual([
			['Coming up', 'train conference'],
			['This week', 'tonight'],
		]);
	});

	it('leaves out a row whose date cannot be read', () => {
		expect(shape([row('broken', ''), row('notes', '2027-02-16T18:00:00')])).toEqual([['This week', 'notes']]);
	});
});
