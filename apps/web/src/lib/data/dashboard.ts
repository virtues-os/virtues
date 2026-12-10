/**
 * The Data dashboard's numbers, shaped from what the server already counts:
 * daily arrivals per stream and source (`/streams/days`), each stream's total
 * and domain (`/streams/health`), and the source catalog for names.
 *
 * Everything but the two fetches is pure, so the page can change its range
 * and its view without asking again.
 */
import {
	apiGet,
	type Skill,
	type SkillRun,
	type SourceCatalogItem,
	type StreamDays,
	type StreamDaysResponse,
	type StreamHealth,
} from '$lib/api/client';
import { DOMAINS, OTHER_DOMAIN, domainOf, type Domain } from './domains';

/** How far back the page fetches. Its longest range reads all of it. */
export const WINDOW_DAYS = 30;

export type RangeDays = 1 | 7 | 30;

export const RANGES: { value: `${RangeDays}`; label: string; phrase: string }[] = [
	{ value: '1', label: 'Today', phrase: 'today' },
	{ value: '7', label: '7 days', phrase: 'in 7 days' },
	{ value: '30', label: '30 days', phrase: 'in 30 days' },
];

/**
 * `domain` is sent by servers that have it.
 * TODO(2026-12-09): move this field onto `StreamHealth` in api/client.ts.
 */
export type StreamHealthRow = StreamHealth & { domain?: string };

/**
 * Daily arrivals over the page's window, with each day cut in the server's
 * home timezone, so "today" is the owner's day.
 * TODO(2026-12-09): give `getStreamDays` in api/client.ts a `home` option and
 * call it here.
 */
export function getArrivals(): Promise<StreamDaysResponse> {
	return apiGet<StreamDaysResponse>('/streams/days', { days: WINDOW_DAYS, home: true });
}

/** The calls one model answered for one role over a window, from `/usage/models`. */
export interface ModelCalls {
	model: string;
	/** The role's key. Null where the server recorded none. */
	slot: string | null;
	calls: number;
}

/** Calls per model and role over the last `days` days, today included. Servers without the route reject. */
export function getModelCalls(days: RangeDays): Promise<ModelCalls[]> {
	return apiGet<ModelCalls[]>('/usage/models', { days });
}

/** A role as the Models page has it set. */
export interface RoleInUse {
	key: string;
	/** The id of the model the role uses. */
	model: string | undefined;
	/** True while the person's ChatGPT plan answers the role, under its own model names. */
	onPlan: boolean;
}

/** A count for a role's card: the role's own calls, or its model's where the two can't be told apart. */
export interface RoleCount {
	calls: number;
	of: 'role' | 'model';
}

/**
 * What each role's card counts. A role alone on its model counts the calls
 * recorded for the role, plus the calls on its model that carry no role,
 * which are the ones from before the server recorded roles. Two roles on one
 * model can't be split that way, so each shows the model's calls and says so.
 * When the plan answers them there is no count: its calls are under its own
 * model names.
 */
export function roleCalls(rows: ModelCalls[], roles: RoleInUse[]): Map<string, RoleCount | null> {
	const count = (keep: (r: ModelCalls) => boolean) => sum(rows.filter(keep).map((r) => r.calls));
	return new Map(
		roles.map((role): [string, RoleCount | null] => {
			const model = role.model;
			const shared = !!model && roles.some((o) => o.key !== role.key && o.model === model);
			if (shared) {
				return [role.key, role.onPlan ? null : { calls: count((r) => r.model === model), of: 'model' }];
			}
			const own = count((r) => r.slot === role.key);
			const unmarked = model ? count((r) => r.slot === null && r.model === model) : 0;
			return [role.key, { calls: own + unmarked, of: 'role' }];
		})
	);
}

export interface StopStream {
	name: string;
	label: string;
	count: number;
}

/** One line's records in one domain. */
export interface Stop {
	key: string;
	label: string;
	domain: Domain | null;
	/** Arrivals in the chosen range. */
	count: number;
	/** Arrivals today, whatever the range. */
	today: number;
	/** Arrivals on each day of the window, oldest first, whatever the range. */
	days: number[];
	streams: StopStream[];
}

