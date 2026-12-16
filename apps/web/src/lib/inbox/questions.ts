/**
 * What your server asks you: something it cannot settle alone and you can
 * settle in one tap or one line. The Inbox lists these first.
 *
 * Today the only questions are about places your server cannot name. It
 * asks "Is this home?" and "Is this where you work?" for the places where
 * most of your time goes, and never assumes either. Any other place it asks
 * about only when the place passes a test over the last eight weeks: you
 * keep going back, you slept there on a trip (one place a trip), or you
 * marked a photo from there as a favorite (`reason`). A place you paid at,
 * or one the map names clearly, is named without a question. It names a
 * nearby place when one sits within 60 m.
 *
 * A question offers the named places close by to pick from, and a line for
 * your own words, which `typedMatch` checks against the places nearby. It
 * carries one visit and what else happened during it (`PlaceVisit`), so you
 * can tell where you were.
 *
 * `GET /api/timeline/places/review` returns one at a time, at most one new
 * a day, and `?more=1` the next one for "Name more places". An answer is written to the
 * place (`POST /api/timeline/places/:id/answer`), so a place is asked once.
 */
import { apiGet, apiSend } from '$lib/api/client';

/** A named place the map found near the place being asked about. */
export interface PlaceCandidate {
	name: string;
	meters: number;
	category: string;
	/** Where the map puts it. */
	lat: number;
	lon: number;
}

/** Why your server asks about a place (`place_review::Reason`). */
export interface PlaceReason {
	test: 'returns' | 'night' | 'favorite' | 'name';
	/** YYYY-MM-DD: for `returns` the first of the days, otherwise the latest. */
	day: string;
	/** For `returns`: on how many days. */
	days: number;
}

export interface PlaceQuestion {
	/** `home` asks "Is this home?", `work` asks "Is this where you work?", `place` asks what the place was. */
	ask: 'home' | 'work' | 'place';
	/** For `home` and `work`: you set it somewhere else, and this place has led since. */
	changed: boolean;
	id: string;
	latitude: number;
	longitude: number;
	hours: number;
	/** You slept there. */
	overnight: boolean;
	naming: {
		/** Named places within 60 m, nearest first. */
		candidates: PlaceCandidate[];
		/** The nearest hotel within 250 m. */
		lodging: PlaceCandidate | null;
		/** Named places within 300 m, nearest first: what a typed answer is checked against. */
		nearby?: PlaceCandidate[];
		/** Named hotels within 1 km, nearest first. */
		hotels?: PlaceCandidate[];
	};
	/** A match you already said was wrong. It is not offered again. */
	rejected_match: string | null;
	/** The place's name until it is answered, which is its city. */
	title: string;
	/** The day with the most time there, YYYY-MM-DD. */
	best_day: string | null;
	hours_a_week: number;
	nights_a_week: number;
	/** The last four weeks there, a day each, oldest first, ending today. An older server sends none. */
	days?: PlaceDay[];
	/** Which test made your server ask. An older server, or a Home or Work question that passed none, sends none. */
	reason?: PlaceReason | null;
	/** Where your phone was during its recent stays, `[lat, lon]`. */
	points?: [number, number][];
	/** A nearby place your calendar names during a stay. Offered first. */
	suggested?: string | null;
	/** One stay there and what else happened during it. An older server sends none. */
	visit?: PlaceVisit | null;
}

/** One stay at a place, with what else happened during it (`place_review::Visit`). */
export interface PlaceVisit {
	started_at: string;
	ended_at: string;
	/** The place's time zone, so the times read as they did there. */
	tz: string;
	/** In order of time. */
	clues: PlaceClue[];
}

/** One thing that happened during a visit. */
export interface PlaceClue {
	at: string;
	kind: 'paid' | 'event' | 'talked' | 'sent' | 'photos';
	/** The merchant, the event, the conversation's title, or who a message went to. */
	name?: string;
	/** Your message, for `sent`. */
	words?: string;
	cents?: number;
	currency?: string;
	/** For `photos`. */
	count?: number;
	favorites?: number;
}

/** One day at a place, in the place's own time. */
export interface PlaceDay {
	/** YYYY-MM-DD. */
	date: string;
	hours: number;
	/** The night before this morning was spent there. */
	slept: boolean;
}

