/**
 * How long a task takes, which the app calls its Duration. The server stores it
 * in whole minutes (`duration_minutes`).
 */

/** The times a menu offers, in minutes. */
export const DURATION_CHOICES = [5, 15, 30, 60, 120, 240] as const;

/** A length as people say it: "15 min", "1 hr", "1 hr 30 min". */
export function durationLabel(minutes: number): string {
	const hours = Math.floor(minutes / 60);
	const rest = minutes % 60;
	if (hours === 0) return `${rest} min`;
	return rest === 0 ? `${hours} hr` : `${hours} hr ${rest} min`;
}
