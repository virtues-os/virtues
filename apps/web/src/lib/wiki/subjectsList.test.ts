import { describe, it, expect } from 'vitest';
import { byName, categoryLabel, isListKind, matchName, type SubjectRow } from './subjectsList';

function row(id: string, name: string): SubjectRow {
	return { id, name, detail: null, picture: null, page: true };
}

const PEOPLE = byName([
	row('person_3', 'Nick'),
	row('person_1', 'David Okafor'),
	row('person_2', 'ada Lindqvist'),
	row('person_4', 'Zoë Brandt'),
	row('person_5', 'Nick'),
]);

describe('the subjects beside a page', () => {
	it('are listed A to Z, case set aside', () => {
		expect(PEOPLE.map((r) => r.id)).toEqual(['person_2', 'person_1', 'person_3', 'person_5', 'person_4']);
	});

	it('narrow to the names that have every word, the ones that start with it first', () => {
		expect(matchName(PEOPLE, 'ok').map((r) => r.name)).toEqual(['David Okafor']);
		expect(matchName(PEOPLE, 'n').map((r) => r.name)).toEqual(['Nick', 'Nick', 'ada Lindqvist', 'Zoë Brandt']);
		expect(matchName(PEOPLE, 'david oka').map((r) => r.name)).toEqual(['David Okafor']);
	});

	it('find a name whatever its accents', () => {
		expect(matchName(PEOPLE, 'zoe').map((r) => r.name)).toEqual(['Zoë Brandt']);
	});

	it('show every row for an empty search', () => {
		expect(matchName(PEOPLE, '  ')).toHaveLength(5);
	});
});

describe('a category', () => {
	it('reads as a word in sentence case', () => {
		expect(categoryLabel('coffee_shop')).toBe('Coffee shop');
		expect(categoryLabel('FRIEND')).toBe('Friend');
		expect(categoryLabel('  ')).toBeNull();
		expect(categoryLabel(null)).toBeNull();
	});
});

describe('the kinds the list shows', () => {
	it('are the day and the four subjects', () => {
		expect(['day', 'person', 'place', 'org', 'object'].every(isListKind)).toBe(true);
		expect(isListKind('year')).toBe(false);
		expect(isListKind(undefined)).toBe(false);
	});
});
