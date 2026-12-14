// The order of the Skills page's two lists. Every skill here is invented.
import { describe, expect, it } from 'vitest';
import type { Skill } from '$lib/api/client';
import { shippedInOrder, yoursInOrder } from './order';

const NOW = new Date('2026-10-06T12:00:00').getTime();

const skill = (name: string, over: Partial<Skill> = {}): Skill =>
	({
		id: name.toLowerCase().replace(/ /g, '-'),
		name,
		kind: 'skill',
		has_face: false,
		origin: 'user',
		enabled: true,
		archived_at: null,
		next_due_at: null,
		schedule: null,
		watch: null,
		triggers: ['manual'],
		agent: 'Do the thing.',
		command: null,
		last_run: null,
		...over,
	}) as Skill;

const view = { kind: 'site' as const, has_face: true };
const failedRun = { last_run: { status: 'error', started_at: '2026-10-06T06:00:00Z', records_processed: null, error: 'timed out' } } as Partial<Skill>;
const names = (list: Skill[]) => list.map((a) => a.name);

describe('the order of Yours', () => {
	it('puts the ones that need you first, then the ones with a view, then the rest', () => {
		const list = [
			skill('Packing list'),
			skill('Sleep chart', view),
			skill('Rent reminder', failedRun),
			skill('Book notes'),
			skill('Garden plan', view),
		];
		expect(names(yoursInOrder(list, NOW))).toEqual(['Rent reminder', 'Garden plan', 'Sleep chart', 'Book notes', 'Packing list']);
	});

	it('keeps one that needs you first even when it has no view', () => {
		const list = [skill('Sleep chart', view), skill('Zone notes', failedRun)];
		expect(names(yoursInOrder(list, NOW))).toEqual(['Zone notes', 'Sleep chart']);
	});

	it('puts the ones that are on before the ones that are off inside each group', () => {
		const list = [
			skill('Alpha', { enabled: false }),
			skill('Beta'),
			skill('Water log', { ...view, enabled: false }),
			skill('Yard map', view),
			// Only shows something, so there is nothing to turn off and it counts as on.
			skill('Star map', { ...view, agent: null, enabled: false }),
		];
		expect(names(yoursInOrder(list, NOW))).toEqual(['Star map', 'Yard map', 'Water log', 'Beta', 'Alpha']);
	});

	it('leaves the list it was given as it was', () => {
		const list = [skill('Packing list'), skill('Book notes')];
		yoursInOrder(list, NOW);
		expect(names(list)).toEqual(['Packing list', 'Book notes']);
	});
});

describe('the order of Virtues', () => {
	it('puts the ones with a view first, each run by name', () => {
		const list = [skill('Trip planner'), skill('Reading garden', view), skill('Day summary'), skill('Atlas', view)];
		expect(names(shippedInOrder(list))).toEqual(['Atlas', 'Reading garden', 'Day summary', 'Trip planner']);
	});
});
