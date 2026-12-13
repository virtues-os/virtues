/**
 * The keys an open context menu answers: arrows, Tab, Home, End, Page Up
 * and Page Down to move, a letter to reach the next row it starts, Enter or
 * Space to choose, Escape to close, Right and Left for a submenu.
 *
 * Taken first, on the window in the capture phase, and kept from everything
 * else: a menu opens while the focus stays where it was (a block page's
 * editor keeps it, so its menus can act on its selection), and a key
 * reaching that editor as well would edit the page behind the menu. Enter
 * would split the line under the caret while the menu acted, Tab nest the
 * list item, Backspace join two blocks, a letter type. So every key that
 * edits or moves the caret is the menu's while it is open; a letter with
 * ⌘ or Ctrl is left to the app, as its shortcut. The one exception is a
 * submenu's search field (`[data-menu-search]`, in the submenu and in the
 * phone's sheet), which has the focus and handles its own keys.
 */

import { inComposition } from '$lib/utils/ime';

export interface MenuKeyTarget {
	readonly visible: boolean;
	/** Opened by hover: the focus is elsewhere, so the menu takes only the keys that move through it (`hoverMenuTakes`). */
	readonly hoverOwned?: boolean;
	readonly openSubmenuId: string | null;
	readonly focusedIndex: number;
	readonly items: readonly { id: string; label?: string; disabled?: boolean; submenu?: unknown }[];
	closeSubmenu(): void;
	hide(): void;
	focusNext(): void;
	focusPrevious(): void;
	/** Reach the row at `index`. */
	focusAt(index: number): void;
	activateFocused(): void;
	/** The row reached in the open submenu; -1 while the keys are on the menu's own rows. */
	readonly submenuFocusedIndex: number;
	/** Open a submenu and reach its first row. */
	enterSubmenu(id: string): void;
	focusSubmenuBy(step: 1 | -1): void;
	focusSubmenuEdge(last: boolean): void;
	/** Reach the next submenu row whose label starts with `char`. Returns whether one does. */
	focusSubmenuStarting(char: string): boolean;
	activateSubmenuFocused(): void;
}

/** The menu's rows that can be reached, by index. */
function reachable(menu: MenuKeyTarget): number[] {
	return menu.items.flatMap((item, i) => (item.disabled ? [] : [i]));
}

/**
 * The next row after `from` whose label starts with `char`, wrapping; -1
 * for none. The menu's rows and a submenu's both use it.
 */
export function rowStarting(rows: readonly { label?: string; disabled?: boolean }[], from: number, char: string): number {
	const open = rows.flatMap((row, i) => (row.disabled ? [] : [i]));
	const after = open.filter((i) => i > from);
	const lower = char.toLocaleLowerCase();
	return [...after, ...open].find((i) => (rows[i].label ?? '').trim().toLocaleLowerCase().startsWith(lower)) ?? -1;
}

/** A key that types one character, and is no shortcut of the app's. */
function isLetter(e: KeyboardEvent): boolean {
	return e.key.length === 1 && e.key !== ' ' && !e.metaKey && !e.ctrlKey && !e.altKey;
}

/** The keys that move through a menu or close it, and type nothing. */
const MOVES = new Set(['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight', 'Home', 'End', 'Escape']);

/** Whether the focus is somewhere that is typed in. */
function typing(): boolean {
	const el = document.activeElement;
	return el instanceof HTMLElement && (el.isContentEditable || el.matches('input, textarea, select'));
}

/**
 * Whether a menu opened by hover takes this key. The focus is elsewhere, so
 * it takes only the keys that move, a letter that starts one of its rows,
 * and Enter once a row is reached. A letter no row starts stays the page's.
 * While you are typing it takes none: the keys belong to the text.
 */
function hoverMenuTakes(e: KeyboardEvent, menu: MenuKeyTarget): boolean {
	if (typing()) return false;
	if (MOVES.has(e.key)) return true;
	if (isLetter(e)) {
		// In a submenu the store answers, and a letter no row starts there moves nothing.
		if (menu.openSubmenuId && menu.submenuFocusedIndex >= 0) return true;
		return rowStarting(menu.items, menu.focusedIndex, e.key) >= 0;
	}
	return e.key === 'Enter' && (menu.focusedIndex >= 0 || menu.submenuFocusedIndex >= 0);
}

/** Answer `menu`'s keys while it is open. Returns the way to stop. */
export function listenForMenuKeys(menu: MenuKeyTarget, target: Window = window): () => void {
	const onKeydown = (e: KeyboardEvent) => {
		if (!menu.visible || inComposition(e)) return;
		// A submenu's search field answers its own keys: what is typed there
		// is a query, and its arrows move through the results.
		if (e.target instanceof Element && e.target.closest('[data-menu-search]')) return;
		if (menu.hoverOwned && !hoverMenuTakes(e, menu)) return;
		// Right on a row with a submenu moves the keys into it, and they stay
		// there until Left or Escape closes it.
		const inSubmenu = !!menu.openSubmenuId && menu.submenuFocusedIndex >= 0;
		switch (e.key) {
			case 'Escape':
				if (menu.openSubmenuId) menu.closeSubmenu();
				else menu.hide();
				break;
			case 'ArrowDown':
				if (inSubmenu) menu.focusSubmenuBy(1);
				else menu.focusNext();
				break;
			case 'ArrowUp':
				if (inSubmenu) menu.focusSubmenuBy(-1);
				else menu.focusPrevious();
				break;
			case 'Tab':
				if (inSubmenu) menu.focusSubmenuBy(e.shiftKey ? -1 : 1);
				else if (e.shiftKey) menu.focusPrevious();
				else menu.focusNext();
				break;
			case 'Home':
			case 'PageUp': {
				if (inSubmenu) {
					menu.focusSubmenuEdge(false);
					break;
				}
				const first = reachable(menu)[0];
				if (first !== undefined) menu.focusAt(first);
				break;
			}
			case 'End':
			case 'PageDown': {
				if (inSubmenu) {
					menu.focusSubmenuEdge(true);
					break;
				}
				const last = reachable(menu).at(-1);
				if (last !== undefined) menu.focusAt(last);
				break;
			}
			case 'ArrowRight': {
				if (inSubmenu) break;
				const item = menu.focusedIndex >= 0 ? menu.items[menu.focusedIndex] : undefined;
				if (item?.submenu && !item.disabled) menu.enterSubmenu(item.id);
				break;
			}
			case 'ArrowLeft':
				menu.closeSubmenu();
				break;
			case 'Enter':
			case ' ':
				if (inSubmenu) menu.activateSubmenuFocused();
				else menu.activateFocused();
				break;
			case 'Backspace':
			case 'Delete':
				break;
			default: {
				// A letter reaches the next row it starts, in the submenu while
				// the keys are there, and types nothing behind the menu; with
				// ⌘ or Ctrl it is the app's shortcut.
				if (e.key.length !== 1 || e.metaKey || e.ctrlKey) return;
				if (inSubmenu) {
					menu.focusSubmenuStarting(e.key);
					break;
				}
				const row = rowStarting(menu.items, menu.focusedIndex, e.key);
				if (row >= 0) menu.focusAt(row);
			}
		}
		e.preventDefault();
		e.stopImmediatePropagation();
	};
	target.addEventListener('keydown', onKeydown, { capture: true });
	return () => target.removeEventListener('keydown', onKeydown, { capture: true });
}
