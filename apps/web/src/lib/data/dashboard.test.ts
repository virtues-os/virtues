import { describe, expect, it } from 'vitest';
import {
	OTHER_LINE,
	fold,
	lastWrite,
	latestArrivals,
	roleCalls,
	shape,
	stand,
	type Stop,
	type StreamHealthRow,
} from './dashboard';
import type { Skill, SkillRun, SourceCatalogItem, StreamDays } from '$lib/api/client';

const health = (name: string, domain: string | undefined, total: number) =>
	({ name, display_name: name, domain, total }) as StreamHealthRow;

const days = (name: string, provider: string, last: number[]): StreamDays => ({
	name,
	display_name: name,
	provider,
	days: [...new Array(30 - last.length).fill(0), ...last],
});

const catalog = [
	{ id: 'ios', name: 'iPhone' },
	{ id: 'google', name: 'Google' },
	{ id: 'github', name: 'GitHub' },
] as SourceCatalogItem[];

const rows = [health('health_steps', 'health', 40), health('health_sleep', 'health', 10), health('calendar_event', 'calendar', 5)];
const arrivals = [
	days('health_steps', 'ios', [3, 0, 2]),
	days('health_sleep', 'ios', [1, 1, 1]),
	days('calendar_event', 'google', [4, 0, 0]),
];

describe('shape', () => {
	it('makes one stop per source and domain, counted over the range', () => {
		const week = shape(rows, arrivals, catalog, 7);
		const iphone = week.lines.find((l) => l.id === 'ios');
		expect(iphone?.name).toBe('iPhone');
		expect(iphone?.stops).toHaveLength(1);
		expect(iphone?.stops[0]).toMatchObject({ label: 'Health', count: 8, today: 3 });
		expect(iphone?.stops[0].days.slice(-3)).toEqual([4, 1, 3]);
		expect(week.inRange).toBe(12);

		const today = shape(rows, arrivals, catalog, 1);
		expect(today.lines.find((l) => l.id === 'google')?.count).toBe(0);
		expect(today.inRange).toBe(3);
	});

	it('names a stop with one stream after the stream', () => {
		expect(shape(rows, arrivals, catalog, 7).lines.find((l) => l.id === 'google')?.stops[0].label).toBe('calendar_event');
	});

	it('totals what the server keeps by domain, and lists sources with nothing arriving', () => {
		const out = shape(rows, arrivals, catalog, 7);
		expect(out.domains.map((d) => [d.domain.id, d.total])).toEqual([
			['health', 50],
			['plans', 5],
		]);
		expect(out.quiet).toEqual([{ id: 'github', name: 'GitHub' }]);
	});

	it('adds what sits outside the nine domains, so the list sums to the total', () => {
		const out = shape([...rows, health('wiki_note', 'wiki', 7)], arrivals, catalog, 7);
		expect(out.total).toBe(62);
		expect(out.domains.at(-1)).toMatchObject({ domain: { id: 'other' }, total: 7 });
		expect(out.domains.reduce((a, d) => a + d.total, 0)).toBe(out.total);
	});

	it('puts records no source brought on one last line that is not a source', () => {
		const out = shape(
			[...rows, health('content_bookmark', 'content', 3)],
			[...arrivals, days('content_bookmark', 'app', [2]), days('content_bookmark', 'server', [1]), days('health_steps', 'server', [9])],
			catalog,
			7
		);
		expect(out.sources).toBe(2);
		const other = out.lines.at(-1);
		expect(other).toMatchObject({ id: OTHER_LINE, name: 'Other records', source: false, count: 12 });
		// Two providers writing one stream are one stream on the line.
		expect(other?.stops.find((s) => s.domain?.id === 'content')?.streams).toEqual([
			{ name: 'content_bookmark', label: 'content_bookmark', count: 3 },
		]);
		expect(out.quiet).toEqual([{ id: 'github', name: 'GitHub' }]);
	});

	it('keeps every provider as its own line when the catalog did not load', () => {
		const out = shape(rows, [...arrivals, days('health_steps', 'server', [9])], [], 7);
		expect(out.lines.map((l) => l.id).sort()).toEqual(['google', 'ios', 'server']);
		expect(out.sources).toBe(3);
	});

	it('gives each stream its own stop when the server sends no domain', () => {
		const bare = rows.map((r) => ({ ...r, domain: undefined }));
		const out = shape(bare, arrivals, catalog, 7);
		expect(out.lines.find((l) => l.id === 'ios')?.stops).toHaveLength(2);
		expect(out.domains).toEqual([]);
	});
});

const stop = (key: string, count: number, last: number[] = [count]): Stop => ({
	key,
	label: key,
	domain: null,
	count,
	today: last.at(-1) ?? 0,
	days: [...new Array(30 - last.length).fill(0), ...last],
	streams: [{ name: key, label: key, count }],
});

