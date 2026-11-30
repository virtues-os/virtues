import { describe, expect, it, vi } from 'vitest';

vi.mock('$lib/api/client', () => ({ getSkill: vi.fn() }));

import { skillBlockText } from './skill';

describe('appletBlockText', () => {
	it("writes the contract's skill tag with the skill's id", () => {
		expect(skillBlockText('water-log')).toBe('<virtues-site ref="water-log"></virtues-site>');
	});

	it('keeps an id from ending the attribute', () => {
		expect(skillBlockText('a"b&c')).toBe('<virtues-site ref="a&quot;b&amp;c"></virtues-site>');
	});
});
