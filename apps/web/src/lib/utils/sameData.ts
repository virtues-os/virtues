/**
 * Whether two values from the server hold the same data. Stores that reload a
 * list on a timer or when the window comes back use it to keep the list they
 * have when nothing changed: a new array, even an equal one, makes every view
 * that reads the list recompute, re-sort and redraw.
 *
 * It compares the JSON text, so key order counts. Lists from the same route
 * come back in the same shape, which is the case it is for.
 */
export function sameData(a: unknown, b: unknown): boolean {
	if (a === b) return true;
	try {
		return JSON.stringify(a) === JSON.stringify(b);
	} catch {
		return false;
	}
}
