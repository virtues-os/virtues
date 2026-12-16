<script lang="ts">
	/**
	 * A change your server suggests, on its own page in the Inbox. It starts
	 * with the star and who it is from ("Suggested by Virtues", "A question
	 * from Virtues"), then what it is, where it came from (each record opens
	 * where it came from), and the answers. Nothing changes until you answer.
	 * "Not now" sets it aside, and your server does not suggest it again.
	 *
	 * A task shows its project and due date as properties, then Add task.
	 * A question after you took a few similar records out of a project
	 * (`description`) shows the project, then Stop adding them.
	 * A question about a name (`who`) shows the texts it asks about, then
	 * offers up to two people who have it, each with why, then "Me" and
	 * "Someone new". Choosing one means the name stands for them in
	 * conversations with that person from now on.
	 */
	import { Button, TextAction } from '$lib';
	import type { Suggestion } from '$lib/api/client';
	import VirtuesMark from '$lib/components/projects/VirtuesMark.svelte';
	import { dueLabel } from '$lib/tasks/due';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import NameInTexts from './NameInTexts.svelte';

	let {
		change,
		compact = false,
		docked = false,
		onAccept,
		onAnswer,
		onNotNow,
	}: {
		change: Suggestion;
		/** Under the suggestion's own row, which already says what it is. */
		compact?: boolean;
		/** The host shows Add task and Not now under the page, so the page leaves them out. */
		docked?: boolean;
		onAccept: () => void;
		/** For a `who` question: the person chosen, or null for someone else. */
		onAnswer: (personId: string | null) => void;
		onNotNow: () => void;
	} = $props();

	const who = $derived(change.kind === 'who');
	/** The answer that says the name means you (`api::suggestions::ME`). */
	const ME = 'me';
	/** Whether records like the ones you removed should stop being added. */
	const stops = $derived(change.kind === 'description');
	const title = $derived(change.kind === 'task' ? (change.payload.title ?? change.sentence) : change.sentence);
	/** The sentence says more than the title: why your server suggests it. */
	const why = $derived(change.kind === 'task' && change.payload.title && change.sentence !== change.payload.title ? change.sentence : null);
	const [first, ...rest] = $derived(change.evidence);
	/** Up to two people, as the question shows them. */
	const people = $derived((change.payload.options ?? []).slice(0, 2));
	/** The conversation a `who` question was heard in: its route is `/record/<type>/<session id>`. */
	const conversationId = $derived(who && change.payload.route ? (change.payload.route.split('/')[3] ?? null) : null);

	function open(route: string) {
		windowShellStore.open(route, { focusExisting: true });
	}
</script>

<div class="change" class:compact>
	{#if !compact}
		<div class="eyebrow"><VirtuesMark />{who ? 'A question from Virtues' : 'Suggested by Virtues'}</div>
		<h2 class="title">{title}</h2>
	{/if}
	{#if first}
		<p class="from">
			From <TextAction inline onclick={() => open(first.route)}>{first.text}</TextAction>{#each rest as e, i (i)}{i === rest.length - 1 ? ' and ' : ', '}<TextAction
					inline
					onclick={() => open(e.route)}>{e.text}</TextAction
				>{/each}.
		</p>
	{/if}
	{#if why}<p class="why-line">{why}</p>{/if}
	{#if who && conversationId && change.payload.word && !compact}<NameInTexts {conversationId} word={change.payload.word} />{/if}

	{#if !who && (change.project_id || change.payload.due_on)}
		<dl class="props" aria-label="Properties">
			{#if change.project_id}
				<div class="prop">
					<dt>Project</dt>
					<dd><TextAction inline onclick={() => open(`/project/${change.project_id}`)}>{change.project_name}</TextAction></dd>
				</div>
			{/if}
			{#if change.payload.due_on}
				<div class="prop">
					<dt>Due</dt>
					<dd>{dueLabel(change.payload.due_on, null)}</dd>
				</div>
			{/if}
		</dl>
	{/if}

	{#if who}
		<div class="people">
			{#each people as o (o.person_id)}
				<button type="button" class="person" onclick={() => onAnswer(o.person_id)}>
					<span class="initial" aria-hidden="true">{o.name.slice(0, 1)}</span>
					<span class="person-words"><span class="person-name">{o.name}</span><span class="person-why">{o.why}</span></span>
				</button>
			{/each}
			<button type="button" class="person" onclick={() => onAnswer(ME)}>
				<span class="initial" aria-hidden="true">{change.payload.word?.slice(0, 1) ?? 'M'}</span>
				<span class="person-words"><span class="person-name">Me</span><span class="person-why">They were writing to you.</span></span>
			</button>
			<button type="button" class="person" onclick={() => onAnswer(null)}>
				<span class="initial" aria-hidden="true">+</span>
				<span class="person-words"
					><span class="person-name">Someone new</span>{#if change.payload.word}<span class="person-why">Add a person named {change.payload.word}.</span>{/if}</span
				>
			</button>
		</div>
		{#if !docked}<div class="replies"><TextAction quiet onclick={onNotNow}>Not now</TextAction></div>{/if}
	{:else if !docked}
		<div class="replies">
			<Button variant="primary" onclick={onAccept}>{stops ? 'Stop adding them' : 'Add task'}</Button>
			<TextAction quiet onclick={onNotNow}>Not now</TextAction>
		</div>
	{/if}
</div>

<style>
	.change {
		display: flex;
		flex-direction: column;
		max-width: 560px;
	}
	.eyebrow {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.title {
		margin: 8px 0 0;
		font-family: var(--font-serif);
		font-size: var(--text-title);
		font-weight: 400;
		line-height: 40px;
		color: var(--color-foreground);
	}
	.from {
		margin: 8px 0 0;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.compact .from {
		margin-top: 0;
	}
	.why-line {
		margin: 20px 0 0;
		padding-left: 16px;
		border-left: 2px solid var(--color-border);
		font-size: var(--text-label);
		line-height: 24px;
		color: var(--color-foreground);
	}
	.props {
		display: flex;
		flex-direction: column;
		margin: 20px 0 0;
		font-size: var(--text-label);
		line-height: 20px;
	}
	.prop {
		display: flex;
		align-items: center;
		gap: 12px;
		min-height: 32px;
	}
	dt {
		flex: 0 0 104px;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	dd {
		margin: 0;
		color: var(--color-foreground);
	}
	/* A question's answers: a card for each person, then Someone new. */
	.people {
		display: flex;
		flex-direction: column;
		gap: 8px;
		max-width: 420px;
		margin-top: 24px;
	}
	.person {
		display: flex;
		align-items: center;
		gap: 12px;
		min-height: 56px;
		padding: 8px 16px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		background: var(--color-page);
		font: inherit;
		text-align: left;
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.person:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.initial {
		display: grid;
		place-items: center;
		flex: none;
		width: 20px;
		height: 20px;
		border-radius: var(--radius-full);
		background: var(--fill-bg);
		font-size: var(--text-caption);
		color: var(--color-foreground);
	}
	.person-words {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.person-name {
		font-size: var(--text-body);
		line-height: 24px;
		color: var(--color-foreground);
	}
	.person-why {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.replies {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 16px;
		margin-top: 24px;
	}
	.people + .replies {
		margin-top: 16px;
	}
	@media (prefers-reduced-motion: reduce) {
		.person {
			transition: none;
		}
	}
</style>
