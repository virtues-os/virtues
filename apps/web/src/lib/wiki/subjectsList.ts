/**
 * What the list beside a wiki page can show, and the people, places,
 * organizations and objects in it, each by its name. Pure, so the order and
 * the search are tested without a server. The days are in daysList.ts.
 */

/** Each kind is also its pages' route: `/person/{id}`, `/day/day_{date}`. */
export type ListKind = 'day' | 'person' | 'place' | 'org' | 'object';
export type SubjectKind = Exclude<ListKind, 'day'>;

export const LIST_KINDS: readonly { kind: ListKind; label: string; search: string }[] = [
	{ kind: 'day', label: 'Days', search: 'Search your days, or type a date' },
	{ kind: 'person', label: 'People', search: 'Search people' },
	{ kind: 'place', label: 'Places', search: 'Search places' },
	{ kind: 'org', label: 'Organizations', search: 'Search organizations' },
	{ kind: 'object', label: 'Objects', search: 'Search objects' },
];

/** Whether a route's first part (`/person/…` → `person`) is a kind the list shows. */
export function isListKind(kind: string | null | undefined): kind is ListKind {
	return LIST_KINDS.some((k) => k.kind === kind);
}

export function kindLabel(kind: ListKind): string {
	return LIST_KINDS.find((k) => k.kind === kind)?.label ?? '';
}

export interface SubjectRow {
	id: string;
	name: string;
	/** What kind of person, place or organization it is, where your server knows. */
	detail: string | null;
	/** A person's picture as stored. */
	picture: string | null;
	/** False for an object with no page written yet: its row is quieter. */
	page: boolean;
}

/** A stored category as a reader sees it: "coffee_shop" → "Coffee shop". */
export function categoryLabel(raw: string | null | undefined): string | null {
	const words = raw?.replace(/[_-]+/g, ' ').trim();
	if (!words) return null;
	return words.charAt(0).toUpperCase() + words.slice(1).toLowerCase();
}

/**
 * The quiet word beside a subject's name, in the list and on its page: its
 * category, or nothing when that only repeats the name (a place called Home
 * whose category is home).
 */
export function subjectDetail(category: string | null | undefined, name: string): string | null {
	const label = categoryLabel(category);
	return label && fold(label) !== fold(name.trim()) ? label : null;
}

/** "1 mention", "12 mentions": how many of your records name a subject. */
export function mentions(count: number | null | undefined): string {
	const n = count ?? 0;
	return n === 0 ? 'No mentions' : n === 1 ? '1 mention' : `${n} mentions`;
}

/**
 * Rows that share a name, told apart. Each row's `alts` are the words that
 * could stand at its end in place of its detail, best first (a place's
 * address, then its category, then how often it is mentioned). Among rows
 * with one name, the detail becomes the first of those that differs for
 * every one of them. Where none does, a word would not tell them apart
 * either, so each keeps its own detail, as rows with a name of their own do.
 */
export function tellApart(rows: readonly (SubjectRow & { alts: (string | null)[] })[]): SubjectRow[] {
	const groups = new Map<string, number[]>();
	rows.forEach((r, i) => {
		const key = fold(r.name.trim());
		groups.set(key, [...(groups.get(key) ?? []), i]);
	});
	const details = rows.map((r) => r.detail);
	for (const members of groups.values()) {
		if (members.length < 2) continue;
		const longest = Math.max(...members.map((i) => rows[i].alts.length));
		let chosen = -1;
		for (let k = 0; k < longest && chosen < 0; k++) {
			const values = members.map((i) => rows[i].alts[k]);
			if (values.every((v) => v) && new Set(values.map((v) => fold(v!))).size === values.length) chosen = k;
		}
		if (chosen < 0) continue;
		for (const i of members) details[i] = rows[i].alts[chosen];
	}
	return rows.map(({ alts: _alts, ...r }, i) => ({ ...r, detail: details[i] }));
}

/** Case and accents set aside, so "cafe" finds "Café". */
function fold(text: string): string {
	return text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
}

const collator = new Intl.Collator(undefined, { sensitivity: 'base', numeric: true });

/** A to Z by name. */
export function byName(rows: readonly SubjectRow[]): SubjectRow[] {
	return [...rows].sort((a, b) => collator.compare(a.name, b.name) || a.id.localeCompare(b.id));
}

/**
 * The rows that have every word of `query` in their name or their detail
 * ("dentist", "coffee shop"), case and accents ignored. Names that start with
 * the first word come first, then the other names that have every word, then
 * the rows found through their detail, each A to Z as `rows` already is.
 */
export function matchName(rows: readonly SubjectRow[], query: string): SubjectRow[] {
	const words = fold(query).split(/\s+/).filter(Boolean);
	if (words.length === 0) return [...rows];
	const found = rows.filter((r) => {
		const text = `${fold(r.name)} ${fold(r.detail ?? '')}`;
		return words.every((w) => text.includes(w));
	});
	const inName = (r: SubjectRow) => words.every((w) => fold(r.name).includes(w));
	const starts = (r: SubjectRow) => inName(r) && fold(r.name).split(/\s+/).some((part) => part.startsWith(words[0]));
	return [...found.filter(starts), ...found.filter((r) => inName(r) && !starts(r)), ...found.filter((r) => !inName(r))];
}
