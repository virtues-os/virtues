// request(): identical GETs in flight share one fetch, each caller gets its own
// object, writes never share, and a GET without a signal gets a deadline.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiError, listSkills, prefetchGet, request } from './client';

afterEach(() => vi.unstubAllGlobals());

/** A fetch that answers `body` after a tick, recording every call. */
function stubFetch(status = 200, body: unknown = { n: 1 }) {
	const calls: { url: string; init?: RequestInit }[] = [];
	vi.stubGlobal(
		'fetch',
		vi.fn(async (url: string, init?: RequestInit) => {
			calls.push({ url, init });
			await new Promise((r) => setTimeout(r, 5));
			return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
		})
	);
	return calls;
}

describe('request', () => {
	it('shares one fetch between identical GETs in flight', async () => {
		const calls = stubFetch();
		const [a, b] = await Promise.all([request<{ n: number }>('/profile'), request<{ n: number }>('/profile')]);
		expect(calls).toHaveLength(1);
		expect(a).toEqual({ n: 1 });
		expect(b).toEqual({ n: 1 });
		a.n = 2;
		expect(b.n).toBe(1);
	});

	it('fetches again once the first GET has settled', async () => {
		const calls = stubFetch();
		await request('/profile');
		await request('/profile');
		expect(calls).toHaveLength(2);
	});

	it('never shares a write or a GET with its own signal or headers', async () => {
		const calls = stubFetch();
		await Promise.all([
			request('/profile', { method: 'PUT', body: '{}' }),
			request('/profile', { method: 'PUT', body: '{}' }),
			request('/profile', { signal: new AbortController().signal }),
			request('/profile', { headers: { 'X-Test': '1' } }),
			request('/profile'),
		]);
		expect(calls).toHaveLength(5);
	});

	it('gives a GET without a signal a deadline, and a write none', async () => {
		const calls = stubFetch();
		await request('/profile');
		await request('/profile', { method: 'POST', body: '{}' });
		expect(calls[0].init?.signal).toBeInstanceOf(AbortSignal);
		expect(calls[1].init?.signal).toBeUndefined();
	});

	it('throws the same ApiError to every caller sharing a failed GET', async () => {
		stubFetch(500, { error: 'box is unhappy' });
		const results = await Promise.allSettled([request('/profile'), request('/profile')]);
		for (const r of results) {
			expect(r.status).toBe('rejected');
			const e = (r as PromiseRejectedResult).reason;
			expect(e).toBeInstanceOf(ApiError);
			expect(e.status).toBe(500);
			expect(e.message).toBe('box is unhappy');
		}
	});
});

describe('prefetchGet', () => {
	it('hands its answer to every identical GET for five seconds, then forgets it', async () => {
		vi.useFakeTimers();
		try {
			const calls = stubFetch();
			prefetchGet('/wiki/day/2026-01-02');
			prefetchGet('/wiki/day/2026-01-02');
			expect(calls).toHaveLength(1);
			const first = request('/wiki/day/2026-01-02');
			await vi.advanceTimersByTimeAsync(10);
			expect(await first).toEqual({ n: 1 });
			await request('/wiki/day/2026-01-02');
			expect(calls).toHaveLength(1);
			await vi.advanceTimersByTimeAsync(5_000);
			const late = request('/wiki/day/2026-01-02');
			await vi.advanceTimersByTimeAsync(10);
			await late;
			expect(calls).toHaveLength(2);
		} finally {
			vi.useRealTimers();
		}
	});

	it('keeps a GET already in flight as the prefetch', async () => {
		const calls = stubFetch();
		const card = request('/wiki/person/person_b');
		prefetchGet('/wiki/person/person_b');
		await card;
		await request('/wiki/person/person_b');
		expect(calls).toHaveLength(1);
	});

	it('does not keep a failed answer', async () => {
		const calls = stubFetch(500, { error: 'no' });
		prefetchGet('/wiki/person/person_c');
		await expect(request('/wiki/person/person_c')).rejects.toBeInstanceOf(ApiError);
		await expect(request('/wiki/person/person_c')).rejects.toBeInstanceOf(ApiError);
		expect(calls).toHaveLength(2);
	});

	it('matches a GET by its query', async () => {
		const calls = stubFetch();
		prefetchGet('/notes?set_aside=true');
		await request('/notes', { query: { set_aside: 'true' } });
		expect(calls).toHaveLength(1);
	});

	it('is dropped by a write', async () => {
		const calls = stubFetch();
		prefetchGet('/wiki/person/person_a');
		await request('/wiki/person/person_a', { method: 'PUT', body: '{}' });
		await request('/wiki/person/person_a');
		expect(calls).toHaveLength(3);
	});
});

describe('listSkills', () => {
	it('returns the list a current server sends', async () => {
		stubFetch(200, [{ id: 'tea-log', name: 'Tea log' }]);
		await expect(listSkills()).resolves.toEqual([{ id: 'tea-log', name: 'Tea log' }]);
	});

	// A server from before this path listed skills answers it with the
	// composer menu, an object, and a 200.
	it('fails when the server answers with something that is not a list', async () => {
		stubFetch(200, { skills: [], create: null });
		await expect(listSkills()).rejects.toThrow(/older than this app/);
	});
});
