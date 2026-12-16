<!--
	NameInTexts: the texts a "Who is …?" question asks about, as bubbles, so
	you can answer without opening the conversation. The latest text that
	names the word is outlined, with a few texts on each side.
-->
<script lang="ts">
	import { getConversation, type ConversationTurn } from '$lib/conversations/api';

	let { conversationId, word }: { conversationId: string; word: string } = $props();

	/** Texts shown before and after the one that names the word. */
	const AROUND = 3;

	let turns = $state<ConversationTurn[] | null>(null);
	let at = $state<string | null>(null);

	/** The word as a whole word, so "Paul" doesn't match "Paula". */
	const names = (body: string | null, w: string) => !!body && new RegExp(`(^|[^\\p{L}])${w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}($|[^\\p{L}])`, 'iu').test(body);

	$effect(() => {
		const id = conversationId;
		const w = word;
		turns = null;
		at = null;
		getConversation(id, { peek: true })
			.then((c) => {
				if (id !== conversationId || w !== word) return;
				const all = c.exchanges.flatMap((e) => e.turns);
				let i = -1;
				for (let k = all.length - 1; k >= 0; k--) if (names(all[k].body, w)) { i = k; break; }
				if (i < 0) return;
				at = all[i].id;
				turns = all.slice(Math.max(0, i - AROUND), i + AROUND + 1);
			})
			// The question still works without them: the From line opens the conversation.
			.catch(() => (turns = null));
	});
</script>

{#if turns}
	<ol class="thread" aria-label="The texts it asks about">
		{#each turns as t (t.id)}
			<li class="row" class:mine={t.from_me}>
				<span class="bubble" class:this={t.id === at}>{(t.body ?? '').replace(/￼/g, '').trim() || 'An attachment'}</span>
			</li>
		{/each}
	</ol>
{/if}

<style>
	.thread {
		list-style: none;
		margin: 16px 0 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.row {
		display: flex;
		justify-content: flex-start;
	}
	.row.mine {
		justify-content: flex-end;
	}
	.bubble {
		max-width: 80%;
		padding: 6px 12px;
		border-radius: var(--radius-xl) var(--radius-xl) var(--radius-xl) var(--radius-xs);
		background: var(--color-surface-elevated);
		color: var(--color-foreground);
		font-size: var(--text-label);
		line-height: 20px;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	/* The same bubbles a message record draws (`MessageRecord`). */
	.mine .bubble {
		border-radius: var(--radius-xl) var(--radius-xl) var(--radius-xs) var(--radius-xl);
		background: color-mix(in srgb, var(--color-primary) 30%, var(--color-surface));
	}
	.bubble.this {
		outline: 2px solid var(--color-primary);
	}
</style>
