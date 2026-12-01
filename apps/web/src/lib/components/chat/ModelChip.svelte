<!--
	The model for a new chat, picked in the composer before the first message.

	It shows the model the chat will use, your default from Settings unless
	you change it here, and its menu lists the models Virtues suggests plus
	your default. A pick applies to this chat while it is open: it rides on
	each turn (`ModelChoiceController.idForWire`), and the box checks it
	against its catalog. Settings stays where the default changes.

	Hidden when the choice would not hold: with your own AI key, or while a
	ChatGPT plan answers chat, the turn goes somewhere the catalog's ids do not
	name. Hidden too until there are two models to choose between.
-->
<script lang="ts">
	import { onMount } from "svelte";
	import Icon from "$lib/components/Icon.svelte";
	import { contextMenu, type ContextMenuItem } from "$lib/stores/contextMenu.svelte";
	import { modelSlots, SLOTS } from "$lib/stores/modelSlots.svelte";
	import { getInitializationPromise, getModelById } from "$lib/stores/models.svelte";
	import type { ModelOption } from "$lib/config/models";
	import type { ModelChoiceController } from "./state/modelChoice.svelte";

	let { models }: { models: ModelChoiceController } = $props();

	let open = $state(false);
	/** Whether the menu was open as this press began: the menu closes itself
	 *  on a press outside it, so the click alone cannot tell. */
	let wasOpen = false;

	onMount(() => {
		void getInitializationPromise();
		void modelSlots.load();
		void modelSlots.loadPlan();
	});

	const standard = SLOTS.find((s) => s.key === "standard")!;

	/** The suggested models, then your default if it is not among them. */
	const options = $derived.by(() => {
		const ids = modelSlots.suggestedFor(standard).map((m) => m.model_id);
		if (models.prefilledId && !ids.includes(models.prefilledId)) ids.unshift(models.prefilledId);
		return ids.map((id) => getModelById(id)).filter((m): m is ModelOption => !!m);
	});

	const holds = $derived(modelSlots.loaded && !modelSlots.byoKey && modelSlots.plan === "none");
	const shown = $derived(holds && options.length >= 2 && !!models.selected);

	function pick(el: HTMLElement) {
		if (wasOpen) {
			wasOpen = false;
			return;
		}
		const r = el.getBoundingClientRect();
		const items: ContextMenuItem[] = options.map((m) => ({
			id: m.id,
			label: m.displayName,
			description: m.id === models.prefilledId ? "Your default" : undefined,
			role: "menuitemradio",
			checked: m.id === models.selected?.id,
			action: () => {
				models.selected = m;
			},
		}));
		open = true;
		contextMenu.show({ x: r.left, y: r.top }, items, {
			anchor: { x: r.left, y: r.top, width: r.width, height: r.height },
			placement: "top-start",
		});
	}

	// The menu closes itself; follow it so the next press opens it again.
	$effect(() => {
		if (open && !contextMenu.visible) open = false;
	});
</script>

{#if shown}
	<button
		type="button"
		class="model-chip"
		class:open
		aria-haspopup="menu"
		aria-expanded={open}
		title="Choose the model for this chat"
		onpointerdown={() => (wasOpen = open)}
		onclick={(e) => {
			e.stopPropagation();
			pick(e.currentTarget);
		}}
	>
		<span class="name">{models.selected?.displayName}</span>
		<Icon icon="mynaui:chevron-down" width="13" style="color: inherit" />
	</button>
{/if}

<style>
	.model-chip {
		display: inline-flex;
		align-items: center;
		gap: 3px;
		max-width: 14rem;
		height: 28px;
		padding: 0 8px 0 10px;
		border: none;
		border-radius: 999px;
		background: none;
		font: inherit;
		font-family: var(--font-sans);
		font-size: var(--text-small, 13px);
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.model-chip:hover,
	.model-chip.open {
		color: var(--color-foreground);
		background: var(--fill-bg, var(--color-surface-overlay));
	}
	.name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
