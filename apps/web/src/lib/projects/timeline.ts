/**
 * A project's records as a timeline: groups by how long ago each record
 * happened, in the order the page lists them.
 *
 * What is still ahead (an event next month) comes first under "Coming up",
 * soonest first. Everything else is newest first: this week, last week, the
 * rest of this month, then each earlier month. A week starts on Monday, as
 * it does for a goal's periods (`target.ts`).
 */

export interface TimeGroup<T> {
	label: string;
	rows: T[];
}

const MONTH = new Intl.DateTimeFormat('en-US', { month: 'long' });
const MONTH_YEAR = new Intl.DateTimeFormat('en-US', { month: 'long', year: 'numeric' });

/** Group `rows` by when they happened, as seen from `now`. A row with a date that cannot be read is left out. */
export function timeGroups<T extends { at: string }>(rows: T[], now: Date = new Date()): TimeGroup<T>[] {
	const y = now.getFullYear();
	const m = now.getMonth();
	const d = now.getDate();
	const tomorrow = new Date(y, m, d + 1).getTime();
	const thisWeek = new Date(y, m, d - ((now.getDay() + 6) % 7)).getTime();
	const lastWeek = thisWeek - 7 * 24 * 60 * 60 * 1000;

	const dated = rows
		.map((row) => ({ row, at: new Date(row.at) }))
		.filter((r) => !Number.isNaN(r.at.getTime()));
	const ahead = dated.filter((r) => r.at.getTime() >= tomorrow).sort((a, b) => a.at.getTime() - b.at.getTime());
	const past = dated.filter((r) => r.at.getTime() < tomorrow).sort((a, b) => b.at.getTime() - a.at.getTime());

	const groups: TimeGroup<T>[] = [];
	if (ahead.length > 0) groups.push({ label: 'Coming up', rows: ahead.map((r) => r.row) });

	let weeks = false;
	for (const { row, at } of past) {
		const t = at.getTime();
		let label: string;
		if (t >= thisWeek) {
			label = 'This week';
			weeks = true;
		} else if (t >= lastWeek) {
			label = 'Last week';
			weeks = true;
		} else if (at.getFullYear() === y && at.getMonth() === m) {
			// "Earlier in" only reads right under a week of the same month.
			label = weeks ? `Earlier in ${MONTH.format(at)}` : MONTH.format(at);
		} else {
			label = at.getFullYear() === y ? MONTH.format(at) : MONTH_YEAR.format(at);
		}
		const last = groups[groups.length - 1];
		if (last && last.label === label) last.rows.push(row);
		else groups.push({ label, rows: [row] });
	}
	return groups;
}