/** The id of the line for records no source in the catalog brought. */
export const OTHER_LINE = 'other';

export interface Line {
	/** A source's id, as in `/sources/<id>`, or {@link OTHER_LINE}. */
	id: string;
	name: string;
	/** False for the line of records no source in the catalog brought. */
	source: boolean;
	count: number;
	today: number;
	stops: Stop[];
}

export interface QuietSource {
	id: string;
	name: string;
}

export interface DomainTotal {
	domain: Domain;
	total: number;
}

export interface Shaped {
	lines: Line[];
	/** How many of `lines` are sources. */
	sources: number;
	/** Catalog sources with nothing arriving in the window. */
	quiet: QuietSource[];
	/** Sums to `total`. Empty when the server sends no domain per stream. */
	domains: DomainTotal[];
	total: number;
	inRange: number;
}

const tail = (days: number[], n: number) => days.slice(Math.max(0, days.length - n));
const sum = (xs: number[]) => xs.reduce((a, b) => a + b, 0);

export function shape(
	health: StreamHealthRow[],
	days: StreamDays[],
	catalog: SourceCatalogItem[],
	range: RangeDays
): Shaped {
	const healthByName = new Map(health.map((h) => [h.name, h]));
	const sourceName = new Map(catalog.map((c) => [c.id, c.name]));
	// A provider the catalog doesn't list is not a source: records made in
	// the app, written by the server, or left by a source since removed.
	// Without a catalog nothing can be told apart, so each stands as it is.
	const lineOf = (provider: string) =>
		catalog.length === 0 || sourceName.has(provider) ? provider : OTHER_LINE;

	// line -> domain (or the stream itself, outside the nine) -> stop
	const byLine = new Map<string, Map<string, Stop>>();
	const volume = new Map<string, number>();

	for (const row of days) {
		if (!row.days.some((n) => n > 0)) continue;
		const lineId = lineOf(row.provider);
		const domain = domainOf(healthByName.get(row.name)?.domain);
		const groupKey = domain ? domain.id : `stream:${row.name}`;
		const stops = byLine.get(lineId) ?? new Map<string, Stop>();
		byLine.set(lineId, stops);
		const stop: Stop = stops.get(groupKey) ?? {
			key: `${lineId}:${groupKey}`,
			label: '',
			domain,
			count: 0,
			today: 0,
			days: new Array(row.days.length).fill(0),
			streams: [],
		};
		stops.set(groupKey, stop);
		const count = sum(tail(row.days, range));
		stop.count += count;
		stop.today += row.days[row.days.length - 1] ?? 0;
		row.days.forEach((n, i) => (stop.days[i] = (stop.days[i] ?? 0) + n));
		// Two providers on the other line can both write one stream.
		const stream = stop.streams.find((s) => s.name === row.name);
		if (stream) stream.count += count;
		else stop.streams.push({ name: row.name, label: row.display_name || row.name, count });
		volume.set(lineId, (volume.get(lineId) ?? 0) + sum(row.days));
	}

	const order = new Map(DOMAINS.map((d, i) => [d.id, i]));
	const rank = (s: Stop) => (s.domain ? (order.get(s.domain.id) ?? 99) : 99);
	const lines: Line[] = [...byLine.entries()]
		.map(([id, stops]) => {
			const list = [...stops.values()].sort((a, b) => rank(a) - rank(b) || a.key.localeCompare(b.key));
			for (const s of list) {
				s.streams.sort((a, b) => b.count - a.count || a.label.localeCompare(b.label));
				// One stream reads better by its own name ("Messages") than by its domain.
				s.label = s.streams.length === 1 || !s.domain ? s.streams[0].label : s.domain.name;
			}
			return {
				id,
				name: id === OTHER_LINE ? 'Other records' : (sourceName.get(id) ?? id),
				source: id !== OTHER_LINE,
				count: sum(list.map((s) => s.count)),
				today: sum(list.map((s) => s.today)),
				stops: list,
			};
		})
		.sort(
			(a, b) =>
				Number(b.source) - Number(a.source) ||
				(volume.get(b.id) ?? 0) - (volume.get(a.id) ?? 0) ||
				a.name.localeCompare(b.name)
		);

	const quiet = catalog
		.filter((c) => !byLine.has(c.id))
		.map((c) => ({ id: c.id, name: c.name }))
		.sort((a, b) => a.name.localeCompare(b.name));

	const total = sum(health.map((h) => h.total));
	const totals = new Map<string, number>();
	for (const h of health) {
		const d = domainOf(h.domain);
		if (d) totals.set(d.id, (totals.get(d.id) ?? 0) + h.total);
	}
	const domains = DOMAINS.filter((d) => (totals.get(d.id) ?? 0) > 0).map((d) => ({
		domain: d,
		total: totals.get(d.id) ?? 0,
	}));
	const outside = total - sum(domains.map((d) => d.total));
	if (domains.length && outside > 0) domains.push({ domain: OTHER_DOMAIN, total: outside });

	return {
		lines,
		sources: lines.filter((l) => l.source).length,
		quiet,
		domains,
		total,
		inRange: sum(lines.map((l) => l.count)),
	};
}

