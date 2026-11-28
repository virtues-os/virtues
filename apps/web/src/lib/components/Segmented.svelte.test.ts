/**
 * Segmented: one tab stop on the option picked, or on the first option when
 * the value is none of them, and the arrows move the choice.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

const { default: Segmented } = await import('./Segmented.svelte');

const OPTIONS = [
	{ value: 'light', label: 'Light' },
	{ value: 'dark', label: 'Dark' },
	{ value: 'system', label: 'Match this device' },
] as const;

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const buttons = () => [...target.querySelectorAll<HTMLButtonElement>('[role="radio"]')];
function open(value: string, onchange = vi.fn()) {
	mounted = mount(Segmented, { target, props: { value, options: OPTIONS, label: 'Appearance', onchange } });
	flushSync();
	return onchange;
}
function press(key: string) {
	target.querySelector('[role="radiogroup"]')!.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
	flushSync();
}

beforeEach(() => {
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

describe('Segmented', () => {
	it('puts the tab stop on the option picked', () => {
		open('dark');
		expect(buttons().map((b) => b.tabIndex)).toEqual([-1, 0, -1]);
		expect(buttons().map((b) => b.getAttribute('aria-checked'))).toEqual(['false', 'true', 'false']);
	});

	it('puts the tab stop on the first option when the value is none of them', () => {
		open('sepia');
		expect(buttons().map((b) => b.tabIndex)).toEqual([0, -1, -1]);
		expect(buttons().every((b) => b.getAttribute('aria-checked') === 'false')).toBe(true);
	});

	it('moves the choice with the arrows, wrapping at the ends', () => {
		const onchange = open('system');
		press('ArrowRight');
		expect(onchange).toHaveBeenLastCalledWith('light');
		press('ArrowLeft');
		expect(onchange).toHaveBeenLastCalledWith('dark');
	});

	it('starts the arrows from the first or last option when the value is none of them', () => {
		const onchange = open('sepia');
		press('ArrowRight');
		expect(onchange).toHaveBeenLastCalledWith('light');
		press('ArrowLeft');
		expect(onchange).toHaveBeenLastCalledWith('system');
	});
});
