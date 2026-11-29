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
	 *
	 * Choosing a thing opens a strip under its paragraph with its thread and
	 * what you can do: Done or Later for a task, and Open for anything. A
	 * thing you settle stays in its sentence, muted, until you leave, and its
	 * strip offers Undo. From 6 PM the letter closes with what you settled and
	 * what is still open from today.
	 *
	 * The box at the end writes back: what you type opens in a new chat beside
	 * the letter, and the letter keeps it under "You wrote back".
	 */
	import { Button, Input } from '$lib';
	import { askVirtues } from '$lib/stores/pendingPrompt.svelte';
	import type { ProjectSummary, TaskLink } from '$lib/api/client';
	import type { InboxItem } from '$lib/inbox/items';
	import { isReady } from '$lib/inbox/graph';
	import { composeLetter, inSentence, LETTER_RANGES, letterStamp, moreBeyond, RANGE_LABEL, type LetterRange } from '$lib/inbox/letter';
	import { EVENING_HOUR, eveningClose, laterDay, SETTLED_SAID, type Settled } from '$lib/inbox/letter-settle';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { tasksStore } from '$lib/stores/tasks.svelte';
	import { isClosed, toggleTaskDone } from '$lib/tasks/actions';
	import { toast } from 'svelte-sonner';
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
	/** The thing whose strip is open. */
	let sel = $state<string | null>(null);
	/** What you settled this visit, by key: the thing as it was, what became of it, and how to take it back. */
	let settled = $state<Map<string, { item: InboxItem; how: Settled; day: string; undo: () => Promise<void> }>>(new Map());
	let busy = $state<string | null>(null);
	/** What you are writing back, and what you wrote this visit. */
	let reply = $state('');
	let wrote = $state<string[]>([]);
	/** Bumped on each send, so the box starts empty again. */
	let sent = $state(0);
	function writeBack(e: KeyboardEvent) {
		if (e.key !== 'Enter' || e.isComposing) return;
		const text = reply.trim();
		if (!text) return;
		e.preventDefault();
		askVirtues(text, null, { beside: true });
		wrote = [...wrote, text];
		reply = '';
		sent += 1;
	}
	/** The things the letter is written from: the Inbox, and what you settled here, kept in its sentence. */
	const shownItems = $derived([...items.filter((it) => !settled.has(it.key)), ...[...settled.values()].map((s) => s.item)]);
	/** The answers you gave this visit, newest last, by the question's key. */
	let said = $state<{ key: string; asked: string; text: string }[]>([]);

	const names = $derived(new Map(threads.map((t) => [t.id, t.name])));
	const letter = $derived(
		composeLetter({
			items: shownItems,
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
		choose(key);
	}
	const choose = (key: string) => (sel = sel === key ? null : key);
	const paraHas = (para: { pieces: { item?: InboxItem }[]; ask?: InboxItem }, key: string | null) =>
		!!key && (para.pieces.some((p) => p.item?.key === key) || para.ask?.key === key);
	const byKey = $derived(new Map(shownItems.map((it) => [it.key, it])));

	function remember(it: InboxItem, how: Settled, day: string, undo: () => Promise<void>) {
		settled = new Map(settled).set(it.key, { item: it, how, day, undo });
	}
	async function done(it: InboxItem) {
		const task = it.task;
		if (!task || busy) return;
		busy = it.key;
		await toggleTaskDone(task);
		busy = null;
		if (!isClosed(tasksStore.find(task.id) ?? task)) return;
		remember(it, 'done', '', () => toggleTaskDone({ ...task, status: 'done' }));
	}
	async function later(it: InboxItem) {
		const task = it.task;
		if (!task || busy) return;
		const before = { due_on: task.due_on, planned_at: task.planned_at };
		const day = laterDay(task.due_on, now);
		busy = it.key;
		try {
			await tasksStore.update(task.id, { due_on: day, planned_at: null });
			remember(it, 'later', day, async () => {
				await tasksStore.update(task.id, before);
			});
		} catch (e) {
			toast.error("Your server couldn't move that task", { description: e instanceof Error ? e.message : undefined });
		} finally {
			busy = null;
		}
	}
	async function undo(key: string) {
		const s = settled.get(key);
		if (!s || busy) return;
		busy = key;
		try {
			await s.undo();
			const next = new Map(settled);
			next.delete(key);
			settled = next;
		} catch (e) {
			toast.error("Your server couldn't put that back", { description: e instanceof Error ? e.message : undefined });
		} finally {
			busy = null;
		}
	}

	// ── the evening close ──────────────────────────────────────────────────
	const evening = $derived(range === 'day' && now.getHours() >= EVENING_HOUR);
	const todayKeys = $derived(new Set((letter.parts.find((p) => p.key === 'today')?.paras ?? []).flatMap((p) => p.pieces.flatMap((x) => (x.item ? [x.item.key] : [])))));
	const closing = $derived.by(() => {
		if (!evening) return '';
		const inLine = (it: InboxItem) => inSentence(it.title, namesOf(it));
		const kept = [...settled.values()].filter((s) => s.how === 'done').map((s) => inLine(s.item));
		const open = shownItems.filter((it) => todayKeys.has(it.key) && it.task && !settled.has(it.key)).map(inLine);
		return eveningClose(kept, open);
	});
</script>

{#snippet strip(it: InboxItem)}
	{@const thread = threadOf(it)}
	{@const s = settled.get(it.key)}
	{@const task = it.task && !isReady(it) ? it.task : null}
	<div class="strip" transition:fade>
		{#if thread}<span class="tile" style:background={projectColor(thread)}></span>{/if}
		<span class="s-title">{it.title}</span>
		<span class="s-sub">{s ? SETTLED_SAID[s.how](s.day, now) : (thread?.name ?? (it.task ? 'No thread' : (it.meta ?? '')))}</span>
		<span class="grow"></span>
		{#if s}
			<Button variant="secondary" loading={busy === it.key} onclick={() => undo(it.key)}>Undo</Button>
		{:else}
			{#if task}
				<Button loading={busy === it.key} onclick={() => done(it)}>Done</Button>
				<Button variant="secondary" disabled={!!busy} onclick={() => later(it)}>Later</Button>
			{/if}
			<Button variant="ghost" onclick={() => onPick(it.key)}>Open</Button>
		{/if}
	</div>
{/snippet}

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
											class:on={key === picked || key === sel}
											class:set={settled.has(key)}
											role="button"
											tabindex="0"
											data-inbox-key={key}
											onclick={() => choose(key)}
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
							{#if paraHas(para, sel) && byKey.get(sel ?? '')}
								{@render strip(byKey.get(sel ?? '')!)}
							{/if}
						{/each}
					</section>
				{/each}

				{#if closing}
					<section class="part" in:fade>
						<h2 class="lab">This evening</h2>
						<p class="para">{closing}</p>
					</section>
				{/if}

				{#if beyond && range !== 'month'}
					<p class="para hint">{range === 'day' ? 'Week and Month show what comes after today.' : 'Month shows what comes later.'}</p>
				{/if}

				{#if answered.length || wrote.length}
					<section class="part" in:fade>
						<h2 class="lab">You wrote back</h2>
						{#each answered as s (s.key)}
							<p class="para mine">{s.asked} {s.text}.</p>
						{/each}
						{#each wrote as text, i (i)}
							<p class="para mine">{text}</p>
							<p class="para">It opened in a new chat beside this letter.</p>
						{/each}
					</section>
				{/if}

				<div class="write">
					{#key sent}
						<Input label="Write back" placeholder="For example, move the ladder to next week" value={reply} oninput={(e) => (reply = (e.target as HTMLInputElement).value)} onkeydown={writeBack} />
					{/key}
				</div>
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

	/* Settled here: it keeps its place in the sentence, in the quieter ink. */
	.it.set {
		color: var(--color-foreground-muted);
	}

	/* What you can do with the chosen thing, under its paragraph. */
	.strip {
		display: flex;
		align-items: center;
		gap: 8px;
		min-height: 44px;
		box-sizing: border-box;
		margin: 0 -12px 12px;
		padding: 4px 8px 4px 12px;
		border: 1px solid var(--color-border-subtle);
		border-radius: var(--radius-lg);
		background: var(--fill-bg);
		font-family: var(--font-sans);
		font-size: var(--text-small);
	}
	.tile {
		flex: none;
		width: 12px;
		height: 12px;
		border-radius: var(--radius-xs);
	}
	.s-title {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--color-foreground);
	}
	.s-sub {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-family: var(--font-serif);
		font-size: var(--text-label);
		color: var(--color-foreground-muted);
	}
	.grow {
		flex: 1 1 auto;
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

	.write {
		margin-top: 32px;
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
