import { afterEach, describe, expect, it, vi } from 'vitest';
import { reachesPage, shortcuts } from './registry.svelte';
import { isAppleKeyboard } from '$lib/utils/platform';

/** Press ⌘ (Ctrl off Apple keyboards) and `key` on the window. */
function press(key: string) {
	window.dispatchEvent(
		new KeyboardEvent('keydown', {
			key,
			code: `Key${key.toUpperCase()}`,
			metaKey: isAppleKeyboard,
			ctrlKey: !isAppleKeyboard,
			bubbles: true,
		}),
	);
}

describe('a binding with `when`', () => {
	const off: (() => void)[] = [];
	afterEach(() => {
		for (const f of off.splice(0)) f();
	});

	it('wins over the plain binding on its chord while it holds, whatever the order', () => {
		let tabsOn = false;
		const wiki = vi.fn();
		const close = vi.fn();
		off.push(
			shortcuts.register({ id: 'test.wiki', keys: 'mod+w', label: 'Open the Wiki', run: wiki }),
			shortcuts.register({ id: 'test.close', keys: 'mod+w', label: 'Close tab', when: () => tabsOn, run: close }),
		);

		press('w');
		expect(wiki).toHaveBeenCalledTimes(1);
		expect(close).not.toHaveBeenCalled();

		tabsOn = true;
		press('w');
		expect(close).toHaveBeenCalledTimes(1);
		expect(wiki).toHaveBeenCalledTimes(1);
	});

	it('does nothing while it fails and nothing else has the chord', () => {
		const run = vi.fn();
		off.push(shortcuts.register({ id: 'test.list', keys: 'mod+j', label: 'Every tab', when: () => false, run }));
		press('j');
		expect(run).not.toHaveBeenCalled();
	});
});

describe('which keys reach the page', () => {
	it('every key reaches it in the app', () => {
		for (const keys of ['mod+t', 'mod+w', 'mod+n', 'ctrl+tab', 'mod+,']) expect(reachesPage(keys, 'app')).toBe(true);
	});

	it('every browser keeps its own tab and window keys', () => {
		for (const keys of ['mod+t', 'mod+shift+t', 'mod+w', 'mod+n', 'mod+shift+n', 'mod+shift+[', 'mod+shift+]', 'ctrl+tab', 'ctrl+shift+tab']) {
			expect(reachesPage(keys, 'browser')).toBe(false);
			expect(reachesPage(keys, 'safari')).toBe(false);
		}
	});

	it('Safari also keeps its Settings, its Home page and its last tab', () => {
		for (const keys of ['mod+,', 'mod+shift+h', 'mod+9']) {
			expect(reachesPage(keys, 'safari')).toBe(false);
			expect(reachesPage(keys, 'browser')).toBe(true);
		}
	});

	it('the strip\'s own keys reach the page in both browsers', () => {
		for (const keys of ['mod+b', 'mod+k', 'mod+shift+a', 'mod+shift+e', 'mod+1']) {
			expect(reachesPage(keys, 'browser')).toBe(true);
			expect(reachesPage(keys, 'safari')).toBe(true);
		}
	});

	it('reads a chord however it is spelled', () => {
		expect(reachesPage('Shift+Mod+T', 'browser')).toBe(false);
	});
});
