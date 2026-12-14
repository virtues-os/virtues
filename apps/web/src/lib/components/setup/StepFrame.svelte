<!--
	One step's page: a title, at most one sentence under it, the step itself,
	then the ways on. Setup and the recovery screens use it. It draws nothing
	of its own; setup.css sets the column and the buttons. Inside Setup's
	page the ways on stand at its bottom right, the main one last, so
	Continue is in the same place on every step.

	Back comes first among the ways on, as a quiet text action, when the
	page around the step offers one (`setBack`): Setup's page does, for the
	steps that have a step before them to go back to. A step with its own
	Back (Server's phases) doesn't take it.
-->
<script lang="ts" module>
	import { getContext, setContext } from "svelte";

	type Back = { readonly to: (() => void) | null };
	const KEY = Symbol("setup-back");

	/** Offer Back to every StepFrame under this component. `back.to` is read
	 *  each time the frame draws, so it can change from step to step. */
	export function setBack(back: Back): void {
		setContext(KEY, back);
	}
</script>

<script lang="ts">
	import type { Snippet } from "svelte";
	import TextAction from "$lib/components/TextAction.svelte";

	interface Props {
		title?: string;
		/** One sentence. Longer than that belongs in the step itself or nowhere. */
		subtitle?: string;
		children?: Snippet;
		actions?: Snippet;
		/** This step draws its own Back. */
		ownBack?: boolean;
	}

	let { title, subtitle, children, actions, ownBack = false }: Props = $props();

	const back = getContext<Back | undefined>(KEY);
	const goBack = $derived(ownBack ? null : (back?.to ?? null));
</script>

<section class="setup-column">
	{#if title}<h1>{title}</h1>{/if}
	{#if subtitle}<p class="setup-lead">{subtitle}</p>{/if}
	{@render children?.()}
	{#if actions || goBack}
		<div class="setup-actions setup-ways">
			{#if goBack}<TextAction quiet onclick={goBack}>Back</TextAction>{/if}
			{@render actions?.()}
		</div>
	{/if}
</section>
