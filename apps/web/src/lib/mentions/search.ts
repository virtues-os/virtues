/**
 * The ref search behind every `@` list (`MentionList`): the page's `@`
 * menu, the chat composer's, and the pickers with a search box
 * (`RefPicker`).
 *
 * Your server is usually a network round trip away, so each answer is kept
 * for the session and reused:
 *
 * - An answer younger than `FRESH_MS` is used as it is, with no request.
 * - `instantRefs` answers on the same frame a key is typed: the kept answer
 *   for the query, or else the kept answer for the longest query the new
 *   one extends (`da` for `dav`), narrowed to the names that still match.
 *   The list then refines when the server's answer comes in.
 * - Two lists asking for the same query share one request. A request is
 *   cancelled only when every list waiting for it has stopped waiting.
 * - `warmRefs` asks for the empty query ahead of time, so the first `@`
 *   opens with rows.
 */

import { searchRefs, type RefSearchResult } from '$lib/api/client';
import { matchName } from './menu';

/** How many rows one answer holds. The same for every list, so they share answers. */
export const SEARCH_LIMIT = 30;
/** How long an answer is used without asking again. */
export const FRESH_MS = 60_000;
/** The most answers kept; the oldest go first. */
const KEPT_MAX = 200;

interface Answer {
	at: number;
	results: RefSearchResult[];
}

interface Pending {
	promise: Promise<RefSearchResult[]>;
	ctrl: AbortController;
	waiting: number;
}

const answers = new Map<string, Answer>();
const pending = new Map<string, Pending>();

/** `*` stands for every kind. */
function kindsKey(kinds?: string[]): string {
	return kinds?.length ? [...kinds].sort().join(',') : '*';
}

/** The search matches without regard to case, so `Da` and `da` share an answer. */
function keyOf(query: string, kinds?: string[]): string {
	return `${kindsKey(kinds)}|${query.toLowerCase()}`;
}

function keep(key: string, results: RefSearchResult[]) {
	answers.delete(key);
	answers.set(key, { at: Date.now(), results });
	while (answers.size > KEPT_MAX) answers.delete(answers.keys().next().value as string);
}

/** An answer to show at once, and whether it is fresh enough to need no request. */
export interface Instant {
	results: RefSearchResult[];
	fresh: boolean;
}

/**
 * What can be shown for `query` before the server answers: the kept answer
 * for it, or the kept answer for the longest query it extends, narrowed to
 * the names that still match. An answer for every kind serves a list that
 * asks for some. Null when nothing kept applies.
 */
export function instantRefs(query: string, opts: { kinds?: string[] } = {}): Instant | null {
	const { kinds } = opts;
	const exact = answers.get(keyOf(query, kinds));
	if (exact) return { results: exact.results, fresh: Date.now() - exact.at < FRESH_MS };

	const q = query.toLowerCase();
	const want = kindsKey(kinds);
	let best: { length: number; results: RefSearchResult[] } | null = null;
	for (const [key, answer] of answers) {
		const bar = key.indexOf('|');
		const k = key.slice(0, bar);
		const kept = key.slice(bar + 1);
		if (k !== want && k !== '*') continue;
		if (!q.startsWith(kept) || (best && kept.length <= best.length)) continue;
		best = { length: kept.length, results: answer.results };
	}
	if (!best) return null;
	const results = best.results.filter((r) => (!kinds || kinds.includes(r.entity_type)) && matchName(r.name, query) !== null);
	return { results, fresh: false };
}

function abortError(): Error {
	return new DOMException('The search was cancelled.', 'AbortError');
}

/**
 * The search's answer for `query`: a fresh kept answer at once, or the
 * request already on its way for it, or a new one. `kinds` keeps only those
 * entity types; a server too old to filter by kind is filtered here.
 */
export function searchRefsCached(query: string, opts: { kinds?: string[]; signal?: AbortSignal } = {}): Promise<RefSearchResult[]> {
	const { kinds, signal } = opts;
	if (signal?.aborted) return Promise.reject(abortError());
	const key = keyOf(query, kinds);
	const hit = answers.get(key);
	if (hit && Date.now() - hit.at < FRESH_MS) return Promise.resolve(hit.results);

	let entry = pending.get(key);
	if (!entry) {
		const ctrl = new AbortController();
		const promise = searchRefs(query, { kinds, limit: SEARCH_LIMIT, signal: ctrl.signal }).then((data) => {
			const results = kinds ? data.results.filter((r) => kinds.includes(r.entity_type)) : data.results;
			keep(key, results);
			return results;
		});
		const made: Pending = { promise, ctrl, waiting: 0 };
		const clear = () => {
			if (pending.get(key) === made) pending.delete(key);
		};
		promise.then(clear, clear);
		pending.set(key, made);
		entry = made;
	}

	const shared = entry;
	shared.waiting++;
	return new Promise<RefSearchResult[]>((resolve, reject) => {
		let settled = false;
		const leave = () => {
			settled = true;
			shared.waiting--;
			signal?.removeEventListener('abort', onAbort);
		};
		function onAbort() {
			if (settled) return;
			leave();
			if (shared.waiting === 0) {
				shared.ctrl.abort();
				if (pending.get(key) === shared) pending.delete(key);
			}
			reject(abortError());
		}
		signal?.addEventListener('abort', onAbort, { once: true });
		shared.promise.then(
			(results) => {
				if (settled) return;
				leave();
				resolve(results);
			},
			(e) => {
				if (settled) return;
				leave();
				reject(e);
			},
		);
	});
}

/** Ask for the empty query ahead of time, so the first `@` opens with rows. A failure is quiet: the list asks again. */
export function warmRefs(): void {
	searchRefsCached('').catch(() => {});
}

/** Forget every kept answer: after something new is made, and between tests. */
export function forgetRefs(): void {
	answers.clear();
	pending.clear();
}
