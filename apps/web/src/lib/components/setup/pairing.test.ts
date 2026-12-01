import { describe, expect, it } from 'vitest';
import { pairError, servedFrom, splitPasted } from './pairing';

describe('splitPasted', () => {
	it('splits a line from virtues pair into address and code', () => {
		expect(splitPasted('  http://192.168.1.20:8000   123 456 ')).toEqual({
			address: 'http://192.168.1.20:8000',
			code: '123456',
		});
		expect(splitPasted('http://[fd00::5]:8000 123456')).toEqual({
			address: 'http://[fd00::5]:8000',
			code: '123456',
		});
	});

	it("takes the server id from the QR's address", () => {
		const id = 'ab'.repeat(32);
		expect(splitPasted(`http://${id.toUpperCase()}@192.168.1.20:8000   123 456`)).toEqual({
			address: 'http://192.168.1.20:8000',
			code: '123456',
			serverId: id,
		});
		// Anything else before an @ is left in the address.
		expect(splitPasted('http://nick@192.168.1.20:8000 123456')).toEqual({
			address: 'http://nick@192.168.1.20:8000',
			code: '123456',
		});
	});

	it('leaves an address alone, or a computer handoff', () => {
		expect(splitPasted('http://192.168.1.20:8000')).toBeNull();
		expect(splitPasted('{"v":1,"seed":"x","box_json":"{}"}')).toBeNull();
	});
});

describe('pairError', () => {
	const say = (raw: string) => pairError(raw, { address: 'http://192.168.1.20:8000', device: 'this Mac' });

	it('says an expired code is expired', () => {
		expect(say('pair failed: 401 Unauthorized — {"error":"invalid_or_expired_token"}').text).toMatch(
			/run virtues pair for a new one/,
		);
	});

	it('names the address without its scheme when the server is out of reach', () => {
		expect(say('error sending request: operation timed out').text).toMatch(/^This Mac couldn't reach 192\.168\.1\.20:8000/);
	});

	describe('after the relay was tried too', () => {
		const direct =
			'(direct: POST http://192.168.1.20:8000/api/pair/consume: error sending request: client error (Connect): tcp connect error: Operation timed out (os error 60))';

		it('says the server could not be reached at all, not only directly', () => {
			const r = say(`pair failed: couldn't reach the server through the relay (no answer in 20s) ${direct}`);
			expect(r.paired).toBe(false);
			expect(r.text).toBe(
				"This Mac couldn't reach your server. Check that it's on and connected to the internet, then scan the code again.",
			);
		});

		it('says an older server needs an update to pair from any network', () => {
			const r = say(
				`pair failed: the server doesn't take pairing through the relay (peer doesn't support any known protocol) ${direct}`,
			);
			expect(r.text).toBe(
				"This Mac couldn't reach 192.168.1.20:8000 directly. Make sure both are on the same network, or update your server to pair from any network.",
			);
		});

		it("words the server's own answer through the relay as it would directly", () => {
			const r = say(`pair failed: pair failed: 401 — {"error":"invalid_or_expired_token"} ${direct}`);
			expect(r.text).toMatch(/run virtues pair for a new one/);
		});
	});

	it('marks a local port clash as already paired', () => {
		const r = say('bind 127.0.0.1:7117: Address already in use (os error 48)');
		expect(r.paired).toBe(true);
	});

	it('falls back to a fresh code', () => {
		expect(say('something else').text).toMatch(/fresh code/);
	});

	it('says plainly when the server that answered is not the scanned one', () => {
		const r = say(
			"pair refused: the server at http://192.168.1.20:8000 isn't the server whose code you scanned (it answered with a different server id)",
		);
		expect(r.paired).toBe(false);
		expect(r.text).toBe(
			"The server that answered isn't the one whose code you scanned. Check that this Mac is on your server's network, then scan the code again.",
		);
	});

	describe('for the server an install put on this Mac', () => {
		const local = (raw: string) => pairError(raw, { address: 'http://127.0.0.1:8000', device: 'this Mac', local: true });

		it('never asks for a code the person never saw', () => {
			for (const raw of ['pair failed: 401 Unauthorized — {"error":"invalid_or_expired_token"}', 'something else']) {
				const r = local(raw);
				expect(r.text).not.toMatch(/virtues pair|six-digit|code your server printed/);
				expect(r.text).toMatch(/Try again/);
			}
		});

		it('says why codes are refused, and what to do', () => {
			expect(local('pair failed: 429 Too Many Requests — {"error":"too_many_attempts"}').text).toBe(
				'The server on this Mac is refusing codes for now, after too many wrong ones. Wait 30 minutes, then choose Try again.',
			);
			expect(local('tcp connect error: Connection refused (os error 61)').text).toMatch(/isn't answering yet/);
			expect(local('bind 127.0.0.1:7117: Address already in use (os error 48)').paired).toBe(true);
		});
	});
});

describe('servedFrom', () => {
	it('names the host a browser reached its server at', () => {
		expect(servedFrom('http://192.168.1.20:8000/onboarding/server', '')).toBe('192.168.1.20:8000');
		expect(servedFrom('https://virtues.local/onboarding', '')).toBe('virtues.local');
	});

	it("knows nothing in the app's own copy or on a loopback host", () => {
		expect(servedFrom('http://192.168.1.20:8000/onboarding', 'http://127.0.0.1:7117')).toBeNull();
		expect(servedFrom('virtues://localhost/onboarding', '')).toBeNull();
		expect(servedFrom('http://localhost:5173/onboarding', '')).toBeNull();
		expect(servedFrom('http://127.0.0.1:8000/onboarding', '')).toBeNull();
		expect(servedFrom('http://[::1]:8000/onboarding', '')).toBeNull();
		expect(servedFrom('not a url', '')).toBeNull();
	});
});
