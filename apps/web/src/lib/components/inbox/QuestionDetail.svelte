<script lang="ts">
	/**
	 * One question from your server, asked on a map that fills the right
	 * side. The map shows where your phone was during the place's stays and
	 * the named places nearby. The callout on the place holds everything: the
	 * place, the question, why your server asks, and the answers. Pressing a
	 * nearby pin moves the callout there to ask about that place instead.
	 *
	 * An answer shows what was saved in the callout for a moment before the
	 * map moves on, so you see it land. Y and N answer a yes or no question.
	 *
	 * A tap on an answer saves it. Where the answer can be a name, one line
	 * takes it. The answers all look alike, so the callout does not lean
	 * toward one. "Not now" sets the question aside for a week.
	 */
	import { Button, Input, TextAction } from '$lib';
	import Icon from '$lib/components/Icon.svelte';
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
	/** What was just saved, shown before the map moves on. */
	let saved = $state<string | null>(null);
	$effect(() => {
		void question.key;
		chosen = null;
		name = '';
		saved = null;
	});

	/** How long the saved line shows before the next place, in ms. */
	const SAVED_MS = 700;
	/** What an answer saved, in a few words. */
	function savedWords(a: PlaceAnswer): string {
		switch (a.kind) {
			case 'home':
				return 'Saved as home.';
			case 'work':
				return 'Saved as where you work.';
			case 'name':
				return `Saved as ${a.name}.`;
			case 'passing':
				return 'Saved as passing through.';
			case 'later':
				return 'Set aside for a week.';
			default:
				return 'Noted.';
		}
	}
	/** Show what an answer saved, then hand it on. */
	function answer(a: PlaceAnswer) {
		if (saved) return;
		saved = savedWords(a);
		setTimeout(() => onAnswer(a), SAVED_MS);
	}
	// Y and N answer a yes-or-no question, when no field has the keys.
	function onKey(e: KeyboardEvent) {
		if (saved || e.metaKey || e.ctrlKey || e.altKey || e.repeat) return;
		if (e.target instanceof Element && e.target.closest('input, textarea, [contenteditable="true"], [role="dialog"], [role="menu"]')) return;
		const label = e.key === 'y' ? 'Yes' : e.key === 'n' ? 'No' : null;
		const r = label ? question.replies.find((x) => x.label === label) : null;
		if (!r || choice) return;
		e.preventDefault();
		answer(r.answer);
	}

	const place = $derived(question.place);
	const pins = $derived(place.naming.candidates.filter((c) => c.name !== place.rejected_match).map((c) => ({ name: c.name, lat: c.lat, lon: c.lon })));
	const choice = $derived(chosen ? place.naming.candidates.find((c) => c.name === chosen) ?? null : null);
	/** Only a question about what a place was can be answered with a nearby pin. */
	const canChoose = $derived(place.ask === 'place');
	const why = $derived(reasonLine(place.reason));

	function submit(e: SubmitEvent) {
		e.preventDefault();
		const typed = name.trim();
		if (typed) answer({ kind: 'name', name: typed });
	}
	function openDay() {
		if (place.best_day) windowShellStore.openTabFromRoute(`/day/${place.best_day}`, { focusExisting: true });
	}
</script>

{#snippet callout()}
	<div class="ask">
		{#if saved}
			<p class="saved" role="status"><Icon icon="mynaui:check" width="18" /> {saved}</p>
		{:else if choice}
			<p class="place">{choice.name}</p>
			<p class="text">Were you here?</p>
			<div class="replies">
				<Button variant="secondary" onclick={() => answer({ kind: 'name', name: choice.name, category: choice.category })}>Yes</Button>
				<Button variant="secondary" onclick={() => (chosen = null)}>Back</Button>
			</div>
		{:else}
			<div class="head">
				<p class="place">{question.about}</p>
				{#if !compact}<p class="text">{question.text}</p>{/if}
				<p class="why">
					{#if why}{why}{/if}
					{question.context}.
					{#if place.best_day}<TextAction inline onclick={openDay}>See that day</TextAction>{/if}
				</p>
			</div>
			<div class="replies">
				{#each question.replies as r (r.label)}
					{@const key = r.label === 'Yes' ? 'y' : r.label === 'No' ? 'n' : undefined}
					<Button variant="secondary" tip={key ? r.label : undefined} tipKey={key} onclick={() => answer(r.answer)}>{r.label}</Button>
				{/each}
				<span class="later"><TextAction quiet onclick={() => answer({ kind: 'later' })}>Not now</TextAction></span>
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

<svelte:window onkeydown={onKey} />

<!-- One map for every question: it flies from place to place. -->
<div class="question" class:compact>
	<PlaceMap
		center={{ lat: place.latitude, lon: place.longitude }}
		points={place.points ?? []}
		{pins}
		{chosen}
		onChoose={canChoose ? (n) => (chosen = n) : undefined}
		height={compact ? 320 : undefined}
		{callout}
	/>
</div>

<style>
	.question {
		height: 100%;
	}
	.question.compact {
		height: auto;
	}
	.ask {
		display: flex;
		flex-direction: column;
		gap: 14px;
	}
	.head {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.place {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		font-weight: 400;
		line-height: 28px;
		color: var(--color-foreground);
		overflow-wrap: anywhere;
	}
	.text {
		margin: 0;
		font-size: var(--text-body);
		line-height: 22px;
		color: var(--color-foreground);
	}
	.why {
		margin: 2px 0 0;
		font-size: var(--text-small);
		line-height: 19px;
		color: var(--color-foreground-muted);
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
	.saved {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0;
		font-size: var(--text-body);
		line-height: 22px;
		color: var(--color-foreground);
		animation: rise var(--motion-enter) var(--ease-premium) both;
	}
	.saved :global(svg) {
		color: var(--color-primary);
	}
	@keyframes rise {
		from {
			opacity: 0;
			transform: translateY(4px);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.saved {
			animation: none;
		}
	}
	.hint {
		margin: 0;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
</style>
