import { describe, expect, it } from 'vitest';
import { loadProjectIcons, projectIcon } from './icon.svelte';

describe('projectIcon', () => {
	it('keeps an icon you picked, before and after the word lists load', async () => {
		const picked = { id: 'a', name: 'Marathon', icon: 'lucide:feather' };
		expect(projectIcon(picked)).toBe('lucide:feather');
		await loadProjectIcons();
		expect(projectIcon(picked)).toBe('lucide:feather');
	});

	it('picks from the name once the lists are in, else from the pool', async () => {
		await loadProjectIcons();
		expect(projectIcon({ id: 'b', name: 'Marathon in April' })).toBe('mynaui:activity');
		expect(projectIcon({ id: 'b', name: 'Untitled' })).toMatch(/^mynaui:/);
	});
});
