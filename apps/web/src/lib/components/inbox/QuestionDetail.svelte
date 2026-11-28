<script lang="ts">
	/**
	 * One question from your server, asked on the map. The map shows where
	 * your phone was during the place's stays and the named places nearby;
	 * the question sits in a callout on the place, and pressing a nearby pin
	 * moves the callout there to ask about that place instead. Under the map,
	 * one line says why your server asks and how long you were there.
	 *
	 * A tap on an answer saves it. Where the answer can be a name, one line
	 * takes it. The answers all look alike, so the callout does not lean
	 * toward one. "Not now" sets the question aside for a week.
	 */
	import { Button, Input, TextAction } from '$lib';
	import PlaceMap from '$lib/components/inbox/PlaceMap.svelte';
	import { reasonLine, type PlaceAnswer, type Question } from '$lib/inbox/questions';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';

	let {
		question,
		compact = false,
		onAnswer,
	}: {
		question: Question;
		/** Under the question's own row, in a narrow pane: a shorter map. */
		compact?: boolean;
		onAnswer: (answer: PlaceAnswer) => void;
	} = $props();

	let name = $state('');
	/** The nearby place the callout is on, when you chose one. */
	let chosen = $state<string | null>(null);
	$effect(() => {
		void question.key;
		chosen = null;
		name = '';
	});

	const place = $derived(question.place);
	const pins = $derived(place.naming.candidates.filter((c) => c.name !== place.rejected_match).map((c) => ({ name: c.name, lat: c.lat, lon: c.lon })));
	const choice = $derived(chosen ? place.naming.candidates.find((c) => c.name === chosen) ?? null : null);
	/** Only a question about what a place was can be answered with a nearby pin. */
	const canChoose = $derived(place.ask === 'place');
	const why = $derived(reasonLine(place.reason));

	function submit(e: SubmitEvent) {
		e.preventDefault();
		const typed = name.trim();
		if (typed) onAnswer({ kind: 'name', name: typed });
	}
	function openDay() {
		if (place.best_day) windowShellStore.openTabFromRoute(`/day/${place.best_day}`, { focusExisting: true });
	}
</script>

{#snippet callout()}
	<div class="ask">
		{#if choice}
			<p class="text">Were you at {choice.name}?</p>
			<div class="replies">
				<Button variant="secondary" onclick={() => onAnswer({ kind: 'name', name: choice.name, category: choice.category })}>Yes</Button>
				<Button variant="secondary" onclick={() => (chosen = null)}>Back</Button>
			</div>
		{:else}
			{#if !compact}<p class="text">{question.text}</p>{/if}
			<div class="replies">
				{#each question.replies as r (r.label)}
					<Button variant="secondary" onclick={() => onAnswer(r.answer)}>{r.label}</Button>
				{/each}
				<span class="later"><TextAction quiet onclick={() => onAnswer({ kind: 'later' })}>Not now</TextAction></span>
			</div>
			{#if question.typed}
				<form class="typed" onsubmit={submit}>
					<Input bind:value={name} label={question.typed.label} />
					<span><Button type="submit" variant="secondary" disabled={!name.trim()}>Save</Button></span>
				</form>
			{/if}
			{#if canChoose && pins.length > 0}
				<p class="hint">Or press a place on the map.</p>
			{/if}
		{/if}
	</div>
{/snippet}

<div class="question" class:compact>
	{#key question.key}
		<PlaceMap
			center={{ lat: place.latitude, lon: place.longitude }}
			points={place.points ?? []}
			{pins}
			{chosen}
			onChoose={canChoose ? (n) => (chosen = n) : undefined}
			height={compact ? 300 : 440}
			{callout}
		/>
	{/key}
	<p class="notes">
		{#if why}{why}{/if}
		{question.context}.
		{#if place.best_day}<TextAction inline onclick={openDay}>See that day</TextAction>{/if}
	</p>
</div>

<style>
	.question {
		display: flex;
		flex-direction: column;
		gap: 12px;
		max-width: 720px;
	}
	.ask {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.text {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		font-weight: 400;
		line-height: 24px;
		color: var(--color-foreground);
	}
	.replies {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
	}
	.later {
		margin-left: 4px;
	}
	.typed {
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.hint {
		margin: 0;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
	.notes {
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
</style>
