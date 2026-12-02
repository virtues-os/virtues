/**
 * The model for a new chat, picked from the composer's + menu before the
 * first message. The menu lists the models Virtues suggests plus your
 * default, with a check on the one the chat will use. A pick applies to
 * this chat while it is open: it rides on each turn
 * (`ModelChoiceController.idForWire`), and the server checks it against its
 * catalog. Settings stays where the default changes.
 *
 * No choice is offered when it would not hold: with your own AI key, or
 * while a ChatGPT plan answers chat, the turn goes somewhere the catalog's
 * ids do not name. None is offered either until there are two models to
 * choose between.
 */
import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
import { modelSlots, SLOTS } from '$lib/stores/modelSlots.svelte';
import { getInitializationPromise, getModelById } from '$lib/stores/models.svelte';
import type { ModelOption } from '$lib/config/models';
import type { ModelChoiceController } from './state/modelChoice.svelte';

/** Ask for what the menu reads, so it is there by the first press of +. */
export function loadModelChoices() {
	void getInitializationPromise();
	void modelSlots.load();
	void modelSlots.loadPlan();
}

/** The Model row of the + menu with its submenu, or nothing when no choice would hold. */
export function modelMenuItems(models: ModelChoiceController): ContextMenuItem[] {
	const standard = SLOTS.find((s) => s.key === 'standard')!;
	// The suggested models, then your default if it is not among them.
	const ids = modelSlots.suggestedFor(standard).map((m) => m.model_id);
	if (models.prefilledId && !ids.includes(models.prefilledId)) ids.unshift(models.prefilledId);
	const options = ids.map((id) => getModelById(id)).filter((m): m is ModelOption => !!m);
	const holds = modelSlots.loaded && !modelSlots.byoKey && modelSlots.plan === 'none';
	if (!holds || options.length < 2 || !models.selected) return [];
	return [
		{
			id: 'model',
			label: 'Model',
			icon: 'mynaui:sparkles',
			submenu: options.map((m) => ({
				id: m.id,
				label: m.displayName,
				description: m.id === models.prefilledId ? 'Your default' : undefined,
				role: 'menuitemradio' as const,
				checked: m.id === models.selected?.id,
				action: () => {
					models.selected = m;
				},
			})),
		},
	];
}
