/**
 * Create and Go to, the two menus that open beside their row in the sidebar
 * (`HomePanel`) and beside their icon while the sidebar is hidden
 * (`SidebarRail`).
 *
 * Each opens when the pointer rests on its row, and goes when the pointer
 * leaves the row and the menu (`contextMenu.hoverOwned`). Pressed, by
 * pointer, touch or Enter, the menu stays until a choice or a press
 * elsewhere. Going from one row's open menu to the other's swaps the rows
 * inside the one panel (`ContextMenuProvider`).
 */
import { contextMenu, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
import { sidebarDoors } from '$lib/stores/sidebarDoors.svelte';
import { showSidebarMenu } from '$lib/utils/newActions';

export type Verb = 'create' | 'go-to';

export const VERBS: { id: Verb; label: string; glyph: string }[] = [
	{ id: 'create', label: 'Create', glyph: 'plus' },
	{ id: 'go-to', label: 'Go to', glyph: 'go-to' },
];

/** How long the pointer rests on a row before its menu opens, so crossing the row opens nothing. */
const REST_MS = 120;

class VerbMenus {
	#timer: ReturnType<typeof setTimeout> | undefined;
	#open = $state<Verb | null>(null);
	/** The items last shown here, to tell this menu from any other that opened since. */
	#items: ContextMenuItem[] | null = null;

	/** The verb whose menu is open now, or null. */
	get shown(): Verb | null {
		return contextMenu.visible && contextMenu.items === this.#items ? this.#open : null;
	}

	/** Open `verb`'s menu beside `row`: by hover, or pressed. */
	show(row: HTMLElement, verb: Verb, hover: boolean) {
		clearTimeout(this.#timer);
		// The row can go (the sidebar hidden or shown) while the pointer was resting on it.
		if (!row.isConnected) return;
		const r = row.getBoundingClientRect();
		showSidebarMenu(verb, { x: r.left, y: r.top, width: r.width, height: r.height }, { hover, inbox: sidebarDoors.hidden.has('threads') });
		this.#items = contextMenu.items;
		this.#open = verb;
	}

	/** The pointer came onto `verb`'s row. `ignore` is the row's own reason to open nothing. */
	rest(e: PointerEvent, verb: Verb, ignore = false) {
		// A pointer with a button down is selecting or dragging across the row.
		if (e.pointerType !== 'mouse' || e.buttons !== 0 || ignore) return;
		// A menu that was pressed open is not replaced by a passing pointer.
		if (contextMenu.visible && !contextMenu.hoverOwned) return;
		if (this.shown === verb) return;
		const row = e.currentTarget as HTMLElement;
		clearTimeout(this.#timer);
		// From one row's open menu to the other's there is nothing to wait for.
		this.#timer = setTimeout(() => this.show(row, verb, true), this.shown ? 0 : REST_MS);
	}

	/** The pointer left the row before its menu opened. */
	leave() {
		clearTimeout(this.#timer);
	}
}

export const verbMenus = new VerbMenus();
