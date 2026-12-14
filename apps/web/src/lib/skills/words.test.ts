// Whether a setup call says it makes a skill. Every name here is invented.
import { describe, expect, it } from 'vitest';
import { setupMakesSkill } from './words';

describe('a running setup call', () => {
	it('makes a skill when it has a view, a trigger or a start from chat', () => {
		expect(setupMakesSkill({ name: 'Water log', view: '<!doctype html>', trigger: 'every day at 06:00' })).toBe(true);
		expect(setupMakesSkill({ name: 'Star map', view: '<!doctype html>' })).toBe(true);
		expect(setupMakesSkill({ name: 'Week in review', trigger: 'every sunday at 18:00', prompt: 'Write the week.' })).toBe(true);
		expect(setupMakesSkill({ name: 'Packing list', prompt: 'List what to pack.', invoke: ['chat', 'assistant'] })).toBe(true);
	});

	it('does not say when the call changes one key of something made earlier', () => {
		expect(setupMakesSkill({ name: 'Water log', limit: '$1 per day' })).toBe(false);
	});
});