describe('fold', () => {
	it('leaves a line that fits alone', () => {
		const stops = [stop('a', 1), stop('b', 2)];
		expect(fold(stops, 2, 'ios')).toBe(stops);
	});

	it('keeps the busiest in their order and sums the rest into one stop', () => {
		const out = fold([stop('a', 1), stop('b', 9), stop('c', 2), stop('d', 5)], 3, 'ios');
		expect(out.map((s) => s.key)).toEqual(['b', 'd', 'ios:rest']);
		expect(out[2]).toMatchObject({ label: '2 more', count: 3, today: 3 });
		expect(out[2].days.at(-1)).toBe(3);
		expect(out[2].streams.map((s) => s.name)).toEqual(['c', 'a']);
	});
});

describe('stand', () => {
	it('stands the tallest day at the stop height and marks today', () => {
		const { h, bars } = stand(stop('a', 110, [10, 0, 100]), 7);
		expect(bars).toHaveLength(7);
		expect(bars.at(-1)).toMatchObject({ h, today: true, empty: false });
		expect(bars.at(-2)).toMatchObject({ empty: true, today: false });
		expect(bars.at(-3)?.h).toBe(Math.max(2, Math.round(h / 10)));
		expect(bars[0].x).toBe(-22);
		expect(bars.at(-1)?.x).toBe(22);
	});

	it('has no height for a stop with nothing in the days shown', () => {
		const { h, bars } = stand(stop('a', 0, [0]), 7);
		expect(h).toBe(0);
		expect(bars.every((b) => b.empty)).toBe(true);
	});
});

describe('latest arrivals', () => {
	const skills = [
		{ id: 'sync-google', name: 'Google', credential_id: 'c1', device_id: null },
		{ id: 'ingest-ios', name: 'iPhone', credential_id: null, device_id: 'd1' },
		{ id: 'sessions', name: 'Session cut', credential_id: null, device_id: null },
	] as Skill[];
	const run = (id: string, skill_id: string, records_processed: number, completed_at: string | null = '2026-12-09T10:00:00Z') =>
		({ id, skill_id, records_processed, completed_at }) as SkillRun;
	const runs = [
		run('r1', 'sessions', 4),
		run('r2', 'sync-google', 0),
		run('r3', 'ingest-ios', 12),
		run('r4', 'sync-google', 3, null),
		run('r5', 'sync-google', 7),
	];

	it('lists only finished source syncs that brought records', () => {
		expect(latestArrivals(runs, skills).map((a) => [a.id, a.name, a.records])).toEqual([
			['r3', 'iPhone', 12],
			['r5', 'Google', 7],
		]);
		expect(latestArrivals(runs, skills, 1)).toHaveLength(1);
	});

	it('marks the newest run that wrote records, whatever ran it', () => {
		expect(lastWrite(runs)).toBe('r1');
		expect(lastWrite([run('r2', 'sync-google', 0)])).toBeNull();
	});
});

describe('role calls', () => {
	const rows = [
		{ model: 'm-chat', slot: 'standard', calls: 5 },
		{ model: 'm-chat', slot: null, calls: 2 },
		{ model: 'plan-model', slot: 'standard', calls: 3 },
		{ model: 'm-lite', slot: 'lite', calls: 7 },
		{ model: 'm-elsewhere', slot: null, calls: 40 },
	];
	const role = (key: string, model: string | undefined, onPlan = false) => ({ key, model, onPlan });

	it('counts a role alone on its model by role, whatever model answered', () => {
		const out = roleCalls(rows, [role('standard', 'm-chat'), role('lite', 'm-lite'), role('deep', 'm-deep')]);
		// 5 and 3 recorded for the role, and 2 on its model from before roles were recorded.
		expect(out.get('standard')).toEqual({ calls: 10, of: 'role' });
		expect(out.get('lite')).toEqual({ calls: 7, of: 'role' });
		expect(out.get('deep')).toEqual({ calls: 0, of: 'role' });
	});

	it('counts by model for two roles on one model', () => {
		const out = roleCalls(rows, [role('standard', 'm-chat'), role('lite', 'm-chat'), role('deep', 'm-deep')]);
		expect(out.get('standard')).toEqual({ calls: 7, of: 'model' });
		expect(out.get('lite')).toEqual({ calls: 7, of: 'model' });
		expect(out.get('deep')).toEqual({ calls: 0, of: 'role' });
	});

	it('counts a role the plan answers by role, and has no count for two on one model', () => {
		const alone = roleCalls(rows, [role('standard', 'm-chat', true), role('lite', 'm-lite', true)]);
		expect(alone.get('standard')).toEqual({ calls: 10, of: 'role' });
		const shared = roleCalls(rows, [role('standard', 'm-chat', true), role('lite', 'm-chat', true)]);
		expect(shared.get('standard')).toBeNull();
	});

	it('counts a role with no model set by role alone', () => {
		expect(roleCalls(rows, [role('image', undefined)]).get('image')).toEqual({ calls: 0, of: 'role' });
	});
});
