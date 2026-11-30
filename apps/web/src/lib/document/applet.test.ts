import { describe, expect, it, vi } from 'vitest';

vi.mock('$lib/api/client', () => ({ getApplet: vi.fn() }));

import { appletBlockText } from './applet';

describe('appletBlockText', () => {
	it("writes the contract's applet tag with the applet's id", () => {
		expect(appletBlockText('water-log')).toBe('<virtues-site ref="water-log"></virtues-site>');
	});

	it('keeps an id from ending the attribute', () => {
		expect(appletBlockText('a"b&c')).toBe('<virtues-site ref="a&quot;b&amp;c"></virtues-site>');
	});
});
