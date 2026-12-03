/**
 * One hover fill for the sidebar's rows, which glides from row to row as
 * the pointer moves down the list (UnifiedSidebar's `.panel-body`).
 *
 * The sidebar keeps the arrow cursor (design.md, "Interaction"), so the fill
 * is what says which row the pointer is on. A fill that travels between rows
 * shows that, and a run down the list reads as one motion. Arriving from
 * outside the list, the fill comes up where it lands, without sliding in
 * from the last row it left.
 *
 * In the closed rail a row is its glyph alone, and the fill there is a
 * circle behind it (`.in-rail`, lib/styles/sidebar.css): a rounded square
 * behind a lone icon looked boxy.
 *
 * It skips the row you are on (it has its own tint), empty-state lines and
 * rows a drag left under a stale hover. While a drag is under way it stays
 * off, since the drop tint and the insertion line say where things go.
 */

/** The rows that take the fill. */
const ROWS = '.panel-row:not(.panel-empty), .group-head';

/** Shorter than this, a row is folded away and takes no fill. */
const MIN_ROW_PX = 8;

/** How long a fold or reorder keeps moving rows after a click, in ms. */
const SETTLE_MS = 450;

export function hoverGlide(node: HTMLElement) {
	const glide = document.createElement('div');
	glide.className = 'hover-glide';
	glide.setAttribute('aria-hidden', 'true');
	node.prepend(glide);

	let current: HTMLElement | null = null;
	let dragging = false;
	let lastX = 0;
	let lastY = 0;
	let settleUntil = 0;
	let frame = 0;

	function rowAt(target: EventTarget | null): HTMLElement | null {
		if (dragging || !(target instanceof Element)) return null;
		const row = target.closest<HTMLElement>(ROWS);
		if (!row || !node.contains(row)) return null;
		// A group's head has no height in the rail.
		if (row.offsetHeight < MIN_ROW_PX) return null;
		if (row.classList.contains('active') || row.classList.contains('stale-hover')) return null;
		return row;
	}

	function place(row: HTMLElement, slide: boolean) {
		const box = node.getBoundingClientRect();
		const r = row.getBoundingClientRect();
		glide.classList.toggle('instant', !slide);
		glide.classList.toggle('in-rail', !!node.closest('.railed'));
		glide.style.width = `${r.width}px`;
		glide.style.height = `${r.height}px`;
		glide.style.transform = `translate(${r.left - box.left}px, ${r.top - box.top}px)`;
	}

	function show(row: HTMLElement | null) {
		if (!row) {
			current = null;
			glide.classList.remove('on');
			return;
		}
		const fromAnother = current !== null && glide.classList.contains('on');
		if (row !== current || !fromAnother) place(row, fromAnother);
		current = row;
		// The first placement lands before the fill comes up.
		if (!fromAnother) void glide.offsetWidth;
		glide.classList.add('on');
	}

	function onMove(e: PointerEvent) {
		lastX = e.clientX;
		lastY = e.clientY;
		show(rowAt(e.target));
	}

	function onLeave() {
		show(null);
	}

	// A click can fold a group or move a row, and the rows under a still
	// pointer move with it. Follow them until they settle.
	function follow() {
		frame = 0;
		if (performance.now() > settleUntil) return;
		const row = rowAt(document.elementFromPoint(lastX, lastY));
		if (row) {
			if (row === current) place(row, false);
			else show(row);
		} else show(null);
		frame = requestAnimationFrame(follow);
	}

	function onClick() {
		settleUntil = performance.now() + SETTLE_MS;
		if (!frame) frame = requestAnimationFrame(follow);
	}

	function onDragStart() {
		dragging = true;
		show(null);
	}

	function onDragEnd() {
		dragging = false;
	}

	node.addEventListener('pointermove', onMove);
	node.addEventListener('pointerleave', onLeave);
	node.addEventListener('click', onClick);
	node.addEventListener('dragstart', onDragStart);
	window.addEventListener('dragend', onDragEnd);
	window.addEventListener('drop', onDragEnd);

	return {
		destroy() {
			cancelAnimationFrame(frame);
			node.removeEventListener('pointermove', onMove);
			node.removeEventListener('pointerleave', onLeave);
			node.removeEventListener('click', onClick);
			node.removeEventListener('dragstart', onDragStart);
			window.removeEventListener('dragend', onDragEnd);
			window.removeEventListener('drop', onDragEnd);
			glide.remove();
		},
	};
}
