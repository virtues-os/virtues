<script lang="ts">
	/**
	 * One question from your server about a place. A strip of map on top
	 * shows where your phone was and the named places nearby, lettered as the
	 * rows below it. Under the map: when you were there, the question, why
	 * your server asks, the places to pick from, a line for your own words,
	 * and what else happened on that visit ("That afternoon"), so you can tell
	 * where you were.
	 *
	 * Your own words are checked against the places near it (`typedMatch`):
	 * "the bagel place" offers "Corner Bakery & Bagels" to use with one tap,
	 * and Save keeps your words when you would rather.
	 *
	 * A name you typed with a note in it ("that bakery / by the ferry") is
 * asked about once, with your words in the line to edit and "Keep this
 * name" beside Not now.
 *
 * An answer shows what it saved, with Undo, for a few seconds before it
	 * is sent and the Inbox moves on. Moving to something else sooner sends
	 * it then. Y and N answer a yes or no question.
	 */
	import { onDestroy, untrack } from 'svelte';
	import { Button, Input, TextAction } from '$lib';
	import Icon from '$lib/components/Icon.svelte';
	import PlaceMap from '$lib/components/inbox/PlaceMap.svelte';
	import {
		clueLine,
		clueTime,
		distance,
		placesNear,
		reasonLine,
		sameWords,
		typedMatch,
		visitDay,
		visitPart,
		visitWhen,
		type PlaceAnswer,
		type PlaceCandidate,
		type PlacePick,
		type Question,
	} from '$lib/inbox/questions';
	import { questionsStore } from '$lib/stores/questions.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { listPeople, type WikiPersonListItem } from '$lib/wiki/api';

	let {
		question,
		compact = false,
		onAnswer,
	}: {
		question: Question;
		/** Under the question's own row, in a narrow pane: a shorter map, one column. */
		compact?: boolean;
		onAnswer: (answer: PlaceAnswer) => void;
	} = $props();

	/** How long an answer can be undone before it is sent, in ms. */
	const UNDO_MS = 4000;
	/** How long "Not now" shows before the Inbox moves on, in ms. */
	const LATER_MS = 700;
	const LETTERS = 'ABCD';

	let name = $state('');
	/** The pick chosen, by name. */
	let chosen = $state<string | null>(null);
	/** A place your own words found, used in place of them. */
	let found = $state<PlacePick | null>(null);
	/** What an answer saved, shown before it is sent. */
	let saved = $state<{ answer: PlaceAnswer; line: string; detail: string | null; undo: boolean } | null>(null);
	let timer: ReturnType<typeof setTimeout> | null = null;
	/** The question an answer not yet sent belongs to. */
	let pendingFor: Question | null = null;

	/** Send an answer still waiting, without moving the Inbox on. */
	function sendWaiting() {
		if (timer) clearTimeout(timer);
		timer = null;
		const q = pendingFor;
		const a = saved?.answer;
		pendingFor = null;
		if (q && a) void questionsStore.answer(q, a);
	}

	let shownKey = '';
	$effect(() => {
		const key = question.key;
		untrack(() => {
			if (key === shownKey) return;
			sendWaiting();
			shownKey = key;
			chosen = question.preselect;
			name = question.prefill;
			found = null;
			saved = null;
			whose = null;
		});
	});
	onDestroy(sendWaiting);

	/** What an answer saved, in a few words, and a line on what follows from it. */
	function savedWords(a: PlaceAnswer): { line: string; detail: string | null } {
		switch (a.kind) {
			case 'home':
				return { line: 'Saved as home.', detail: null };
			case 'work':
				return { line: 'Saved as where you work.', detail: null };
			case 'name':
				return { line: `Saved as ${a.name}.`, detail: `From now on your server calls it ${a.name}.` };
			case 'passing':
				return { line: 'Saved as not important.', detail: 'Your server will not ask about it again.' };
			case 'later':
				return { line: 'Set aside for a week.', detail: null };
			case 'keep_name':
				return { line: 'Kept the name.', detail: null };
			default:
				return { line: 'Noted.', detail: null };
		}
	}

	/** Show what an answer saved, then send it and move on. */
	function answer(a: PlaceAnswer) {
		if (saved) return;
		const undo = a.kind !== 'later';
		saved = { answer: a, ...savedWords(a), undo };
		pendingFor = question;
		timer = setTimeout(
			() => {
				timer = null;
				if (!pendingFor) return;
				pendingFor = null;
				onAnswer(a);
			},
			undo ? UNDO_MS : LATER_MS,
		);
	}
	function undo() {
		if (timer) clearTimeout(timer);
		timer = null;
		pendingFor = null;
		saved = null;
	}

	let root = $state<HTMLElement | null>(null);
	// Y and N answer a yes-or-no question, when no field has the keys and
	// its tab is the one on screen: a kept tab stays mounted, hidden.
	function onKey(e: KeyboardEvent) {
		if (saved || e.metaKey || e.ctrlKey || e.altKey || e.repeat) return;
		if (!root?.checkVisibility({ visibilityProperty: true, contentVisibilityAuto: true })) return;
		if (e.target instanceof Element && e.target.closest('input, textarea, [contenteditable="true"], [role="dialog"], [role="menu"]')) return;
		const label = e.key === 'y' ? 'Yes' : e.key === 'n' ? 'No' : null;
		const r = label ? question.replies.find((x) => x.label === label) : null;
		if (!r) return;
		e.preventDefault();
		answer(r.answer);
	}

	const place = $derived(question.place);
	const visit = $derived(place.visit ?? null);
	const why = $derived(reasonLine(place.reason) ?? `${question.context}.`);
	/** The picks, and a place your words found after them. */
	const rows = $derived<PlacePick[]>(found && !question.picks.some((p) => p.name === found?.name) ? [...question.picks, found] : question.picks);
	const pins = $derived(rows.map((p, i) => ({ name: p.name, lat: p.lat, lon: p.lon, letter: LETTERS[i] })));
	const pick = $derived(chosen ? (rows.find((p) => p.name === chosen) ?? null) : null);
	const near = $derived(placesNear(place));
	/** The place your words most likely mean. */
	const match = $derived<PlaceCandidate | null>(name.trim() ? typedMatch(name, near) : null);
	/** Your words are that place's whole name. */
	const exact = $derived(!!match && sameWords(match.name, name));
	const typed = $derived(name.trim());
	const saveLabel = $derived(pick ? `Save ${pick.name}` : 'Save');

	function choose(n: string | null) {
		chosen = chosen === n ? null : n;
		if (chosen) name = '';
	}
	function useFound() {
		if (!match) return;
		found = { ...match, note: distance(match.meters) };
		chosen = match.name;
		name = '';
	}
	function submit(e: SubmitEvent) {
		e.preventDefault();
		if (pick) answer({ kind: 'name', name: pick.name, category: pick.category });
		else if (match && exact) answer({ kind: 'name', name: match.name, category: match.category });
		else if (typed) answer({ kind: 'name', name: typed });
	}
	/** "Someone's home": the words typed to find whose, or null while it is closed. */
	let whose = $state<string | null>(null);
	let people = $state<WikiPersonListItem[]>([]);
	/** The people your words find, best known first. */
	const whoseMatches = $derived.by(() => {
		const q = (whose ?? '').trim().toLowerCase();
		if (!q) return [];
		return people.filter((p) => p.name.toLowerCase().split(/\s+/).some((w) => w.startsWith(q)) || p.name.toLowerCase().startsWith(q)).slice(0, 5);
	});
	function openWhose() {
		whose = '';
		if (!people.length) listPeople().then((list) => (people = [...list].sort((a, b) => b.ref_count - a.ref_count))).catch(() => (people = []));
	}
	/** The place is their home: "Nick's place", linked to their page. */
	function homeOf(p: WikiPersonListItem) {
		const first = p.name.trim().split(/\s+/)[0] ?? p.name;
		answer({ kind: 'name', name: `${first}${first.endsWith('s') ? '’' : '’s'} place`, person_id: p.id });
	}
	function openDay() {
		const day = visit ? visitDay(visit).date : place.best_day;
		if (day) windowShellStore.open(`/day/${day}`, { focusExisting: true });
	}
