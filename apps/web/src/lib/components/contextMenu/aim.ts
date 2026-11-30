/**
 * Whether the pointer, moving from `from` to `to`, is headed into an open
 * submenu. It is when `to` lies inside the triangle between `from` and the
 * two corners of the submenu's near edge. On the way there the pointer
 * crosses the rows under the one that opened it, and those rows must not
 * close the submenu.
 */
export interface Point {
	x: number;
	y: number;
}

export function aimingAt(from: Point, to: Point, submenu: Pick<DOMRect, 'left' | 'right' | 'top' | 'bottom'>): boolean {
	const right = submenu.left >= from.x;
	const edge = right ? submenu.left : submenu.right;
	// Moving away from the submenu, or not at all, is not aiming at it.
	if (right ? to.x <= from.x : to.x >= from.x) return false;
	const a = from;
	const b = { x: edge, y: submenu.top };
	const c = { x: edge, y: submenu.bottom };
	const side = (p: Point, q: Point, r: Point) => (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
	const d1 = side(a, b, to);
	const d2 = side(b, c, to);
	const d3 = side(c, a, to);
	const hasNeg = d1 < 0 || d2 < 0 || d3 < 0;
	const hasPos = d1 > 0 || d2 > 0 || d3 > 0;
	return !(hasNeg && hasPos);
}