export type PlaceAnswer =
	/** `person_id`: the place is that person's home ("Nick's place"). */
	| { kind: 'name'; name: string; category?: string | null; person_id?: string }
	| { kind: 'passing' }
	| { kind: 'not_this'; name: string }
	| { kind: 'home' | 'not_home' | 'work' | 'not_work' }
	/** "Keep this name": a name with a note in it stays as you typed it. */
	| { kind: 'keep_name' }
	/** "Not now": your server asks again in a week. */
	| { kind: 'later' };

/** One answer you can give with a tap. */
export interface Reply {
	label: string;
	answer: PlaceAnswer;
}

/** A named place you can pick as the answer, with a few words beside it. */
export interface PlacePick extends PlaceCandidate {
	note: string;
}

export interface Question {
	key: string;
	/** The question, as a sentence. */
	text: string;
	/** Where or what it is about, in a few words. */
	about: string;
	/** A fact that helps you answer it. */
	context: string;
	/** The yes and the no of a Home or Work question. */
	replies: Reply[];
	/** The named places to pick from, at most three. */
	picks: PlacePick[];
	/** The pick chosen at first: the place your calendar names, or the hotel after a night. */
	preselect: string | null;
	/** Set when the answer can be a name you type. */
	typed: { label: string } | null;
	/** "Not important" is offered. Never after a night away. */
	passing: boolean;
	/** The words the line for your own starts with: the name you gave, when it is the question. */
	prefill: string;
	/** "Keep this name" is offered. */
	keep: boolean;
	/** "Someone's home" is offered: you pick whose, and the place is named for them. */
	someone: boolean;
	place: PlaceQuestion;
}

/** A named place counts as a guess only from this close. Further out it was usually a neighbor. */
const GUESS_M = 60;
/** The most named places offered as picks for one question. */
const MAX_PICKS = 3;

const about = (n: number, unit: string) => {
	const r = Math.round(n);
	return n < 1 ? `Less than ${unit === 'hour' ? 'an' : 'a'} ${unit}` : `About ${r} ${unit}${r === 1 ? '' : 's'}`;
};

/** How far a place is, in a few characters: "40 m", "1.2 km". */
export function distance(m: number): string {
	return m < 1000 ? `${Math.max(10, Math.round(m / 10) * 10)} m` : `${(m / 1000).toFixed(1)} km`;
}

/** The question your server asks about a place, with what to pick from. */
export function placeQuestion(q: PlaceQuestion): Question {
	const base = { key: `place:${q.id}`, about: q.title, place: q, picks: [], preselect: null, passing: false, prefill: '', keep: false, someone: false };
	const yesNo = (yes: PlaceAnswer, no: PlaceAnswer): Reply[] => [
		{ label: 'Yes', answer: yes },
		{ label: 'No', answer: no },
	];
	if (q.ask === 'home') {
		return {
			...base,
			text: q.changed ? 'Is this your home now?' : 'Is this home?',
			context: `${about(q.nights_a_week, 'night')} a week there`,
			replies: yesNo({ kind: 'home' }, { kind: 'not_home' }),
			typed: null,
		};
	}
	if (q.ask === 'work') {
		return {
			...base,
			text: q.changed ? 'Is this where you work now?' : 'Is this where you work?',
			context: `${about(q.hours_a_week, 'hour')} a week there`,
			replies: yesNo({ kind: 'work' }, { kind: 'not_work' }),
			typed: null,
		};
	}
	const ok = (c: PlaceCandidate) => c.name !== q.rejected_match;
	const picks: PlacePick[] = [];
	const add = (c: PlaceCandidate | null | undefined, note: string) => {
		if (c && ok(c) && picks.length < MAX_PICKS && !picks.some((p) => p.name === c.name)) picks.push({ ...c, note });
	};
	let preselect: string | null = null;
	if (q.reason?.test === 'name') {
		for (const c of [...q.naming.candidates, ...(q.naming.lodging ? [q.naming.lodging] : [])]) add(c, distance(c.meters));
		return {
			...base,
			text: 'Is this the right name?',
			context: `You named it “${q.title}”`,
			replies: [],
			picks,
			typed: { label: 'Its name' },
			prefill: q.title,
			keep: true,
		};
	}
	if (q.overnight) {
		const hotel = q.naming.lodging;
		if (hotel && ok(hotel) && hotel.meters <= GUESS_M) preselect = hotel.name;
		add(hotel, hotel ? distance(hotel.meters) : '');
		for (const h of q.naming.hotels ?? []) add(h, distance(h.meters));
		return {
			...base,
			// Your server already knows where you were. What it doesn't know is whose place it was.
			text: 'Whose place were you at?',
			context: `${about(q.hours, 'hour')} there`,
			replies: [],
			picks,
			preselect,
			typed: { label: picks.length ? 'Somewhere else? Say it your way' : 'Where you stayed, in your words' },
			someone: true,
		};
	}
	const fromCalendar = q.suggested ? q.naming.candidates.find((c) => c.name === q.suggested && ok(c)) : undefined;
	if (fromCalendar) {
		preselect = fromCalendar.name;
		add(fromCalendar, 'On your calendar');
	}
	for (const c of q.naming.candidates) add(c, distance(c.meters));
	return {
		...base,
		text: 'What was this place?',
		context: fromCalendar ? `Your calendar says ${fromCalendar.name}` : `${about(q.hours, 'hour')} there`,
		replies: [],
		picks,
		preselect,
		typed: { label: picks.length ? 'Somewhere else? Say it your way' : 'Say it your way' },
		passing: true,
		someone: true,
	};
}

