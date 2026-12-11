// @vitest-environment happy-dom
/**
 * What this device remembers about Setup, one record per pairing: a new
 * pairing starts clean, what was done before pairing goes to the first one,
 * and Start over or forgetting the server drops every record.
 */

import { beforeEach, describe, expect, it } from 'vitest';
import { adoptUnpaired, dropLegacyMemory, forgetSetupMemory, joinedDone, readMemory, writeMemory } from './memory';

beforeEach(() => localStorage.clear());

describe('a record per pairing', () => {
	it('reads nothing for a pairing it has no record of', () => {
		writeMemory('dev-a', { ...readMemory('dev-a'), passed: ['mac'], continued: ['mac'] });
		expect(readMemory('dev-a').continued).toEqual(['mac']);
		expect(readMemory('dev-b')).toEqual({
			passed: [],
			continued: [],
			joined: false,
			joinedDone: false,
			replay: false,
			exportsAsked: {},
		});
	});

	it('gives the unpaired record to the first pairing, once', () => {
		writeMemory(null, { ...readMemory(null), passed: ['welcome'], replay: true });
		writeMemory('dev-a', { ...readMemory('dev-a'), passed: ['names'] });

		expect(adoptUnpaired('dev-a')).toMatchObject({ passed: ['names', 'welcome'], replay: true });
		expect(localStorage.getItem('virtues-setup:unpaired')).toBeNull();
		expect(adoptUnpaired('dev-a').passed).toEqual(['names', 'welcome']);
	});

	it('reads a damaged record as empty', () => {
		localStorage.setItem('virtues-setup:dev-a', '{not json');
		expect(readMemory('dev-a').passed).toEqual([]);
		localStorage.setItem('virtues-setup:dev-a', JSON.stringify({ passed: 'mac', exportsAsked: { chatgpt: 3 } }));
		expect(readMemory('dev-a')).toMatchObject({ passed: [], exportsAsked: {} });
	});
});

describe("the app's gate", () => {
	it('lets in only a joining device that finished its own step', () => {
		expect(joinedDone('dev-a')).toBe(false);
		writeMemory('dev-a', { ...readMemory('dev-a'), joined: true });
		expect(joinedDone('dev-a')).toBe(false);
		writeMemory('dev-a', { ...readMemory('dev-a'), joinedDone: true });
		expect(joinedDone('dev-a')).toBe(true);
		expect(joinedDone('dev-b')).toBe(false);
		expect(joinedDone(undefined)).toBe(false);
	});
});

describe('forgetting', () => {
	it("drops every pairing's record and the waiting Welcome answer, and nothing else", () => {
		writeMemory('dev-a', { ...readMemory('dev-a'), joinedDone: true });
		writeMemory(null, { ...readMemory(null), passed: ['welcome'] });
		localStorage.setItem('virtues-setup-start-with', 'days');
		localStorage.setItem('virtues-just-paired', 'true');

		forgetSetupMemory();
		expect(joinedDone('dev-a')).toBe(false);
		expect(readMemory(null).passed).toEqual([]);
		expect(localStorage.getItem('virtues-setup-start-with')).toBeNull();
		expect(localStorage.getItem('virtues-just-paired')).toBe('true');
	});

	it('drops the keys from before records were kept per pairing', () => {
		localStorage.setItem('virtues-setup-passed', '["mac"]');
		localStorage.setItem('virtues-setup-continued', '["mac"]');
		localStorage.setItem('virtues-setup-export-asked', '{}');
		dropLegacyMemory();
		expect(localStorage.length).toBe(0);
	});
});
