import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { RefSearchResult } from '$lib/api/client';

const searchRefs = vi.fn();
vi.mock('$lib/api/client', () => ({ searchRefs: (...args: unknown[]) => searchRefs(...args) }));

const { FRESH_MS, SEARCH_LIMIT, forgetRefs, instantRefs, searchRefsCached, warmRefs } = await import('./search');

const ref = (entity_type: string, id: string, name: string): RefSearchResult => ({
	id,
	name,
	entity_type,
	icon: 'ri:file-line',
	url: `/${entity_type}/${id}`,
});

const people = [ref('person', 'p1', 'David Okafor'), ref('person', 'p2', 'Nick'), ref('page', 'g1', 'Dahlia bulbs')];

/** A request that answers when told to. */
function deferred() {
	let resolve!: (v: { results: RefSearchResult[] }) => void;
	let reject!: (e: unknown) => void;
	const promise = new Promise<{ results: RefSearchResult[] }>((res, rej) => {
		resolve = res;
		reject = rej;
	});
	return { promise, resolve, reject };
}

beforeEach(() => {
	forgetRefs();
	searchRefs.mockReset();
	vi.useFakeTimers();
});

afterEach(() => {
	vi.useRealTimers();
});

describe('the @ search cache', () => {
	it('answers a longer query at once from the answer to a shorter one, narrowed to the names that match', async () => {
		searchRefs.mockResolvedValueOnce({ results: people });
		await searchRefsCached('');
		expect(searchRefs).toHaveBeenCalledWith('', expect.objectContaining({ limit: SEARCH_LIMIT }));

		expect(instantRefs('da')).toEqual({ results: [people[0], people[2]], fresh: false });
		expect(instantRefs('DAV')?.results.map((r) => r.name)).toEqual(['David Okafor']);
		// Nothing kept applies to a query no kept one starts.
		forgetRefs();
		expect(instantRefs('da')).toBeNull();
	});

	it('prefers the longest kept query the new one extends', async () => {
		searchRefs.mockResolvedValueOnce({ results: people }).mockResolvedValueOnce({ results: [people[0]] });
		await searchRefsCached('');
		await searchRefsCached('d');
		// The answer to `d` had no Dahlia: the server knows best, so the narrowing keeps to it.
		expect(instantRefs('da')?.results.map((r) => r.name)).toEqual(['David Okafor']);
	});

	it('uses an answer as it is while it is fresh, then shows it and asks again', async () => {
		searchRefs.mockResolvedValue({ results: people });
		await searchRefsCached('ni');
		expect(instantRefs('ni')).toEqual({ results: people, fresh: true });
		await searchRefsCached('ni');
		expect(searchRefs).toHaveBeenCalledTimes(1);

		vi.advanceTimersByTime(FRESH_MS + 1);
		expect(instantRefs('ni')?.fresh).toBe(false);
		await searchRefsCached('ni');
		expect(searchRefs).toHaveBeenCalledTimes(2);
	});

	it('shares one request between lists asking for the same query, whatever its case', async () => {
		const call = deferred();
		searchRefs.mockReturnValueOnce(call.promise);
		const a = searchRefsCached('Nick');
		const b = searchRefsCached('nick');
		expect(searchRefs).toHaveBeenCalledTimes(1);
		call.resolve({ results: [people[1]] });
		await expect(a).resolves.toEqual([people[1]]);
		await expect(b).resolves.toEqual([people[1]]);
	});

	it('cancels a request only when every list waiting for it has stopped', async () => {
		const call = deferred();
		let signal: AbortSignal | undefined;
		searchRefs.mockImplementationOnce((_q: string, opts: { signal?: AbortSignal }) => {
			signal = opts.signal;
			return call.promise;
		});
		const first = new AbortController();
		const second = new AbortController();
		const a = searchRefsCached('ni', { signal: first.signal });
		const b = searchRefsCached('ni', { signal: second.signal });

		first.abort();
		await expect(a).rejects.toMatchObject({ name: 'AbortError' });
		expect(signal?.aborted).toBe(false);

		second.abort();
		await expect(b).rejects.toMatchObject({ name: 'AbortError' });
		expect(signal?.aborted).toBe(true);
		call.reject(new DOMException('aborted', 'AbortError'));

		// A cancelled request is not kept: the next list asks again.
		searchRefs.mockResolvedValueOnce({ results: [people[1]] });
		await expect(searchRefsCached('ni')).resolves.toEqual([people[1]]);
		expect(searchRefs).toHaveBeenCalledTimes(2);
	});

	it('keeps only the kinds asked for, and serves them from an answer for every kind', async () => {
		// A server too old to filter by kind sends every kind.
		searchRefs.mockResolvedValueOnce({ results: people });
		await expect(searchRefsCached('', { kinds: ['page'] })).resolves.toEqual([people[2]]);
		expect(searchRefs).toHaveBeenCalledWith('', expect.objectContaining({ kinds: ['page'] }));

		forgetRefs();
		searchRefs.mockResolvedValueOnce({ results: people });
		await searchRefsCached('');
		expect(instantRefs('d', { kinds: ['person'] })?.results.map((r) => r.name)).toEqual(['David Okafor']);
	});

	it('does not keep a failed answer, and warming swallows the failure', async () => {
		searchRefs.mockRejectedValueOnce(new Error('offline'));
		warmRefs();
		await vi.runAllTimersAsync();
		expect(instantRefs('')).toBeNull();
	});
});
