<!--
	PersonConversations.svelte

	A person's message conversations, newest first: each one's title (or its
	day while it has none), when, and the first lines of its summary. Shown on
	the person page above the raw record. Nothing shows when your server has
	cut no conversations with them. No counts.
-->

<script lang="ts">
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import {
		conversationRoute,
		getPersonConversations,
		shortDay,
		type ConversationRow,
	} from '$lib/conversations/api';

	let { personId }: { personId: string } = $props();

	let rows = $state<ConversationRow[]>([]);
	let more = $state(false);
	let loadingMore = $state(false);
	const PAGE = 8;

	$effect(() => {
		const id = personId;
		rows = [];
		more = false;
		getPersonConversations(id)
			.then((r) => {
				rows = r.slice(0, PAGE);
				more = r.length > PAGE;
			})
			.catch(() => (rows = []));
	});

	async function showEarlier() {
		const last = rows[rows.length - 1];
		if (!last || loadingMore) return;
		loadingMore = true;
		try {
			const next = await getPersonConversations(personId, last.started_at);
			rows = [...rows, ...next.slice(0, PAGE)];
			more = next.length > PAGE;
		} finally {
			loadingMore = false;
		}
	}

	function open(e: MouseEvent, row: ConversationRow) {
		if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return;
		e.preventDefault();
		windowShellStore.openTabFromRoute(conversationRoute(row.id), { label: row.label });
	}
</script>

{#if rows.length > 0}
	<section class="section" id="conversations">
		<h2 class="section-title">Conversations</h2>
		<ul class="rows">
			{#each rows as row (row.id)}
				<li>
					<a class="row" href={conversationRoute(row.id)} onclick={(e) => open(e, row)}>
						<span class="line">
							<span class="label">{row.label}</span>
							<span class="day">{shortDay(row.started_at, row.timezone)}</span>
						</span>
						{#if row.summary}<span class="summary">{row.summary}</span>{/if}
					</a>
				</li>
			{/each}
		</ul>
		{#if more}
			<button class="earlier" onclick={showEarlier} disabled={loadingMore}>
				{loadingMore ? 'Loading…' : 'Show earlier'}
			</button>
		{/if}
	</section>
{/if}

<style>
	.section-title {
		font-family: var(--font-serif, Georgia, serif);
		font-size: 1.375rem;
		font-weight: 400;
		line-height: 1.35;
		color: var(--color-foreground);
		margin: 0 0 0.75rem;
	}

	.rows {
		list-style: none;
		padding: 0;
		margin: 0;
	}

	.row {
		display: block;
		padding: 12px 0;
		text-decoration: none;
		color: inherit;
	}

	.line {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: 16px;
	}

	.label {
		font-family: var(--font-serif);
		font-size: var(--text-body);
		color: var(--color-foreground);
	}

	.row:hover .label {
		color: var(--color-primary, var(--color-foreground));
	}

	.day {
		flex: none;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}

	.summary {
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
		margin-top: 4px;
		font-size: var(--text-label);
		line-height: 1.45;
		color: var(--color-foreground-muted);
	}

	.earlier {
		margin-top: 8px;
		padding: 0;
		border: 0;
		background: none;
		font-size: var(--text-label);
		color: var(--color-foreground-muted);
		cursor: pointer;
	}

	.earlier:hover {
		color: var(--color-foreground);
	}
</style>
