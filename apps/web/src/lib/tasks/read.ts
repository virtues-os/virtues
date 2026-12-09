/**
 * What the New task dialog reads from a typed title: a day or time at the
 * end ("tomorrow", "fri 5pm"), a priority ("low priority", "urgent") and a
 * length ("30 min", "an hour"). It returns the title without those words,
 * and where each phrase sat in what you typed, so the dialog can show which
 * words became chips. Nothing here asks a model: what it does not know stays
 * in the title.
 *
 * A property you picked yourself is not read (`skip`), so its words stay in
 * the title.
 */
import type { TaskPriority } from '$lib/api/client';
import { parseDue } from './due';
import { findPriority } from './priority';

export interface TaskRead {
	title: string;
	due: { due_on: string | null; planned_at: string | null } | null;
	priority: TaskPriority | null;
	minutes: number | null;
	/** Where each phrase that was read sits in the input, `[start, end)`, in order. */
	marks: [number, number][];
}

const LENGTH = /\b(?:(?:for|takes|about)\s+)?(\d{1,3})\s?(minutes?|mins?|hours?|hrs?)\b/i;
const HOUR = /\b(?:(?:for|takes|about)\s+)?(half an|an|one) hour\b/i;

function findLength(input: string): { minutes: number; start: number; end: number } | null {
	const m = LENGTH.exec(input);
	if (m) {
		const n = Number(m[1]);
		const minutes = /^h/i.test(m[2]) ? n * 60 : n;
		if (minutes > 0) return { minutes, start: m.index, end: m.index + m[0].length };
	}
	const h = HOUR.exec(input);
	if (h) return { minutes: /^half/i.test(h[1]) ? 30 : 60, start: h.index, end: h.index + h[0].length };
	return null;
}

export function readTask(
	input: string,
	skip: { due?: boolean; priority?: boolean; minutes?: boolean } = {},
	now: Date = new Date(),
): TaskRead {
	const marks: [number, number][] = [];
	// Phrases already read are blanked to spaces of the same length, so every
	// position still points into `input`.
	let work = input;
	const take = (start: number, end: number) => {
		marks.push([start, end]);
		work = work.slice(0, start) + ' '.repeat(end - start) + work.slice(end);
	};

	let priority: TaskPriority | null = null;
	const p = skip.priority ? null : findPriority(work);
	if (p) {
		priority = p.priority;
		take(p.start, p.end);
	}

	let minutes: number | null = null;
	const l = skip.minutes ? null : findLength(work);
	if (l) {
		minutes = l.minutes;
		take(l.start, l.end);
	}

	let due: TaskRead['due'] = null;
	if (!skip.due) {
		// The date reader looks at the end, so blanks and commas left there go.
		const head = work.replace(/[\s,;.!]+$/, '');
		const parsed = parseDue(head, now);
		if (parsed.due_on || parsed.planned_at) {
			// What parseDue keeps as the title is a prefix of `head`.
			let start = head.length - head.trimStart().length + parsed.title.length;
			while (start < head.length && /[\s,]/.test(head[start])) start++;
			due = { due_on: parsed.due_on, planned_at: parsed.planned_at };
			take(start, head.length);
		}
	}

	marks.sort((a, b) => a[0] - b[0]);
	let rest = '';
	let at = 0;
	for (const [start, end] of marks) {
		rest += input.slice(at, start) + ' ';
		at = end;
	}
	rest += input.slice(at);
	let title = rest
		.replace(/\s*,\s*(,\s*)*/g, ', ')
		.replace(/\s+/g, ' ')
		.replace(/^[\s,]+|[\s,;]+$/g, '');
	// "Call Nick about the tile for 30 min" leaves a dangling "for".
	if (marks.length) title = title.replace(/\s+(?:on|at|by|for|due)$/i, '');
	return { title, due, priority, minutes, marks };
}

/** A list's bullet or number at the start of a line. */
const BULLET = /^\s*(?:[-*•–]|\d{1,3}[.)]|\[[ xX]?\])\s+/;

/** One line of a list, read as its own task. */
export interface LineRead {
	/** Where the line starts in the whole text. */
	start: number;
	read: TaskRead;
}

/**
 * Text with line breaks, read as one task a line: a pasted list. A bullet
 * or number at the start of a line ("- ", "* ", "• ", "1. ", "[ ] ") is
 * read as part of the list, so it is marked and left out of the title.
 * Empty lines are skipped. `marks` are positions in the whole text.
 */
export function readLines(input: string, now: Date = new Date()): { lines: LineRead[]; marks: [number, number][] } {
	const lines: LineRead[] = [];
	const marks: [number, number][] = [];
	let at = 0;
	for (const line of input.split('\n')) {
		const start = at;
		at += line.length + 1;
		const bullet = BULLET.exec(line)?.[0] ?? '';
		const rest = line.slice(bullet.length);
		if (!rest.trim()) continue;
		const read = readTask(rest, {}, now);
		if (!read.title) continue;
		if (bullet.trim()) marks.push([start, start + bullet.trimEnd().length]);
		const offset = start + bullet.length;
		for (const [s, e] of read.marks) marks.push([offset + s, offset + e]);
		lines.push({ start, read });
	}
	return { lines, marks };
}
