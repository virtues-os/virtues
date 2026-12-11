/**
 * A goal's shape: what is counted, the line, and the end
 * (agents/plan/project-shaping-plan.md). The app draws the sentence, the
 * chart and where you stand from a shape, whatever it counts.
 *
 * Your server does not read a goal into a shape yet. Until it does, a
 * tracked project has the shape of its own tasks (`tasksShape`): every
 * task done by the end date, or with no end date the tasks done each week.
 */

/** The span a goal is judged in. */
export type Period = 'day' | 'week' | 'month';

/** Where the line is: at least, at most, or between two values. A value is a number, or words such as "11 PM". */
export interface GoalLine {
	at: 'least' | 'most' | 'between';
	value: number | string;
	upper: number | string | null;
}

export interface GoalShape {
	/** What gets done or measured, as it reads after a number: "reading sessions", "tasks done". */
	counted: string;
	/** A total adds up; a reading is a level or a time of day. */
	kind: 'total' | 'reading';
	/** Null only for a count with nothing to reach, such as a project's tasks with no end date. */
	line: GoalLine | null;
	each: Period | null;
	/** The end date, `YYYY-MM-DD`. */
	until: string | null;
}

/** The shape of a project's tasks: all of them by the end date, or the ones done each week. */
export function tasksShape(total: number, until: string | null): GoalShape {
	return until
		? { counted: 'tasks done', kind: 'total', line: { at: 'least', value: total, upper: null }, each: null, until }
		: { counted: 'tasks done', kind: 'total', line: null, each: 'week', until: null };
}

/**
 * Which chart a shape draws: a total rising toward its line by the end
 * date, or one mark for each period against the line.
 */
export type ChartForm = 'toward' | 'periods';
export function chartForm(shape: GoalShape): ChartForm {
	return !shape.each && shape.until && shape.line ? 'toward' : 'periods';
}

/** The line's value when it is a number the chart can draw. */
export function lineNumber(shape: GoalShape): number | null {
	return shape.line && typeof shape.line.value === 'number' ? shape.line.value : null;
}

/** A date as a chart and a sentence write it: "Mar 3", with the year when it is not this one. */
export function shortDay(d: Date, now: Date = new Date()): string {
	return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: d.getFullYear() === now.getFullYear() ? undefined : 'numeric' });
}

/** A `YYYY-MM-DD` day at local midnight. */
export function dayOf(iso: string): Date {
	const [y, m, d] = iso.split('-').map(Number);
	return new Date(y, m - 1, d);
}

/** One part of the sentence, kept apart so a part can become something to press. */
export interface SentencePart {
	key: 'counted' | 'each' | 'until';
	text: string;
}

/**
 * What your server looks for, as a sentence in parts: "Your server looks
 * for" + "3 reading sessions" + "each week" + "until May 15". A count with
 * no line, or a line at nothing, reads "Your server counts the tasks done
 * each week".
 */
export function looksFor(shape: GoalShape, now: Date = new Date()): { lead: string; parts: SentencePart[] } {
	const l = shape.line;
	const open = !l || (l.at === 'least' && l.value === 0);
	let counted: string;
	if (open) counted = `the ${shape.counted}`;
	else if (shape.kind === 'reading') {
		counted =
			l.at === 'between' ? `${shape.counted} between ${l.value} and ${l.upper}` : `${shape.counted} of at ${l.at} ${l.value}`;
	} else if (l.at === 'between') counted = `${l.value} to ${l.upper} ${shape.counted}`;
	else counted = `${l.at === 'most' ? 'at most ' : ''}${l.value} ${shape.counted}`;
	const parts: SentencePart[] = [{ key: 'counted', text: counted }];
	if (shape.each) parts.push({ key: 'each', text: `each ${shape.each}` });
	if (shape.until) parts.push({ key: 'until', text: `${shape.each ? 'until' : 'by'} ${shortDay(dayOf(shape.until), now)}` });
	return { lead: open ? 'Your server counts' : 'Your server looks for', parts };
}

/** The sentence whole. */
export function looksForText(shape: GoalShape, now: Date = new Date()): string {
	const s = looksFor(shape, now);
	return `${s.lead} ${s.parts.map((p) => p.text).join(' ')}.`;
}