</script>

<svelte:window onkeydown={onKey} />

<div class="question" class:compact bind:this={root}>
	<!-- One map for every question: it flies from place to place. -->
	<div class="strip">
		<PlaceMap
			center={{ lat: place.latitude, lon: place.longitude }}
			points={place.points ?? []}
			{pins}
			{chosen}
			onChoose={saved ? undefined : choose}
			height={compact ? 200 : undefined}
		/>
	</div>

	<div class="body">
		<div class="ask">
			<div class="head">
				<p class="when">{visit ? `${visitWhen(visit)} · ${place.title}` : place.title}</p>
				<h2 class="text">{question.text}</h2>
				<p class="why">{why}</p>
			</div>

			{#if saved}
				<div class="saved" role="status">
					<p class="saved-line"><Icon icon="mynaui:check" width="18" /> {saved.line}</p>
					{#if saved.detail}<p class="note">{saved.detail}</p>{/if}
					{#if saved.undo}<span><TextAction onclick={undo}>Undo</TextAction></span>{/if}
				</div>
			{:else if question.replies.length}
				<div class="actions">
					{#each question.replies as r (r.label)}
						{@const key = r.label === 'Yes' ? 'y' : r.label === 'No' ? 'n' : undefined}
						<Button variant="secondary" tip={key ? r.label : undefined} tipKey={key} onclick={() => answer(r.answer)}>{r.label}</Button>
					{/each}
					<TextAction onclick={() => answer({ kind: 'later' })}>Not now</TextAction>
				</div>
			{:else}
				<form class="form" onsubmit={submit}>
					{#if rows.length}
						<div class="picks" role="radiogroup" aria-label="Places nearby">
							{#each rows as p, i (p.name)}
								<button type="button" role="radio" aria-checked={chosen === p.name} class="pick" class:on={chosen === p.name} onclick={() => choose(p.name)}>
									<span class="letter" aria-hidden="true">{LETTERS[i]}</span>
									<span class="pick-name">{p.name}</span>
									<span class="note">{p.note}</span>
								</button>
							{/each}
						</div>
					{/if}
					{#if whose !== null}
						<div class="own">
							<Input bind:value={whose} label="Whose home?" placeholder="Type a name" />
							{#if whoseMatches.length}
								<div class="picks" role="list" aria-label="People">
									{#each whoseMatches as p (p.id)}
										<button type="button" class="pick" onclick={() => homeOf(p)}>
											<span class="letter" aria-hidden="true">{p.name.slice(0, 1)}</span>
											<span class="pick-name">{p.name}</span>
										</button>
									{/each}
								</div>
							{:else if whose.trim()}
								<p class="note">No one in your People by that name.</p>
							{/if}
						</div>
					{/if}
					{#if question.typed}
						<div class="own">
							<Input
								bind:value={name}
								label={question.typed.label}
								oninput={() => {
									chosen = null;
								}}
							/>
							{#if match && !exact}
								<p class="note">
									{match.name}, {distance(match.meters)} from here?
									<TextAction inline onclick={useFound}>Use it</TextAction>
								</p>
							{/if}
						</div>
					{/if}
					<div class="actions">
						<Button type="submit" variant="primary" disabled={!pick && !typed}>{saveLabel}</Button>
						<TextAction onclick={() => answer({ kind: 'later' })}>Not now</TextAction>
						{#if question.someone && whose === null}<TextAction onclick={openWhose}>Someone’s home</TextAction>{/if}
						{#if question.passing}<TextAction onclick={() => answer({ kind: 'passing' })}>Not important</TextAction>{/if}
						{#if question.keep}<TextAction onclick={() => answer({ kind: 'keep_name' })}>Keep this name</TextAction>{/if}
					</div>
				</form>
			{/if}
		</div>

		{#if visit}
			<section class="visit" aria-label="What else happened on that visit">
				<div class="visit-head">
					<span class="note">{visitPart(visit)}</span>
					<TextAction inline onclick={openDay}>See {visitDay(visit).name}</TextAction>
				</div>
				<ol class="lines">
					<li><span class="at">{clueTime(visit.started_at, visit.tz)}</span><span class="line">You arrived.</span></li>
					{#each visit.clues as c, i (i)}
						<li><span class="at">{clueTime(c.at, visit.tz)}</span><span class="line">{clueLine(c)}</span></li>
					{/each}
					<li><span class="at">{clueTime(visit.ended_at, visit.tz)}</span><span class="line">You left.</span></li>
				</ol>
			</section>
		{/if}
	</div>
</div>

<style>
	.question {
		display: flex;
		flex-direction: column;
		height: 100%;
	}
	.question.compact {
		height: auto;
	}
	.strip {
		flex: none;
		height: clamp(200px, 36%, 340px);
	}
	.compact .strip {
		height: auto;
	}
	.body {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		display: flex;
		flex-wrap: wrap;
		align-content: flex-start;
		gap: 48px;
		padding: 28px 32px 32px;
	}
	.compact .body {
		overflow: visible;
		gap: 28px;
		padding: 16px 0 8px;
	}
	.ask {
		flex: 0 1 360px;
		min-width: 260px;
		display: flex;
		flex-direction: column;
		gap: 20px;
	}
	.head {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.when,
	.note {
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.text {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-title);
		font-weight: 400;
		line-height: 38px;
		color: var(--color-foreground);
	}
	.compact .text {
		font-size: var(--text-heading);
		line-height: 28px;
	}
	.why {
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground);
	}
	.form {
		display: flex;
		flex-direction: column;
		gap: 20px;
	}
	.picks {
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.pick {
		display: flex;
		align-items: center;
		gap: 12px;
		margin: 0;
		padding: 8px 12px;
		border: 0;
		border-radius: var(--radius-md);
		background: none;
		font: inherit;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground);
		text-align: left;
		cursor: pointer;
	}
	.pick:hover {
		background: var(--hover-bg);
	}
	.pick.on {
		background: var(--active-bg);
	}
	.letter {
		display: grid;
		place-items: center;
		flex: none;
		box-sizing: border-box;
		width: 24px;
		height: 24px;
		border-radius: 50%;
		border: 1.5px solid var(--color-primary);
		color: var(--color-primary);
		font-size: var(--text-caption);
		line-height: 1;
	}
	.pick.on .letter {
		border-color: var(--color-foreground);
		background: var(--color-foreground);
		color: var(--color-page);
	}
	.pick-name {
		flex: 1;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.own {
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px 20px;
	}
	.saved {
		display: flex;
		flex-direction: column;
		gap: 6px;
		animation: rise var(--motion-enter) var(--ease-premium) both;
	}
	.saved-line {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0;
		font-size: var(--text-body);
		line-height: 24px;
		color: var(--color-foreground);
	}
	.saved-line :global(svg) {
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
	.visit {
		flex: 1 1 280px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.visit-head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: 12px;
	}
	.lines {
		display: flex;
		flex-direction: column;
		gap: 8px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.lines li {
		display: flex;
		gap: 16px;
	}
	.at {
		flex: none;
		width: 40px;
		font-size: var(--text-small);
		line-height: 24px;
		font-variant-numeric: tabular-nums;
		color: var(--color-foreground-muted);
	}
	.line {
		min-width: 0;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
		color: var(--color-foreground);
		overflow-wrap: anywhere;
	}
</style>
