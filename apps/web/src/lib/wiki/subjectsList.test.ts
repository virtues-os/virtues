import { describe, it, expect } from 'vitest';
import { byName, categoryLabel, isListKind, matchName, mentions, subjectDetail, tellApart, type SubjectRow } from './subjectsList';

function row(id: string, name: string, detail: string | null = null): SubjectRow {
	return { id, name, detail, picture: null, page: true };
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

	it('find a row by its detail, after the names that have the words', () => {
		const rows = byName([row('p1', 'Nick', 'Dentist'), row('p2', 'Dent Avery'), row('p3', 'David Okafor', 'Friend')]);
		expect(matchName(rows, 'dent').map((r) => r.id)).toEqual(['p2', 'p1']);
		expect(matchName(rows, 'nick dentist').map((r) => r.id)).toEqual(['p1']);
		expect(matchName(rows, 'friend').map((r) => r.id)).toEqual(['p3']);
	});

	it('show every row for an empty search', () => {
		expect(matchName(PEOPLE, '  ')).toHaveLength(5);
	});
});

describe('rows that share a name', () => {
	const place = (id: string, name: string, alts: (string | null)[], detail: string | null = null) => ({ ...row(id, name, detail), alts });

	it('are told apart by the first word that differs for each', () => {
		const rows = tellApart([
			place('a', 'Home', ['12 Example Road', 'Home', mentions(40)]),
			place('b', 'Home', ['9 Sample Lane', 'Home', mentions(3)]),
			place('c', 'Studio North', ['1 Example Road', null, mentions(5)], 'Studio'),
		]);
		expect(rows.map((r) => r.detail)).toEqual(['12 Example Road', '9 Sample Lane', 'Studio']);
	});

	it('fall back to how often they are mentioned when nothing else differs', () => {
		const rows = tellApart([place('a', 'Café Rosa', [null, 'Cafe', mentions(1)]), place('b', 'cafe rosa', [null, 'Cafe', mentions(0)])]);
		expect(rows.map((r) => r.detail)).toEqual(['1 mention', 'No mentions']);
	});

	it('keep their own detail when nothing tells them apart', () => {
		const rows = tellApart([place('a', 'Home', [null, mentions(0)], 'House'), place('b', 'Home', [null, mentions(0)])]);
		expect(rows.map((r) => r.detail)).toEqual(['House', null]);
	});

	it('keep their own detail when the name is theirs alone', () => {
		expect(tellApart([place('a', 'Nick', ['Friend'], 'Friend')]).map((r) => r.detail)).toEqual(['Friend']);
	});
});

describe('a category', () => {
	it('reads as a word in sentence case', () => {
		expect(categoryLabel('coffee_shop')).toBe('Coffee shop');
		expect(categoryLabel('FRIEND')).toBe('Friend');
		expect(categoryLabel('  ')).toBeNull();
		expect(categoryLabel(null)).toBeNull();
	});

	it('is left out where it only repeats the name', () => {
		expect(subjectDetail('home', 'Home')).toBeNull();
		expect(subjectDetail('cafe', 'Café Rosa')).toBe('Cafe');
		expect(subjectDetail(null, 'Studio North')).toBeNull();
	});
});

describe('the kinds the list shows', () => {
	it('are the day and the four subjects', () => {
		expect(['day', 'person', 'place', 'org', 'object'].every(isListKind)).toBe(true);
		expect(isListKind('year')).toBe(false);
		expect(isListKind(undefined)).toBe(false);
	});
});
