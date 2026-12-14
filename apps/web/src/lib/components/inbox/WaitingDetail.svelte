<script lang="ts">
	/**
	 * The page of something that waits on you in the Inbox: a message, an
	 * email or an invite. It shows the thing itself, in its own form: a
	 * message's last few turns as a conversation, an email's subject and
	 * first lines, an invite's time and place. Nothing your server wrote sits
	 * above it.
	 *
	 * Its answers are Open, Done and Later. Beside the Inbox's list they are
	 * the steps under the page (`docked`); under its own row they are buttons
	 * here.
	 *
	 * Open answers it where it lives (Messages, Gmail, the calendar). Done is
	 * for an answer your server cannot see, given in person or by phone.
	 * Later takes it out until a time you pick. The ⋯ menu at the top right
	 * says why it is here and offers "Don't bring…": from this person, for
	 * this project, or the whole kind (`dontBringChoices`).
	 */
	import type { Waiting } from '$lib/api/client';
	import { Button, IconButton } from '$lib';
	import Popover from '$lib/floating/primitives/Popover.svelte';
	import RemindChoices from '$lib/components/tasks/RemindChoices.svelte';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { openExternal } from '$lib/tauri/bridge';
	import { dontBringChoices } from '$lib/inbox/rules';
	import { WAITING_OPEN } from '$lib/inbox/items';
	import { waitingStore } from '$lib/stores/waiting.svelte';

	let {
		waiting,
		compact = false,
		docked = false,
		onDone,
		onLater,
	}: {
		waiting: Waiting;
		/** Drawn under its row in a narrow pane, as on a phone: tighter, with its buttons free to wrap. */
		compact?: boolean;
		/** The host shows the answers under the page, so the page leaves them out. */
		docked?: boolean;
		onDone: () => void;
		onLater: (when: Date) => void;
	} = $props();

	const project = $derived(waiting.project_id ? (projectStore.projects.find((p) => p.id === waiting.project_id) ?? null) : null);

	let whyOpen = $state(false);
	const choices = $derived(dontBringChoices(waiting, project?.name ?? null));
	let laterOpen = $state(false);

	const when = (iso: string, opts: Intl.DateTimeFormatOptions) => new Date(iso).toLocaleString(undefined, opts);
	const span = $derived.by(() => {
		if (waiting.kind !== 'invite') return '';
		const day = when(waiting.occurred_at, { weekday: 'long', month: 'long', day: 'numeric' });
		const from = when(waiting.occurred_at, { hour: 'numeric', minute: '2-digit' });
		const to = waiting.ended_at ? when(waiting.ended_at, { hour: 'numeric', minute: '2-digit' }) : null;
		return to ? `${day}, ${from} to ${to}` : `${day}, ${from}`;
	});
</script>

