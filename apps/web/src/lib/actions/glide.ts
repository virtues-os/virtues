/**
 * One fill behind a list's rows that glides to the row you are on, instead
 * of each row lighting on its own (design.md, "Motion"). A run down the list
 * reads as one motion. Arriving from nothing lit, the fill comes up where it
 * lands, without sliding in from the last row it left.
 *
 * Which row is lit:
 * - With `lit` unset, the row under the pointer. The sidebar keeps the arrow
 *   cursor (design.md, "Interaction"), so the fill is what says which row
 *   the pointer is on.
 * - With `lit` set, the row that matches it, so a menu's own focus drives
 *   the fill, from the pointer or the keyboard alike. The row under the
 *   pointer stands in while no row matches.
 *
 * The fill takes the row's corner, or a circle with `round`. It skips
 * disabled rows and whatever `skip` names (a row with a fill of its own,
 * such as the current one or a destructive one). While a drag is under way
 * it stays off, since the drop tint and the insertion line say where things
 * go.
 *
 * The list gets `data-glide`, so its rows can drop their own hover fill, and
 * it is made a positioned stacking context: the fill sits behind the rows at
 * z-index -1. Styles: lib/styles/glide.css.
 */

export type GlideOptions = {
	/** The rows that take the fill. */
	rows: string;
	/** The lit row, when the list tracks one itself (a menu's focus). */
	lit?: string;
	/** Rows that keep their own fill and take no glide. */
	skip?: (row: HTMLElement) => boolean;
	/** A circle in place of the row's corner (the sidebar's closed rail). */
	round?: (list: HTMLElement) => boolean;
};

/** Shorter than this, a row is folded away and takes no fill. */
const MIN_ROW_PX = 8;

/** How long a fold or reorder keeps moving rows after a click, in ms. */
const SETTLE_MS = 450;

export function glide(node: HTMLElement, initial: GlideOptions) {
	let opts = initial;
	const fill = document.createElement('div');
	fill.className = 'glide';
	fill.setAttribute('aria-hidden', 'true');
	node.prepend(fill);
	node.dataset.glide = '';
	if (getComputedStyle(node).position === 'static') node.style.position = 'relative';
	node.style.isolation = 'isolate';

	let current: HTMLElement | null = null;
	let pointerRow: HTMLElement | null = null;
	let dragging = false;
	let lastX = 0;
	let lastY = 0;
	let settleUntil = 0;
	let frame = 0;

	function usable(row: HTMLElement | null): HTMLElement | null {
		if (!row || dragging || !node.contains(row)) return null;
		if (row.offsetHeight < MIN_ROW_PX) return null;
		if (row.matches(':disabled, [aria-disabled="true"]')) return null;
		if (opts.skip?.(row)) return null;
		return row;
	}

	function rowAt(target: EventTarget | null): HTMLElement | null {
		if (!(target instanceof Element)) return null;
		return usable(target.closest<HTMLElement>(opts.rows));
	}

	function litRow(): HTMLElement | null {
		if (!opts.lit) return null;
		const row = node.querySelector<HTMLElement>(opts.lit);
		return row?.matches(opts.rows) ? usable(row) : null;
	}

	function place(row: HTMLElement, slide: boolean) {
		const box = node.getBoundingClientRect();
		const r = row.getBoundingClientRect();
		const round = !!opts.round?.(node);
		fill.classList.toggle('instant', !slide);
		fill.classList.toggle('round', round);
		fill.style.borderRadius = round ? '' : getComputedStyle(row).borderRadius;
		fill.style.width = `${r.width}px`;
		fill.style.height = `${r.height}px`;
		// The fill scrolls with the rows, so it is placed in the list's content.
		const x = r.left - box.left - node.clientLeft + node.scrollLeft;
		const y = r.top - box.top - node.clientTop + node.scrollTop;
		fill.style.transform = `translate(${x}px, ${y}px)`;
	}

	function show(row: HTMLElement | null) {
		if (!row) {
			current = null;
			fill.classList.remove('on');
			return;
		}
		const fromAnother = current !== null && fill.classList.contains('on');
		if (row !== current || !fromAnother) place(row, fromAnother);
		current = row;
		// The first placement lands before the fill comes up.
		if (!fromAnother) void fill.offsetWidth;
		fill.classList.add('on');
	}

	function update() {
		show(litRow() ?? pointerRow);
	}

	function onMove(e: PointerEvent) {
		lastX = e.clientX;
		lastY = e.clientY;
		pointerRow = rowAt(e.target);
		update();
	}

	function onLeave() {
		pointerRow = null;
		update();
	}

	// A click can fold a group or move a row, and the rows under a still
	// pointer move with it. Follow them until they settle.
	function follow() {
		frame = 0;
		if (performance.now() > settleUntil) return;
		pointerRow = rowAt(document.elementFromPoint(lastX, lastY));
		const row = litRow() ?? pointerRow;
		if (row && row === current) place(row, false);
		else show(row);
		frame = requestAnimationFrame(follow);
	}

	function onClick() {
		settleUntil = performance.now() + SETTLE_MS;
		if (!frame) frame = requestAnimationFrame(follow);
	}

	function onDragStart() {
		dragging = true;
		pointerRow = null;
		show(null);
	}

	function onDragEnd() {
		dragging = false;
	}

	// A menu moves its focus by changing a class, from the keyboard as well
	// as the pointer, and a search can replace its rows.
	let observer: MutationObserver | null = null;
	function watch() {
		observer?.disconnect();
		observer = null;
		if (!opts.lit) return;
		observer = new MutationObserver((records) => {
			// The fill's own class changes are not the list's.
			if (records.every((r) => r.target === fill)) return;
			if (current && !current.isConnected) current = null;
			update();
		});
		observer.observe(node, { subtree: true, childList: true, attributes: true, attributeFilter: ['class'] });
		update();
	}
	watch();

	node.addEventListener('pointermove', onMove);
	node.addEventListener('pointerleave', onLeave);
	node.addEventListener('click', onClick);
	node.addEventListener('dragstart', onDragStart);
	window.addEventListener('dragend', onDragEnd);
	window.addEventListener('drop', onDragEnd);

	return {
		update(next: GlideOptions) {
			opts = next;
			watch();
		},
		destroy() {
			cancelAnimationFrame(frame);
			observer?.disconnect();
			node.removeEventListener('pointermove', onMove);
			node.removeEventListener('pointerleave', onLeave);
			node.removeEventListener('click', onClick);
			node.removeEventListener('dragstart', onDragStart);
			window.removeEventListener('dragend', onDragEnd);
			window.removeEventListener('drop', onDragEnd);
			fill.remove();
			delete node.dataset.glide;
		},
	};
}

/** A list of `MenuItem` rows: the menu's focus lights the row, and a
 *  destructive row or a single checked choice keeps its own fill. */
export const MENU_GLIDE: GlideOptions = {
	rows: '.v-menuitem',
	lit: '.v-menuitem.is-focused',
	skip: (row) => row.matches('[data-destructive="true"], .is-checked:not([role="menuitemcheckbox"])'),
};
