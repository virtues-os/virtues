/**
 * What the capture line at the top of the Inbox's List reads from one typed
 * line: "i need to do laundry next week" becomes the task "Do laundry", due
 * next Monday. It drops the words people put before a to-do ("I need to",
 * "remember to"), reads a day or time off the end as the due-date field
 * does (`parseDue`), and starts the title with a capital. Nothing here
 * guesses beyond that, so what you typed is what you get, less those words.
 */
import { parseDue, type ParsedDue } from './due';

const LEAD_IN =
	/^(?:(?:i|we)\s+(?:really\s+)?(?:need|have|want|ought)\s+to|(?:i|we)\s+(?:should|must|gotta)|(?:need|have|got)\s+to|remember\s+to|don'?t\s+forget\s+to|todo:?|to\s*do:?)\s+/i;

export function readCapture(input: string, now: Date = new Date()): ParsedDue {
	const typed = input.trim().replace(/\s+/g, ' ');
	// A closing period or ! would stop the day being read off the end.
	const stripped = typed.replace(LEAD_IN, '').replace(/[.!]+$/, '');
	const due = parseDue(stripped || typed, now);
	const title = due.title.replace(/[.!]+$/, '').trim();
	return { ...due, title: title ? title.charAt(0).toUpperCase() + title.slice(1) : '' };
}
