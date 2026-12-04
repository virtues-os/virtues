/**
 * The composer's Model row: when it shows, what its submenu lists with the
 * search field empty, and what a search over the whole catalog returns.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ModelOption } from '$lib/config/models';

const model = (id: string, displayName: string): ModelOption => ({
	id,
	displayName,
	provider: id.split('/')[0],
	contextWindow: null,
	maxOutputTokens: null,
	supportsTools: null,
	supportsVision: null,
	supportsPdf: null,
	supportsAudio: null,
	enabled: true,
	sortOrder: 0,
});

const CATALOG = [
	model('acme/sol-large', 'Sol Large'),
	model('acme/sol-small', 'Sol Small'),
	model('borealis/luna-pro', 'Luna Pro'),
	model('borealis/big-sol', 'Big Sol'),
	model('cirrus/sol-large', 'Sol Large'),
];

const state = vi.hoisted(() => ({
	catalog: [] as unknown[],
	suggested: [] as string[],
	loaded: true,
	byoKey: false,
	plan: 'none',
}));

vi.mock('$lib/stores/models.svelte', () => ({
	getInitializationPromise: vi.fn(),
	getModels: () => state.catalog,
	getModelById: (id: string) => (state.catalog as ModelOption[]).find((m) => m.id === id),
}));
vi.mock('$lib/stores/modelSlots.svelte', () => ({
	SLOTS: [{ key: 'standard' }],
	modelSlots: {
		get loaded() {
			return state.loaded;
		},
		get byoKey() {
			return state.byoKey;
		},
		get plan() {
			return state.plan;
		},
		suggestedFor: () => state.suggested.map((model_id) => ({ model_id })),
		load: vi.fn(),
		loadPlan: vi.fn(),
	},
}));

const { modelMenuItems, searchModels } = await import('./modelMenu');
type Choice = Parameters<typeof modelMenuItems>[0];

function choice(selectedId = 'acme/sol-large', prefilledId = 'acme/sol-large') {
	return { selected: CATALOG.find((m) => m.id === selectedId), prefilledId } as unknown as Choice;
}

beforeEach(() => {
	state.catalog = CATALOG;
	state.suggested = ['acme/sol-large', 'acme/sol-small'];
	state.loaded = true;
	state.byoKey = false;
	state.plan = 'none';
});

describe('searchModels', () => {
	it('finds a model by any words of its name or id, in any case', () => {
		expect(searchModels(CATALOG, 'LUNA').map((m) => m.id)).toEqual(['borealis/luna-pro']);
		expect(searchModels(CATALOG, 'cirrus sol').map((m) => m.id)).toEqual(['cirrus/sol-large']);
		expect(searchModels(CATALOG, 'large acme').map((m) => m.id)).toEqual(['acme/sol-large']);
	});

	it('puts a name that starts with the query before one that only holds it', () => {
		expect(searchModels(CATALOG, 'sol').map((m) => m.id)).toEqual([
			'acme/sol-large',
			'acme/sol-small',
			'cirrus/sol-large',
			'borealis/big-sol',
		]);
	});

	it('returns nothing for an empty query or no match', () => {
		expect(searchModels(CATALOG, '   ')).toEqual([]);
		expect(searchModels(CATALOG, 'nimbus')).toEqual([]);
	});
});

describe('modelMenuItems', () => {
	it('lists the suggested models with the field empty, the one in use checked', () => {
		const [row] = modelMenuItems(choice());
		expect(row.label).toBe('Model');
		expect(row.search?.placeholder).toBe('Search models');
		expect(row.submenu?.map((m) => [m.id, m.checked, m.description])).toEqual([
			['acme/sol-large', true, 'Your default'],
			['acme/sol-small', false, undefined],
		]);
	});

	it('keeps a pick from the search in the list, above the suggested models', () => {
		const [row] = modelMenuItems(choice('borealis/luna-pro'));
		expect(row.submenu?.map((m) => [m.id, m.checked])).toEqual([
			['borealis/luna-pro', true],
			['acme/sol-large', false],
			['acme/sol-small', false],
		]);
	});

	it('searches the whole catalog, and a result sets the chat\'s model', () => {
		const models = choice();
		const [row] = modelMenuItems(models);
		const results = row.search!.results('luna');
		expect(results.map((r) => [r.id, r.description])).toEqual([['borealis/luna-pro', 'borealis/luna-pro']]);
		void results[0].action!();
		expect(models.selected?.id).toBe('borealis/luna-pro');
	});

	it('shows with no suggested models, as long as the catalog has two', () => {
		state.suggested = [];
		expect(modelMenuItems(choice())).toHaveLength(1);
		state.catalog = CATALOG.slice(0, 1);
		expect(modelMenuItems(choice())).toEqual([]);
	});

	it('offers no choice with your own AI key, under a ChatGPT plan, or before either is known', () => {
		state.byoKey = true;
		expect(modelMenuItems(choice())).toEqual([]);
		state.byoKey = false;
		state.plan = 'answering';
		expect(modelMenuItems(choice())).toEqual([]);
		state.plan = 'unknown';
		expect(modelMenuItems(choice())).toEqual([]);
		state.plan = 'none';
		state.loaded = false;
		expect(modelMenuItems(choice())).toEqual([]);
	});
});
