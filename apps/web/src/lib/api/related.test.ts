// getRelated(): one GET to /api/related with the main item's route, through
// request(), and the routes the server sends back.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { getRelated } from './client';

afterEach(() => vi.unstubAllGlobals());

function stubFetch(body: unknown) {
	const calls: { url: string; init?: RequestInit }[] = [];
	vi.stubGlobal(
		'fetch',
		vi.fn(async (url: string, init?: RequestInit) => {
			calls.push({ url, init });
			return new Response(JSON.stringify(body), { status: 200, headers: { 'Content-Type': 'application/json' } });
		})
	);
	return calls;
}

describe('getRelated', () => {
	it('asks for the item by its route and returns the related routes', async () => {
		const calls = stubFetch({ routes: ['/page/pg_beds', '/chat/c_seeds'] });
		const related = await getRelated('/chat/c_plan');
		expect(related.routes).toEqual(['/page/pg_beds', '/chat/c_seeds']);
		expect(calls).toHaveLength(1);
		const url = new URL(calls[0].url, 'http://localhost');
		expect(url.pathname).toBe('/api/related');
		expect(url.searchParams.get('route')).toBe('/chat/c_plan');
	});

	it('passes the caller’s signal, so a newer main item can cancel the read', async () => {
		const calls = stubFetch({ routes: [] });
		const controller = new AbortController();
		await getRelated('/page/pg_beds', controller.signal);
		expect(calls[0].init?.signal).toBe(controller.signal);
	});
});
