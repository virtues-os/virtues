<script lang="ts">
	/**
	 * The Inbox as a letter to you: a date stamp, a lede, and a few short
	 * parts in prose, with each thing you have woven into the sentences as a
	 * link. It runs the full width of the Inbox in one centered column at a
	 * reading measure. Day, Week and Month pick how far it looks.
	 *
	 * `composeLetter` (`$lib/inbox/letter`) writes every sentence from the
	 * Inbox's items, so the letter is always current. A question from your
	 * server carries its one-tap answers inline. Once the question leaves the
	 * Inbox, your answer shows under "You wrote back" until you leave. A save
	 * that fails puts the question back, and its answers with it.
	 */
	import { Button } from '$lib';
	import type { ProjectSummary, TaskLink } from '$lib/api/client';
	import type { InboxItem } from '$lib/inbox/items';
	import { composeLetter, LETTER_RANGES, letterStamp, moreBeyond, RANGE_LABEL, type LetterRange } from '$lib/inbox/letter';
	import type { PlaceAnswer, Reply } from '$lib/inbox/questions';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { fade } from '$lib/utils/transitions';
	import Segmented from '../Segmented.svelte';

	let {
		items,
		picked = null,
		onPick,
		threadOf,
		threads,
		now,
		onAnswer,
		nameOf,
		onNew,
	}: {
		items: InboxItem[];
		picked?: string | null;
		onPick: (key: string) => void;
		threadOf: (it: InboxItem) => ProjectSummary | null;
		threads: ProjectSummary[];
		now: Date;
		/** Answer a question from your server with one of its one-tap replies. */
		onAnswer?: (item: InboxItem, answer: PlaceAnswer) => void;
		/** A person's or a place's name, so a title that starts with it keeps its capital. */
		nameOf?: (link: TaskLink) => string;
		/** Start a new task. The empty letter offers it only when this is set. */
		onNew?: () => void;
	} = $props();

	let range = $state<LetterRange>('day');
	/** The answers you gave this visit, newest last, by the question's key. */
	let said = $state<{ key: string; asked: string; text: string }[]>([]);

	const names = $derived(new Map(threads.map((t) => [t.id, t.name])));
	const letter = $derived(
		composeLetter({
			items,
			range,
			now,
			threadName: (id) => names.get(id) ?? items.map(threadOf).find((t) => t?.id === id)?.name ?? null,
			threadOrder: threads.map((t) => t.id),
			names: namesOf,
		}),
	);

	function namesOf(it: InboxItem): string[] {
		// The names a title may start with: who and where the task is tied to.
		// A thread's name is left out, since it is often a common word ("Move").
		const out: string[] = [];
		const t = it.task;
		if (t && nameOf) {
			const links: TaskLink[] = [...(t.also_about ?? [])];
			if (t.person_id) links.push({ kind: 'person', id: t.person_id });
			if (t.place_id) links.push({ kind: 'place', id: t.place_id });
			if (t.org_id) links.push({ kind: 'org', id: t.org_id });
			if (t.thing_id) links.push({ kind: 'thing', id: t.thing_id });
			for (const l of links) if (l.kind !== 'thread') out.push(nameOf(l));
		}
		return out;
	}
	const beyond = $derived(moreBeyond(items, range));
	/** An answer counts once its question has left the Inbox, so a failed save shows the question again. */
	const present = $derived(new Set(items.map((it) => it.key)));
	const answered = $derived(said.filter((s) => !present.has(s.key)));
	/** Nothing at all is waiting, in any range. */
	const empty = $derived(items.every((it) => it.reminded));
	/** Everything there is waits on a reminder. The Inbox sends these only when it lists reminded things. */
	const allReminded = $derived(items.length > 0 && empty);

	/** One-tap answers fit inline. A question that takes a typed name opens on the side. */
	const inlineReplies = (it: InboxItem): Reply[] => (it.question && !it.question.typed && it.question.replies.length <= 3 ? it.question.replies : []);

	function answer(it: InboxItem, r: Reply) {
		said = [...said.filter((s) => s.key !== it.key), { key: it.key, asked: it.question?.text ?? it.title, text: r.label }];
		onAnswer?.(it, r.answer);
	}

	function pickKey(e: KeyboardEvent, key: string) {
		if (e.key !== 'Enter' && e.key !== ' ') return;
		e.preventDefault();
		onPick(key);
	}
</script>

