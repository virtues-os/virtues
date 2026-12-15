import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Pin } from '$lib/api/client';

vi.mock('$lib/api/client', () => ({
	listPins: vi.fn(async () => []),
	createPin: vi.fn(),
	deletePin: vi.fn(),
	reorderPins: vi.fn(),
}));

const { pinsStore, pinIsAt } = await import('./pins.svelte');

const pin = (id: string, url: string): Pin => ({ id, url, label: null, icon: null, sort_order: 0, pinned_at: '2026-01-05T09:00:00Z', color: null });

describe('finding the pin for a page', () => {
	beforeEach(() => {
		pinsStore.pins = [];
	});

	it("counts a skill's page pinned under the address it had before", () => {
		pinsStore.pins = [pin('pin_1', '/site/water-log')];
		expect(pinsStore.isPinned('/skill/water-log')).toBe(true);
		expect(pinsStore.getByUrl('/skill/water-log')?.id).toBe('pin_1');
		// The other side of its page, and another skill, are not that pin.
		expect(pinsStore.isPinned('/skill/water-log/options')).toBe(false);
		expect(pinsStore.isPinned('/skill/tides')).toBe(false);
	});

	it('prefers the pin at the exact address when both are kept', () => {
		pinsStore.pins = [pin('pin_1', '/site/water-log'), pin('pin_2', '/skill/water-log')];
		expect(pinsStore.getByUrl('/skill/water-log')?.id).toBe('pin_2');
		expect(pinsStore.getByUrl('/site/water-log')?.id).toBe('pin_1');
	});

	it('matches every other pin by its address alone', () => {
		pinsStore.pins = [pin('pin_1', '/page/page_1'), pin('pin_2', 'https://example.com/skill/water-log')];
		expect(pinsStore.isPinned('/page/page_1')).toBe(true);
		expect(pinsStore.isPinned('/page/page_2')).toBe(false);
		expect(pinsStore.isPinned('/skill/water-log')).toBe(false);
		expect(pinsStore.isPinned('https://example.com/skill/water-log')).toBe(true);
	});
});

describe('whether a pin is the open page', () => {
	it("lights a skill's pin under either of its addresses, and no other", () => {
		expect(pinIsAt(pin('pin_1', '/site/water-log'), '/skill/water-log')).toBe(true);
		expect(pinIsAt(pin('pin_1', '/skill/water-log'), '/skill/water-log')).toBe(true);
		expect(pinIsAt(pin('pin_1', '/site/water-log'), '/skill/water-log/options')).toBe(false);
		expect(pinIsAt(pin('pin_1', '/site/water-log'), '/skill/tides')).toBe(false);
		expect(pinIsAt(pin('pin_1', '/page/page_1'), '/page/page_1')).toBe(true);
		expect(pinIsAt(pin('pin_1', '/page/page_1'), '/page/page_2')).toBe(false);
		expect(pinIsAt(pin('pin_1', '/page/page_1'), null)).toBe(false);
	});
});