/** A line's stops cut to the room it has: the busiest, then one stop for the rest. */
export function fold(stops: Stop[], fits: number, lineId: string): Stop[] {
	if (stops.length <= fits) return stops;
	const kept = new Set([...stops].sort((a, b) => b.count - a.count).slice(0, Math.max(fits - 1, 0)));
	const rest = stops.filter((s) => !kept.has(s));
	const streams = rest.flatMap((s) => s.streams).sort((a, b) => b.count - a.count);
	return [
		...stops.filter((s) => kept.has(s)),
		{
			key: `${lineId}:rest`,
			label: `${rest.length} more`,
			domain: null,
			count: sum(rest.map((s) => s.count)),
			today: sum(rest.map((s) => s.today)),
			days: rest.reduce((d, s) => d.map((n, i) => n + (s.days[i] ?? 0)), new Array(rest[0].days.length).fill(0)),
			streams,
		},
	];
}

/** One day of a stop in the 3D view: a bar, or a dot for a day with nothing. */
export interface Bar {
	x: number;
	w: number;
	h: number;
	empty: boolean;
	today: boolean;
}

/**
 * A stop's last `n` days as bars across 44px centered on the stop. `h` is how
 * far the tallest stands off the page: it grows with the log of the stop's
 * arrivals, so a stop with thousands doesn't dwarf one with tens.
 */
export function stand(stop: Stop, n: number): { h: number; bars: Bar[] } {
	const ser = tail(stop.days, n);
	const total = sum(ser);
	const h = total ? Math.round(10 + 16 * Math.log10(total + 1)) : 0;
	const top = Math.max(...ser, 1);
	const w = n > 20 ? 1.2 : 3.5;
	const bars = ser.map((v, k) => {
		const x = ser.length > 1 ? -22 + (k * 44) / (ser.length - 1) : 0;
		return v > 0
			? { x, w, h: Math.max(2, Math.round((h * v) / top)), empty: false, today: k === ser.length - 1 }
			: { x, w: 4, h: 4, empty: true, today: false };
	});
	return { h, bars };
}

export interface Arrival {
	id: string;
	name: string;
	records: number;
	at: string;
}

/**
 * The newest syncs that brought records in. A source's sync is a skill tied
 * to a connection or a paired device; the server's own jobs also write
 * records, and those are not arrivals.
 */
export function latestArrivals(runs: SkillRun[], skills: Skill[], limit = 4): Arrival[] {
	const syncs = new Map(skills.filter((s) => s.credential_id || s.device_id).map((s) => [s.id, s.name]));
	const out: Arrival[] = [];
	for (const r of runs) {
		const name = r.skill_id ? syncs.get(r.skill_id) : undefined;
		if (!name || !r.completed_at || r.records_processed <= 0) continue;
		out.push({ id: r.id, name, records: r.records_processed, at: r.completed_at });
		if (out.length === limit) break;
	}
	return out;
}

/** The newest run that wrote records, as a mark of when the counts last changed. */
export function lastWrite(runs: SkillRun[]): string | null {
	return runs.find((r) => r.records_processed > 0 && r.completed_at)?.id ?? null;
}
