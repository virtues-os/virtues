/**
 * A calendar beside the List takes tasks dragged out of it. The List owns
 * the drag, since the press starts on its row, and asks the calendar under
 * the pointer what it would do. Each calendar registers itself by its tab's
 * key, and its grid carries that key as `data-cal-drop`, so a point on the
 * screen finds the one calendar it is over.
 */

export interface CalendarDrop {
	/** The pointer is at `x`, `y`, carrying the task `key`. Returns whether this calendar would take it there. */
	over(x: number, y: number, key: string): boolean;
	/** Let go at `x`, `y`. Returns whether this calendar took the task. */
	drop(x: number, y: number, key: string): boolean;
	/** The pointer left this calendar, or the drag ended somewhere else. */
	leave(): void;
}

const drops = new Map<string, CalendarDrop>();

/** Take drops for the calendar whose grid says `data-cal-drop={key}`. Returns the function that stops. */
export function registerDrop(key: string, drop: CalendarDrop): () => void {
	drops.set(key, drop);
	return () => {
		if (drops.get(key) === drop) drops.delete(key);
	};
}

/** The calendar under a point on the screen, if one is there. */
export function dropAt(x: number, y: number): CalendarDrop | null {
	const el = document.elementFromPoint(x, y)?.closest<HTMLElement>('[data-cal-drop]');
	const key = el?.dataset.calDrop;
	return key ? (drops.get(key) ?? null) : null;
}

/** Whether any calendar is on screen to drop on. */
export const canDrop = (): boolean => drops.size > 0;
