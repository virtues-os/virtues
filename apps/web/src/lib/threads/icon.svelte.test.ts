import { describe, expect, it } from 'vitest';
import { loadThreadIcons, threadIcon } from './icon.svelte';

describe('threadIcon', () => {
	it('keeps an icon you picked, before and after the word lists load', async () => {
		const picked = { id: 'a', name: 'Marathon', icon: 'lucide:feather' };
		expect(threadIcon(picked)).toBe('lucide:feather');
		await loadThreadIcons();
		expect(threadIcon(picked)).toBe('lucide:feather');
	});

	it('picks from the name once the lists are in, else from the pool', async () => {
		await loadThreadIcons();
		expect(threadIcon({ id: 'b', name: 'Marathon in April' })).toBe('mynaui:activity');
		expect(threadIcon({ id: 'b', name: 'Untitled' })).toMatch(/^mynaui:/);
	});
});