<article class="waiting" class:compact aria-label={waiting.kind === 'message' ? `Messages with ${waiting.who}` : waiting.title}>
	<div class="more">
		<Popover bind:open={whyOpen} placement="bottom-end" offset={4}>
			{#snippet trigger({ toggle })}
				<IconButton icon="mynaui:dots" label="More" haspopup="dialog" expanded={whyOpen} onclick={toggle} />
			{/snippet}
			{#snippet children()}
				<div class="menu">
					<p class="why">{waiting.why}</p>
					{#each choices as c (c.label)}
						<button
							type="button"
							class="choice"
							onclick={() => {
								whyOpen = false;
								void waitingStore.dontBring(c.rule, c.label);
							}}
						>
							{c.label}
						</button>
					{/each}
				</div>
			{/snippet}
		</Popover>
	</div>

	<p class="crumb">
		<Icon icon="mynaui:user" width="16" />
		<span>{waiting.who}</span>
		{#if project}
			<span aria-hidden="true">/</span>
			<ProjectGlyph project={project} size={14} tinted />
			<span>{project.name}</span>
		{/if}
	</p>

	{#if waiting.kind === 'message'}
		<ol class="chat" aria-label="The last messages">
			{#each waiting.turns as t, i (i)}
				<li class="b" class:me={t.from_me}>{t.body}</li>
			{/each}
		</ol>
	{:else if waiting.kind === 'email'}
		<h2 class="h2">{waiting.title}</h2>
		{#if waiting.preview}<p class="body">{waiting.preview}</p>{/if}
	{:else}
		<h2 class="h2">{waiting.title}</h2>
		<dl class="props">
			<dt>When</dt>
			<dd>{span}</dd>
			{#if waiting.location}
				<dt>Where</dt>
				<dd>{waiting.location}</dd>
			{/if}
			<dt>From</dt>
			<dd>{waiting.who}</dd>
		</dl>
	{/if}

	{#if !docked}
	<div class="acts">
		{#if waiting.open_url}
			{@const url = waiting.open_url}
			<Button variant="primary" onclick={() => void openExternal(url)}>{WAITING_OPEN[waiting.kind]}</Button>
		{/if}
		<Button variant="secondary" onclick={onDone}>Done</Button>
		<Popover bind:open={laterOpen} placement="bottom-start" offset={4}>
			{#snippet trigger({ toggle })}
				<Button variant="ghost" onclick={toggle}>Later</Button>
			{/snippet}
			{#snippet children()}
				<div class="later-menu">
					<RemindChoices
						onPick={(w) => {
							laterOpen = false;
							onLater(w);
						}}
					/>
				</div>
			{/snippet}
		</Popover>
	</div>
	{/if}
</article>

<style>
	/* The right side's one reading column, as a task's page has: the same
	   measure and the same left edge, so stepping between kinds does not
	   move the words. */
	.waiting {
		position: relative;
		max-width: 720px;
		margin: 0 auto;
		padding: 40px 48px 64px;
		box-sizing: border-box;
	}
	.compact {
		padding: 12px 0 16px;
	}
	.compact .crumb {
		margin-bottom: 12px;
		/* Clear of the ⋯ button, which sits at this line's end. */
		padding-right: 32px;
	}
	.compact .acts {
		margin-top: 16px;
		flex-wrap: wrap;
	}
	.compact .more {
		top: 4px;
		right: 0;
	}
	.more {
		position: absolute;
		top: 36px;
		right: 40px;
	}
	.menu {
		display: flex;
		flex-direction: column;
		min-width: 240px;
		max-width: 320px;
		padding: 4px;
	}
	.choice {
		height: 32px;
		padding: 0 8px;
		border: 0;
		border-radius: var(--radius-sm);
		background: none;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground);
		text-align: left;
		cursor: pointer;
	}
	.choice:hover {
		background: var(--hover-bg);
	}
	.why {
		margin: 0 0 4px;
		padding: 8px;
		border-bottom: 1px solid var(--color-border-subtle);
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.crumb {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0 0 24px;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	.chat {
		display: flex;
		flex-direction: column;
		gap: 6px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.b {
		align-self: flex-start;
		max-width: 75%;
		padding: 8px 16px;
		border-radius: var(--radius-xl);
		background: var(--color-surface-elevated);
		color: var(--color-foreground);
		font-size: var(--text-body);
		line-height: 1.4;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.b.me {
		align-self: flex-end;
		background: var(--color-primary);
		color: var(--color-surface);
	}
	.h2 {
		margin: 0 0 16px;
		font-family: var(--font-serif);
		font-size: var(--text-title);
		font-weight: 400;
		line-height: 40px;
		color: var(--color-foreground);
		overflow-wrap: anywhere;
	}
	.compact .h2 {
		font-size: var(--text-heading);
		line-height: 28px;
	}
	.body {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--md-body-size, 18px);
		line-height: 1.5;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.props {
		display: grid;
		grid-template-columns: 96px 1fr;
		row-gap: 8px;
		margin: 0;
	}
	.props dt {
		color: var(--color-foreground-muted);
	}
	.props dd {
		margin: 0;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.acts {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-top: 28px;
	}
	.later-menu {
		padding: 4px;
	}
	@media (max-width: 640px) {
		.waiting {
			padding: 24px 16px;
		}
	}
</style>
