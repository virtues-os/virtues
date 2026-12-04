/**
 * The model for a new chat, picked from the composer's + menu before the
 * first message. The Model row opens a submenu with a search field. With the
 * field empty it lists the models Virtues suggests, your default, and your
 * pick if it is none of those, with a check on the one the chat will use.
 * Typing searches every language model the server's catalog lists
 * (`/api/models`), by name or id. A pick applies to this chat while it is
 * open: it rides on each turn (`ModelChoiceController.idForWire`), and the
 * server checks it against the same catalog. Settings stays where the
 * default changes.
 *
 * No choice is offered when it would not hold: with your own AI key, or
 * while a ChatGPT plan answers chat, the turn goes somewhere the catalog's
 * ids do not name. None is offered either until the catalog has two models
 * to choose between.
 */
import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
import { modelSlots, SLOTS } from '$lib/stores/modelSlots.svelte';
import { getInitializationPromise, getModelById, getModels } from '$lib/stores/models.svelte';
import type { ModelOption } from '$lib/config/models';
import type { ModelChoiceController } from './state/modelChoice.svelte';

/** Ask for what the menu reads, so it is there by the first press of +. */
export function loadModelChoices() {
	void getInitializationPromise();
	void modelSlots.load();
	void modelSlots.loadPlan();
}

/**
 * The models whose name or id holds every word of `query`, in any order and
 * any case. A name that starts with the query comes first, then a name with
 * a word that starts with it, then the rest; ties keep the catalog's order.
 */
export function searchModels(models: ModelOption[], query: string): ModelOption[] {
	const words = query.toLocaleLowerCase().split(/\s+/).filter(Boolean);
	if (words.length === 0) return [];
	const whole = words.join(' ');
	const rank = (m: ModelOption) => {
		const name = m.displayName.toLocaleLowerCase();
		if (name.startsWith(whole)) return 0;
		return name.split(/[\s\-/.:]+/).some((w) => w.startsWith(words[0])) ? 1 : 2;
	};
	return models
		.filter((m) => {
			const text = `${m.displayName} ${m.id}`.toLocaleLowerCase();
			return words.every((w) => text.includes(w));
		})
		.map((m, i) => ({ m, i, r: rank(m) }))
		.sort((a, b) => a.r - b.r || a.i - b.i)
		.map((x) => x.m);
}

/** The Model row of the + menu with its submenu, or nothing when no choice would hold. */
export function modelMenuItems(models: ModelChoiceController): ContextMenuItem[] {
	const all = getModels();
	const holds = modelSlots.loaded && !modelSlots.byoKey && modelSlots.plan === 'none';
	if (!holds || all.length < 2 || !models.selected) return [];

	const row = (m: ModelOption, description?: string): ContextMenuItem => ({
		id: m.id,
		label: m.displayName,
		description: m.id === models.prefilledId ? 'Your default' : description,
		role: 'menuitemradio',
		checked: m.id === models.selected?.id,
		action: () => {
			models.selected = m;
		},
	});

	// With the field empty: your pick and your default if they are not
	// among the suggested models, then the suggested models.
	const standard = SLOTS.find((s) => s.key === 'standard')!;
	const ids = modelSlots.suggestedFor(standard).map((m) => m.model_id);
	for (const id of [models.prefilledId, models.selected.id]) {
		if (id && !ids.includes(id)) ids.unshift(id);
	}
	const shown = ids.map((id) => getModelById(id)).filter((m): m is ModelOption => !!m);

	return [
		{
			id: 'model',
			label: 'Model',
			icon: 'mynaui:sparkles',
			submenu: shown.map((m) => row(m)),
			search: {
				placeholder: 'Search models',
				// Many models share a name across providers, so a result shows its id.
				results: (query) => searchModels(all, query).map((m) => row(m, m.id)),
				empty: 'No model matches that. Try part of its name or its provider.',
			},
		},
	];
}
