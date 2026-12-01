<script lang="ts">
	/**
	 * What you told your Inbox, newest first: each "Don't bring…" you chose
	 * from an item's ⋯ menu or its row menu, and each "Bring all of it" from a
	 * person's page (`app_inbox_rules`). Remove takes a rule back, and your
	 * Inbox goes back to what it brings on its own. The list starts empty;
	 * there is nothing to set up here.
	 */
	import { onMount } from 'svelte';
	import { getInboxRules, removeInboxRule, type InboxRule } from '$lib/api/client';
	import { waitingStore } from '$lib/stores/waiting.svelte';

	let rules = $state<InboxRule[]>([]);
	let loaded = $state(false);
	let error = $state<string | null>(null);

	async function load() {
		try {
			rules = await getInboxRules();
			loaded = true;
			error = null;
		} catch {
			error = "Your server couldn't load what you told your Inbox.";
		}
	}
	onMount(() => void load());

	async function remove(rule: InboxRule) {
		const before = rules;
		rules = rules.filter((r) => r.id !== rule.id);
		try {
			await removeInboxRule(rule.id);
			void waitingStore.load();
		} catch {
			rules = before;
			error = "Your server couldn't remove that. It is still in place.";
		}
	}

	const day = (iso: string) => new Date(iso).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
</script>

{#if loaded || error}
	<section>
		<h2 class="settings-label">What you told your Inbox</h2>
		<p class="sec-hint">
			Choose "Don't bring…" in a message's, an email's or an invite's ⋯ menu, or bring all of someone's mail from their
			page, and it shows here. Remove one to go back to what your Inbox brings on its own.
		</p>
		{#if loaded && rules.length === 0}
			<p class="empty">Nothing yet.</p>
		{/if}
		<ul class="list">
			{#each rules as r (r.id)}
				<li class="row">
					<span class="name">{r.sentence}</span>
					<span class="when">{day(r.created_at)}</span>
					<button type="button" class="remove" onclick={() => void remove(r)}>Remove</button>
				</li>
			{/each}
		</ul>
		{#if error}
			<p class="field-error" role="alert">{error}</p>
		{/if}
	</section>
{/if}

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.sec-hint,
	.field-error {
		margin: 0;
		max-width: 60ch;
		font-size: var(--text-caption);
	}
	.sec-hint {
		color: var(--color-foreground-subtle);
	}
	.field-error {
		color: var(--color-error);
	}
	.list {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 12px;
		min-height: 40px;
	}
	.name {
		flex: 1 1 auto;
		min-width: 0;
		font-size: var(--text-body);
		color: var(--color-foreground);
	}
	.when {
		flex: none;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	.remove {
		flex: none;
		height: 28px;
		padding: 0 8px;
		border: 0;
		border-radius: var(--radius-sm);
		background: none;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-primary);
		cursor: pointer;
	}
	.remove:hover {
		background: var(--hover-bg);
	}
	.empty {
		margin: 0;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
</style>
