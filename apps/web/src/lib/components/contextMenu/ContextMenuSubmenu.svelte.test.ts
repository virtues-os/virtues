/**
 * A searchable submenu: the field takes the focus, typing swaps the rows for
 * the results, the arrows and Enter pick one, and Escape closes it and gives
 * the focus back. The menu's own key handler leaves the field's keys alone.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { contextMenu, searchRows, SEARCH_ROWS_SHOWN, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
import { listenForMenuKeys } from './keys';

const { default: ContextMenuSubmenu } = await import('./ContextMenuSubmenu.svelte');

const FRUIT = ['Apple', 'Apricot', 'Banana', 'Cherry'];
let picked: string[] = [];
const row = (label: string): ContextMenuItem => ({ id: label, label, action: () => void picked.push(label) });
const item: ContextMenuItem = {
	id: 'fruit',
	label: 'Fruit',
	submenu: [row('Banana')],
	search: {
		placeholder: 'Search fruit',
		results: (q) => FRUIT.filter((f) => f.toLowerCase().includes(q.toLowerCase())).map(row),
		empty: 'No fruit matches that.',
	},
};

let target: HTMLElement;
let before: HTMLButtonElement;
let mounted: ReturnType<typeof mount> | null = null;
const field = () => target.querySelector<HTMLInputElement>('input')!;
const labels = () => [...target.querySelectorAll('.v-menuitem .mi-label')].map((el) => el.textContent);
function type(text: string) {
	field().value = text;
	field().dispatchEvent(new Event('input', { bubbles: true }));
	flushSync();
}
function press(key: string) {
	const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true });
	field().dispatchEvent(e);
	flushSync();
	return e;
}

beforeEach(() => {
	picked = [];
	Element.prototype.scrollIntoView ??= () => {};
	before = document.createElement('button');
	target = document.createElement('div');
	document.body.append(before, target);
	before.focus();
	contextMenu.show({ x: 0, y: 0 }, [item]);
	contextMenu.openSubmenu(item.id);
	mounted = mount(ContextMenuSubmenu, { target, props: { item, parentRect: null } });
	flushSync();
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	contextMenu.hide();
	target.remove();
	before.remove();
});

describe('a searchable submenu', () => {
	it('opens on its own rows with the focus in the field', () => {
		expect(document.activeElement).toBe(field());
		expect(field().placeholder).toBe('Search fruit');
		expect(labels()).toEqual(['Banana']);
	});

	it('shows the results for what is typed, and says when there are none', () => {
		type('ap');
		expect(labels()).toEqual(['Apple', 'Apricot']);
		type('zz');
		expect(labels()).toEqual([]);
		expect(target.querySelector('.empty')?.textContent).toBe('No fruit matches that.');
		type('');
		expect(labels()).toEqual(['Banana']);
	});

	it('picks the best match on Enter, or the row the arrows reached', async () => {
		type('ap');
		press('ArrowDown');
		expect(target.querySelector('.v-menuitem.is-focused .mi-label')?.textContent).toBe('Apricot');
		press('ArrowDown');
		expect(target.querySelector('.v-menuitem.is-focused .mi-label')?.textContent).toBe('Apple');
		press('ArrowUp');
		press('Enter');
		await vi.waitFor(() => expect(contextMenu.visible).toBe(false));
		expect(picked).toEqual(['Apricot']);
	});

	it('picks nothing on Enter while the field is empty and no row is reached', () => {
		press('Enter');
		expect(picked).toEqual([]);
		expect(contextMenu.visible).toBe(true);
	});

	it('closes on Escape and gives the focus back', () => {
		type('ap');
		const e = press('Escape');
		expect(e.defaultPrevented).toBe(true);
		expect(contextMenu.openSubmenuId).toBeNull();
		expect(contextMenu.visible).toBe(true);
		expect(document.activeElement).toBe(before);
	});

	it("is left its keys by the menu's own key handler", () => {
		const stop = listenForMenuKeys(contextMenu);
		const typed = press('a');
		expect(typed.defaultPrevented).toBe(false);
		stop();
	});
});

describe('searchRows', () => {
	it('draws no more than the limit', () => {
		const many: ContextMenuItem = {
			...item,
			search: { ...item.search!, results: () => Array.from({ length: 300 }, (_, i) => row(`r${i}`)) },
		};
		expect(searchRows(many, 'r')).toHaveLength(SEARCH_ROWS_SHOWN);
		expect(searchRows(many, '  ')).toEqual(many.submenu);
	});
});
