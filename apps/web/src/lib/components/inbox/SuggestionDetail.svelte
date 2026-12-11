<script lang="ts">
	/**
	 * A project your server suggests, with what it rests on: the name the
	 * project would have, a sentence on why, and the lines from your own
	 * record that led to it. Each line opens where it came from. Setup's last
	 * step asks the same thing in the same words.
	 *
	 * Nothing is made until you say so. "Don't suggest this" sets the suggestion aside,
	 * and your server does not make it again.
	 */
	import { Button, TextAction } from '$lib';
	import type { ProjectSuggestion } from '$lib/api/client';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';

	let {
		suggestion,
		compact = false,
		docked = false,
		onStart,
		onNotNow,
	}: {
		suggestion: ProjectSuggestion;
		/** Under the suggestion's own row, which already says its name. */
		compact?: boolean;
		/** The host shows the two answers under the page, so the page leaves them out. */
		docked?: boolean;
		onStart: () => void;
		onNotNow: () => void;
	} = $props();

	function open(route: string) {
		windowShellStore.openTabFromRoute(route, { focusExisting: true });
	}
</script>

<div class="suggest">
	{#if !compact}<h2 class="name">{suggestion.name}</h2>{/if}
	<p class="fact">Your server suggests this project.</p>
	{#if suggestion.brief}<p class="brief">{suggestion.brief}</p>{/if}
	{#if suggestion.evidence.length > 0}
		<div class="rests">
			<h3 class="label">What it rests on</h3>
			<ul>
				{#each suggestion.evidence as e, i (i)}
					<li>
						{#if e.route}
							{@const route = e.route}
							<TextAction inline onclick={() => open(route)}>{e.text}</TextAction>
						{:else}
							{e.text}
						{/if}
					</li>
				{/each}
			</ul>
		</div>
	{/if}
	{#if !docked}
		<div class="replies">
			<Button variant="secondary" onclick={onStart}>Start this project</Button>
			<span class="later"><TextAction quiet onclick={onNotNow}>Don't suggest this</TextAction></span>
		</div>
	{/if}
</div>

<style>
	.suggest {
		display: flex;
		flex-direction: column;
		gap: 16px;
		max-width: 560px;
	}
	.name {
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
	.brief {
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
