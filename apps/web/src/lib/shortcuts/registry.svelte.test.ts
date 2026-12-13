import { afterEach, describe, expect, it, vi } from 'vitest';
import { shortcuts } from './registry.svelte';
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
