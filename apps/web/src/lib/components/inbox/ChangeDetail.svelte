<script lang="ts">
	/**
	 * A change your server suggests for one thread, from the morning pass:
	 * what it would do, the thread it is for, and the records it rests on.
	 * Each record opens where it came from. Nothing changes until you accept.
	 * "Not now" sets it aside, and your server does not suggest it again.
	 */
	import { Button, TextAction } from '$lib';
	import type { Suggestion } from '$lib/api/client';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';

	let {
		change,
		compact = false,
		onAccept,
		onNotNow,
	}: {
		change: Suggestion;
		/** Under the suggestion's own row, which already says what it is. */
		compact?: boolean;
		onAccept: () => void;
		onNotNow: () => void;
	} = $props();

	/** The accept button, in the words of what it does. */
	const ACCEPT: Record<Suggestion['kind'], string> = {
		task: 'Add the task',
		file: 'File it in the project',
		archive: 'Archive the project',
	};

	function open(route: string) {
		windowShellStore.openTabFromRoute(route, { focusExisting: true });
	}
</script>

<div class="change">
	{#if !compact}<h2 class="sentence">{change.sentence}</h2>{/if}
	{#if change.project_id}
		<p class="fact">
			Your server suggests this for
			<TextAction inline onclick={() => open(`/project/${change.project_id}`)}>{change.project_name}</TextAction>.
		</p>
	{/if}
	{#if change.kind === 'task' && change.payload.title}
		<p class="what">{change.payload.title}</p>
	{/if}
	{#if change.evidence.length > 0}
		<div class="rests">
			<h3 class="label">What it rests on</h3>
			<ul>
				{#each change.evidence as e, i (i)}
					<li><TextAction inline onclick={() => open(e.route)}>{e.text}</TextAction></li>
				{/each}
			</ul>
		</div>
	{/if}
	<div class="replies">
		<Button variant="secondary" onclick={onAccept}>{ACCEPT[change.kind]}</Button>
		<span class="later"><TextAction quiet onclick={onNotNow}>Not now</TextAction></span>
	</div>
</div>

<style>
	.change {
		display: flex;
		flex-direction: column;
		gap: 16px;
		max-width: 560px;
	}
	.sentence {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		font-weight: 400;
		line-height: 28px;
		color: var(--color-foreground);
	}
	.fact,
	.label {
		margin: 0;
		font-family: var(--font-sans);
		font-size: var(--text-label);
		font-weight: 400;
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.what {
		margin: 0;
		font-size: var(--text-body);
		line-height: 24px;
		color: var(--color-foreground);
	}
	.rests {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: 4px;
		margin: 0;
		padding-left: 20px;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground);
	}
	.replies {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
	}
	.later {
		margin-left: 8px;
	}
</style>