<div class="letter-view">
	<div class="top">
		<Segmented label="How far the letter looks" value={range} options={LETTER_RANGES.map((r) => ({ value: r, label: RANGE_LABEL[r] }))} onchange={(r) => (range = r)} />
	</div>

	<div class="scroll">
		{#if empty && !answered.length}
			<article class="letter" aria-label="Letter">
				<div class="stamp">{letterStamp('day', now)}</div>
				{#if allReminded}
					<h1 class="lede">Nothing needs you until a reminder brings something back.</h1>
					<p class="para first">The things you asked to be reminded of come back to this letter on their day.</p>
				{:else}
					<h1 class="lede">Your letter has nothing in it yet.</h1>
					<p class="para first">Your server writes this letter from your tasks, your threads and what it notices. Add a task, or connect a source for it to read.</p>
					<div class="actions">
						{#if onNew}<Button variant="primary" onclick={onNew}>New task</Button>{/if}
						<Button variant="secondary" onclick={() => windowShellStore.openTabFromRoute('/sources', { focusExisting: true })}>Add a source</Button>
					</div>
				{/if}
			</article>
		{:else}
			<article class="letter" aria-label="Letter">
				<div class="stamp">{letter.stamp}</div>
				<h1 class="lede">{letter.lede}</h1>

				{#each letter.parts as part (part.key)}
					<section class="part" in:fade>
						<h2 class="lab">{part.name}</h2>
						{#each part.paras as para, i (i)}
							<p class="para">
								{#each para.pieces as piece, j (j)}
									{#if piece.item}
										{@const key = piece.item.key}
										<span
											class="it"
											class:on={key === picked}
											role="button"
											tabindex="0"
											data-inbox-key={key}
											onclick={() => onPick(key)}
											onkeydown={(e) => pickKey(e, key)}>{piece.text}</span
										>
									{:else}{piece.text}{/if}
								{/each}
								{#if para.ask && onAnswer}
									{@const ask = para.ask}
									{#each inlineReplies(ask) as r (r.label)}
										<button type="button" class="ans" onclick={() => answer(ask, r)}>{r.label}</button>
									{/each}
								{/if}
							</p>
						{/each}
					</section>
				{/each}

				{#if beyond && range !== 'month'}
					<p class="para hint">{range === 'day' ? 'Week and Month show what comes after today.' : 'Month shows what comes later.'}</p>
				{/if}

				{#if answered.length}
					<section class="part" in:fade>
						<h2 class="lab">You wrote back</h2>
						{#each answered as s (s.key)}
							<p class="para mine">{s.asked} {s.text}.</p>
						{/each}
					</section>
				{/if}
			</article>
		{/if}
	</div>
</div>

<style>
	.letter-view {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
		background: var(--color-page);
	}

	/* The range row stays above the letter on the page's own ground, so the
	   text never shows through it. */
	.top {
		position: relative;
		z-index: 1;
		display: flex;
		justify-content: flex-end;
		flex: none;
		padding: 8px 12px;
		background: var(--color-page);
	}

	.scroll {
		flex: 1 1 auto;
		min-height: 0;
		overflow-y: auto;
		padding: 0 16px;
	}

	.letter {
		max-width: 620px;
		margin: 0 auto;
		padding: 40px 0 96px;
	}

	.stamp {
		font-family: var(--font-sans);
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}

	.lede {
		margin: 12px 0 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-title);
		line-height: 1.18;
		color: var(--color-foreground);
	}

	.part {
		margin-top: 32px;
	}

	.lab {
		margin: 0 0 8px;
		font-family: var(--font-sans);
		font-weight: 400;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}

	.para {
		margin: 0 0 12px;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 1.7;
		color: var(--color-foreground-muted);
	}

	.para.first {
		margin-top: 24px;
	}

	.para.hint {
		margin-top: 32px;
		font-family: var(--font-sans);
		font-size: var(--text-small);
		color: var(--color-foreground-subtle);
	}

	.para.mine {
		color: var(--color-foreground);
	}

	.it {
		color: var(--color-foreground);
		cursor: pointer;
		border-radius: var(--radius-sm);
		padding: 4px 0;
		-webkit-box-decoration-break: clone;
		box-decoration-break: clone;
		transition:
			background-color var(--motion-hover-out, 200ms) var(--ease-premium),
			color var(--motion-hover-out, 200ms) var(--ease-premium);
	}

	.it:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in, 80ms);
	}

	.it.on {
		background: var(--active-bg);
	}

	.ans {
		display: inline-block;
		height: 24px;
		margin-left: 8px;
		padding: 0 12px;
		border: 1px solid var(--color-border-subtle);
		border-radius: var(--radius-md);
		background: var(--color-surface);
		color: var(--color-primary);
		font-family: var(--font-sans);
		font-size: var(--text-small);
		line-height: 22px;
		vertical-align: 2px;
		cursor: pointer;
		transition: background-color var(--motion-hover-out, 200ms) var(--ease-premium);
	}

	.ans:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in, 80ms);
	}

	.actions {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-top: 28px;
	}

	@media (prefers-reduced-motion: reduce) {
		.it,
		.ans {
			transition: none;
		}
	}
</style>
