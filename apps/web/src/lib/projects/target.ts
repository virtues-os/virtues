/**
 * What a project aims for: a day, a week, a month or a season. The server
 * stores the first day of the span (`target_on`) and which span it is
 * (`target_span`); this module reads them, names them, and works out the
 * four choices a day offers.
 *
 * A target is a date you set. It is shown as written whether or not it has
 * passed, with no countdown and no late state.
 */
import type { Project, ProjectTargetSpan } from '$lib/api/client';
import { getLocalDateSlug, parseDateSlug } from '$lib/utils/dateUtils';

export type TargetSpan = ProjectTargetSpan;

export interface ProjectTarget {
	/** The span's first day, `YYYY-MM-DD`. */
	on: string;
	span: TargetSpan;
}

/** Targets came with API 8; an older server drops the two fields. */
export const TARGET_MIN_API = 8;

export function targetOf(project: Pick<Project, 'target_on' | 'target_span'>): ProjectTarget | null {
	return project.target_on && project.target_span ? { on: project.target_on, span: project.target_span } : null;
}

/** The first day of the span that holds `day`, as `target_start` does on the server. */
export function spanStart(day: Date, span: TargetSpan): Date {
	const y = day.getFullYear();
	const m = day.getMonth();
	if (span === 'week') return new Date(y, m, day.getDate() - ((day.getDay() + 6) % 7));
	if (span === 'month') return new Date(y, m, 1);
	// Seasons start in March, June, September and December.
	if (span === 'season') return m < 2 ? new Date(y - 1, 11, 1) : new Date(y, m - ((m + 1) % 3), 1);
	return new Date(y, m, day.getDate());
}

/** The last day of a target's span: the day itself, or the week's, month's or season's last day. */
export function spanEnd(target: ProjectTarget): Date {
	const d = parseDateSlug(target.on);
	const y = d.getFullYear();
	const m = d.getMonth();
	if (target.span === 'week') return new Date(y, m, d.getDate() + 6);
	if (target.span === 'month') return new Date(y, m + 1, 0);
	if (target.span === 'season') return new Date(y, m + 3, 0);
	return d;
}

/**
 * Time zones south of the equator, where March starts fall and September
 * starts spring. A zone names a region, so this is by region: a place this
 * list misses gets the northern names.
 */
const SOUTHERN = [
	'Australia/',
	'Antarctica/',
	'Pacific/Auckland',
	'Pacific/Chatham',
	'Pacific/Fiji',
	'Pacific/Tongatapu',
	'Pacific/Apia',
	'Pacific/Noumea',
	'America/Argentina/',
	'America/Buenos_Aires',
	'America/Sao_Paulo',
	'America/Santiago',
	'America/Punta_Arenas',
	'America/Montevideo',
	'America/Asuncion',
	'America/La_Paz',
	'Atlantic/Stanley',
	'Africa/Johannesburg',
	'Africa/Maputo',
	'Africa/Harare',
	'Africa/Windhoek',
	'Africa/Gaborone',
	'Africa/Lusaka',
	'Africa/Maseru',
	'Africa/Mbabane',
	'Africa/Blantyre',
	'Indian/Mauritius',
	'Indian/Reunion',
	'Indian/Antananarivo',
];
function isSouthern(zone: string): boolean {
	return SOUTHERN.some((z) => zone.startsWith(z));
}

const SEASONS = ['Spring', 'Summer', 'Fall', 'Winter'];
/** The name of the season that starts on `start`, where you are. */
function seasonName(start: Date, zone: string): string {
	// March is 0, June 1, September 2, December 3; the south is two seasons on.
	const i = (((start.getMonth() + 10) % 12) / 3 + (isSouthern(zone) ? 2 : 0)) % 4;
	const year = start.getFullYear();
	// A season that starts in December runs into the next year.
	const years = start.getMonth() === 11 ? `${year}-${String((year + 1) % 100).padStart(2, '0')}` : `${year}`;
	return `${SEASONS[i]} ${years}`;
}

/** A target in words: "Apr 18, 2027", "Week of Apr 12", "April 2027", "Spring 2027". */
export function targetLabel(
	target: ProjectTarget,
	now: Date = new Date(),
	zone: string = Intl.DateTimeFormat().resolvedOptions().timeZone,
): string {
	const start = parseDateSlug(target.on);
	const year = start.getFullYear() === now.getFullYear() ? undefined : ('numeric' as const);
	const short = start.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year });
	if (target.span === 'week') return `Week of ${short}`;
	if (target.span === 'month') return start.toLocaleDateString('en-US', { month: 'long', year: 'numeric' });
	if (target.span === 'season') return seasonName(start, zone);
	return short;
}

/** The four targets a day offers, each as it would be stored and named. */
export function targetChoices(day: string, now: Date = new Date()): { span: TargetSpan; kind: string; target: ProjectTarget; label: string }[] {
	const d = parseDateSlug(day);
	const kinds: [TargetSpan, string][] = [
		['day', 'A day'],
		['week', 'A week'],
		['month', 'A month'],
		['season', 'A season'],
	];
	return kinds.map(([span, kind]) => {
		const target = { on: getLocalDateSlug(spanStart(d, span)), span };
		return { span, kind, target, label: targetLabel(target, now) };
	});
}
