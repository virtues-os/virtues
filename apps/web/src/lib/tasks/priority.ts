/**
 * A task's priority: low, medium or high, or none when you have not said.
 * The server stores the word (`app_tasks.priority`). It is apart from a
 * project's priority, which is the order you drag projects into.
 */
import type { TaskPriority } from '$lib/api/client';

/** The choices a menu offers, highest first. */
export const PRIORITY_CHOICES: readonly TaskPriority[] = ['high', 'medium', 'low'];

/** "High priority", "Low priority". */
export function priorityLabel(priority: TaskPriority): string {
	return `${priority.charAt(0).toUpperCase()}${priority.slice(1)} priority`;
}

/** What people write for each priority. "Urgent" is high, "no rush" low. */
const SAID: [RegExp, TaskPriority][] = [
	[/\b(high priority|urgent|asap)\b/i, 'high'],
	[/\b(medium priority)\b/i, 'medium'],
	[/\b(low priority|no rush)\b/i, 'low'],
];

/**
 * The first priority phrase written in `input`, and where it sits:
 * "Pick up dry cleaning tomorrow, low priority" reads as low, from the "l"
 * of "low" to the end. `readTask` takes the words out of the title.
 */
export function findPriority(input: string): { priority: TaskPriority; start: number; end: number } | null {
	for (const [re, priority] of SAID) {
		const m = re.exec(input);
		if (m) return { priority, start: m.index, end: m.index + m[0].length };
	}
	return null;
}