/** Words that say where something is, not what it is: "the place by work". */
const FILLER = new Set(
	'the a an at by near next to on in of my our your with and from that this there place spot one shop store across behind beside opposite street road corner work home'.split(' '),
);
const wordsOf = (s: string) =>
	s
		.normalize('NFD')
		.replace(/\p{M}/gu, '')
		.toLowerCase()
		.split(/[^\p{L}\p{N}]+/u)
		.filter(Boolean);

/** Two names are the same words, whatever their case, accents and punctuation. */
export const sameWords = (a: string, b: string) => wordsOf(a).join(' ') === wordsOf(b).join(' ');

/**
 * The named place your own words most likely mean, among the places near the
 * one asked about: the one sharing the most words with them, nearest first.
 * "the bagel place by work" finds "Corner Bakery & Bagels". Words that say
 * where rather than what ("the", "by", "work") are left out, and a word of
 * four letters or more also matches the start of a longer one. Words that
 * are a place's whole name find that place. Null when nothing shares a word.
 */
export function typedMatch<T extends { name: string; meters: number }>(text: string, places: T[]): T | null {
	const said = wordsOf(text).filter((w) => w.length >= 3 && !FILLER.has(w));
	if (!said.length) return null;
	let best: { place: T; score: number } | null = null;
	for (const p of places) {
		const name = wordsOf(p.name);
		if (sameWords(p.name, text)) return p;
		const score = said.filter((w) => name.some((n) => n === w || (w.length >= 4 && (n.startsWith(w) || w.startsWith(n)) && n.length >= 4))).length;
		if (score > 0 && (!best || score > best.score || (score === best.score && p.meters < best.place.meters))) best = { place: p, score };
	}
	return best?.place ?? null;
}

/** Every named place the map has near the one asked about, nearest first, each once. */
export function placesNear(q: PlaceQuestion): PlaceCandidate[] {
	const all = [...q.naming.candidates, ...(q.naming.nearby ?? []), ...(q.naming.hotels ?? []), ...(q.naming.lodging ? [q.naming.lodging] : [])];
	const seen = new Set<string>();
	return all
		.filter((c) => c.name !== q.rejected_match)
		.sort((a, b) => a.meters - b.meters)
		.filter((c) => !seen.has(c.name) && !!seen.add(c.name));
}

/** `tz` when the browser knows it, else the browser's own zone. */
const zone = (tz: string) => {
	try {
		new Intl.DateTimeFormat('en-US', { timeZone: tz });
		return tz;
	} catch {
		return undefined;
	}
};

/** A time of day where the place is: "2:10", and "pm". */
function clock(iso: string, tz: string): { time: string; period: string } {
	const parts = new Intl.DateTimeFormat('en-US', { hour: 'numeric', minute: '2-digit', timeZone: zone(tz) }).formatToParts(new Date(iso));
	const get = (t: string) => parts.find((p) => p.type === t)?.value ?? '';
	return { time: `${get('hour')}:${get('minute')}`, period: get('dayPeriod').toLowerCase() };
}

const weekday = (iso: string, tz: string) => new Intl.DateTimeFormat('en-US', { weekday: 'long', timeZone: zone(tz) }).format(new Date(iso));
const dayOf = (iso: string, tz: string) => new Intl.DateTimeFormat('en-US', { weekday: 'long', month: 'short', day: 'numeric', timeZone: zone(tz) }).format(new Date(iso));

