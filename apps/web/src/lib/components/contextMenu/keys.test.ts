// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { listenForMenuKeys, type MenuKeyTarget } from './keys';

/** A menu of three rows, the second with a submenu, that records what the keys asked of it. */
function menu(over: Partial<MenuKeyTarget> = {}) {
	const target = {
		visible: true,
		hoverOwned: false,
		openSubmenuId: null as string | null,
		focusedIndex: 1,
		submenuFocusedIndex: -1,
		items: [
			{ id: 'inbox', label: 'Inbox' },
			{ id: 'wiki', label: 'Wiki', submenu: [] },
			{ id: 'pages', label: 'Pages' },
		],
		closeSubmenu: vi.fn(),
		hide: vi.fn(),
		focusNext: vi.fn(),
		focusPrevious: vi.fn(),
		focusAt: vi.fn(),
		activateFocused: vi.fn(),
		enterSubmenu: vi.fn(),
		focusSubmenuBy: vi.fn(),
		focusSubmenuEdge: vi.fn(),
		focusSubmenuStarting: vi.fn(() => true),
		activateSubmenuFocused: vi.fn(),
		...over,
	};
	return target;
}

let stop: (() => void) | undefined;
afterEach(() => stop?.());

function press(key: string, init: KeyboardEventInit = {}) {
	const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init });
	document.body.dispatchEvent(e);
	return e;
}

describe('the menu keys', () => {
	it('moves through the menu rows while no submenu row is reached', () => {
		const m = menu();
		stop = listenForMenuKeys(m);
		press('ArrowDown');
		press('ArrowUp');
		press('Enter');
		expect(m.focusNext).toHaveBeenCalledOnce();
		expect(m.focusPrevious).toHaveBeenCalledOnce();
		expect(m.activateFocused).toHaveBeenCalledOnce();
		expect(m.focusSubmenuBy).not.toHaveBeenCalled();
	});

	it('enters the submenu of the reached row on Right', () => {
		const m = menu();
		stop = listenForMenuKeys(m);
		press('ArrowRight');
		expect(m.enterSubmenu).toHaveBeenCalledWith('wiki');
	});

	it('does nothing on Right when the reached row has no submenu', () => {
		const m = menu({ focusedIndex: 0 });
		stop = listenForMenuKeys(m);
		const e = press('ArrowRight');
		expect(m.enterSubmenu).not.toHaveBeenCalled();
		expect(e.defaultPrevented).toBe(true);
	});

	it('works the submenu rows once one is reached', () => {
		const m = menu({ openSubmenuId: 'wiki', submenuFocusedIndex: 0 });
		stop = listenForMenuKeys(m);
		press('ArrowDown');
		press('ArrowUp');
		press('Tab', { shiftKey: true });
		press('End');
		press('Home');
		press('Enter');
		expect(m.focusSubmenuBy).toHaveBeenNthCalledWith(1, 1);
		expect(m.focusSubmenuBy).toHaveBeenNthCalledWith(2, -1);
		expect(m.focusSubmenuBy).toHaveBeenNthCalledWith(3, -1);
		expect(m.focusSubmenuEdge).toHaveBeenNthCalledWith(1, true);
		expect(m.focusSubmenuEdge).toHaveBeenNthCalledWith(2, false);
		expect(m.activateSubmenuFocused).toHaveBeenCalledOnce();
		expect(m.focusNext).not.toHaveBeenCalled();
		expect(m.focusAt).not.toHaveBeenCalled();
		expect(m.activateFocused).not.toHaveBeenCalled();
	});

	it('gives a letter to the submenu while the keys are in it', () => {
		const m = menu({ openSubmenuId: 'wiki', submenuFocusedIndex: 0 });
		stop = listenForMenuKeys(m);
		const e = press('p');
		expect(m.focusSubmenuStarting).toHaveBeenCalledWith('p');
		expect(m.focusAt).not.toHaveBeenCalled();
		expect(e.defaultPrevented).toBe(true);
	});

	it('reaches the next row a letter starts, wrapping past the last', () => {
		const m = menu({ focusedIndex: 2 });
		stop = listenForMenuKeys(m);
		press('P');
		expect(m.focusAt).toHaveBeenCalledWith(2);
		press('i');
		expect(m.focusAt).toHaveBeenCalledWith(0);
	});

	it('closes the submenu on Left and on Escape, and the menu on Escape with none open', () => {
		const open = menu({ openSubmenuId: 'wiki', submenuFocusedIndex: 0 });
		stop = listenForMenuKeys(open);
		press('ArrowLeft');
		press('Escape');
		expect(open.closeSubmenu).toHaveBeenCalledTimes(2);
		expect(open.hide).not.toHaveBeenCalled();
		stop();

		const shut = menu();
		stop = listenForMenuKeys(shut);
		press('Escape');
		expect(shut.hide).toHaveBeenCalledOnce();
	});

	it('moves through a menu opened by hover, and leaves it every other key', () => {
		const m = menu({ hoverOwned: true, focusedIndex: -1 });
		stop = listenForMenuKeys(m);
		press('ArrowDown');
		expect(m.focusNext).toHaveBeenCalledOnce();
		// No row is reached yet, so Enter is the page's.
		expect(press('Enter').defaultPrevented).toBe(false);
		// No row starts with x, so the letter is the page's.
		expect(press('x').defaultPrevented).toBe(false);
		expect(press(' ').defaultPrevented).toBe(false);
		expect(press('Tab').defaultPrevented).toBe(false);
		expect(m.activateFocused).not.toHaveBeenCalled();
		expect(m.focusAt).not.toHaveBeenCalled();
		press('Escape');
		expect(m.hide).toHaveBeenCalledOnce();
	});

	it('reaches the row a letter starts in a menu opened by hover', () => {
		const m = menu({ hoverOwned: true, focusedIndex: -1 });
		stop = listenForMenuKeys(m);
		const e = press('p');
		expect(m.focusAt).toHaveBeenCalledWith(2);
		expect(e.defaultPrevented).toBe(true);
		// With ⌘ it is the app's shortcut.
		expect(press('p', { metaKey: true }).defaultPrevented).toBe(false);
	});

	it('chooses the reached row of a hover menu on Enter', () => {
		const m = menu({ hoverOwned: true, focusedIndex: 0 });
		stop = listenForMenuKeys(m);
		press('Enter');
		expect(m.activateFocused).toHaveBeenCalledOnce();
	});

	it('takes no key for a hover menu while the focus is in a field', () => {
		const field = document.createElement('input');
		document.body.append(field);
		field.focus();
		const m = menu({ hoverOwned: true });
		stop = listenForMenuKeys(m);
		const e = new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true });
		field.dispatchEvent(e);
		expect(m.focusNext).not.toHaveBeenCalled();
		expect(e.defaultPrevented).toBe(false);
		press('Escape');
		expect(m.hide).not.toHaveBeenCalled();
		field.remove();
	});
});