/** When a visit was, where the place is: "Saturday, Oct 18 · 2:10 – 4:40 pm". */
export function visitWhen(v: PlaceVisit): string {
	const [a, b] = [clock(v.started_at, v.tz), clock(v.ended_at, v.tz)];
	const [dayA, dayB] = [dayOf(v.started_at, v.tz), dayOf(v.ended_at, v.tz)];
	if (dayA !== dayB) return `${dayA}, ${a.time} ${a.period} – ${dayB}, ${b.time} ${b.period}`;
	return a.period === b.period ? `${dayA} · ${a.time} – ${b.time} ${b.period}` : `${dayA} · ${a.time} ${a.period} – ${b.time} ${b.period}`;
}

/** The visit's day, YYYY-MM-DD where the place is, and its name: "Saturday". */
export function visitDay(v: PlaceVisit): { date: string; name: string } {
	const date = new Intl.DateTimeFormat('en-CA', { year: 'numeric', month: '2-digit', day: '2-digit', timeZone: zone(v.tz) }).format(new Date(v.started_at));
	return { date, name: weekday(v.started_at, v.tz) };
}

/** "That afternoon": the part of the day the visit began in, or "That night" for one past midnight. */
export function visitPart(v: PlaceVisit): string {
	if (dayOf(v.started_at, v.tz) !== dayOf(v.ended_at, v.tz)) return 'That night';
	const hour = Number(new Intl.DateTimeFormat('en-US', { hour: 'numeric', hourCycle: 'h23', timeZone: zone(v.tz) }).format(new Date(v.started_at)));
	return hour < 12 ? 'That morning' : hour < 17 ? 'That afternoon' : hour < 21 ? 'That evening' : 'That night';
}

/** A clue's time of day where the place is: "2:24". */
export const clueTime = (iso: string, tz: string) => clock(iso, tz).time;

/** A sentence ending in its own mark is not given a second one. */
const sentence = (s: string) => (/[.!?…”"]$/.test(s.trim()) ? s.trim() : `${s.trim()}.`);

function money(cents: number, currency: string): string {
	try {
		return new Intl.NumberFormat('en-US', { style: 'currency', currency }).format(cents / 100);
	} catch {
		return `${(cents / 100).toFixed(2)} ${currency}`;
	}
}

/** One clue as a sentence: "Paid $6.40 at Corner Bakery." */
export function clueLine(c: PlaceClue): string {
	switch (c.kind) {
		case 'paid':
			return sentence(`Paid ${money(c.cents ?? 0, c.currency ?? 'USD')} at ${c.name ?? 'a shop'}`);
		case 'event':
			return sentence(`On your calendar: ${c.name ?? ''}`);
		case 'talked':
			return sentence(`A conversation: ${c.name ?? ''}`);
		case 'sent':
			return c.name ? `Messaged ${c.name.split(/\s+/)[0]}: “${c.words ?? ''}”` : `You wrote: “${c.words ?? ''}”`;
		case 'photos': {
			const n = c.count ?? 0;
			const fav = c.favorites ?? 0;
			if (n === 1) return fav ? 'Took a photo you kept as a favorite.' : 'Took a photo.';
			const kept = fav === 1 ? ' You kept one as a favorite.' : fav > 1 ? ` You kept ${fav} as favorites.` : '';
			return `Took ${n} photos.${kept}`;
		}
	}
}

const dayWords = (iso: string) => new Date(`${iso}T12:00:00`).toLocaleDateString('en-US', { month: 'short', day: 'numeric' });

/** Why your server asks, as a sentence: "You've been here on 6 days since Oct 3." */
export function reasonLine(r: PlaceReason | null | undefined): string | null {
	if (!r) return null;
	switch (r.test) {
		case 'returns':
			return `You've been here on ${r.days} days since ${dayWords(r.day)}.`;
		case 'night':
			return `You spent the night here on ${dayWords(r.day)}.`;
		case 'favorite':
			return `You took a favorite photo here on ${dayWords(r.day)}.`;
		case 'name':
			return null;
	}
}

/** The questions to show now, or with `more` the next one past the limit ("Name more places"). */
export async function fetchPlaceQuestions(more = false): Promise<PlaceQuestion[]> {
	return (await apiGet<{ questions: PlaceQuestion[] }>(`/timeline/places/review${more ? '?more=true' : ''}`)).questions;
}

export function sendPlaceAnswer(id: string, answer: PlaceAnswer): Promise<unknown> {
	return apiSend('POST', `/timeline/places/${encodeURIComponent(id)}/answer`, answer);
}
