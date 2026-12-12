<script lang="ts">
	/**
	 * WebHistory: the pages you visited in the Mac app's web pages, on a new
	 * web page under its address row (⌘Y opens one). Read from this Mac's
	 * history file (`web_pages/history.rs`), one row per address at its latest
	 * visit, grouped by day. Typing in the address filters it.
	 *
	 * Clear history deletes the visits from this Mac's file first, so none is
	 * sent again, then from your server through its delete path
	 * (`/api/web-history/clear`). Only the Virtues app's own visits: other
	 * browsers' history is theirs to clear.
	 */
	import TextAction from '$lib/components/TextAction.svelte';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import { webPages } from '$lib/stores/webPages.svelte';
	import { clearLocalWebHistory, listWebHistory, type WebVisit } from '$lib/tauri/webPages';
	import { clearWebHistory } from '$lib/api/deletions';
	import { ApiError } from '$lib/api/client';
	import { siteOf } from '$lib/utils/webAddress';
	import { whenLabel } from '$lib/settings/changes';

	let { id }: { id: string } = $props();

	let visits = $state<WebVisit[] | null>(null);
	let said = $state('');
	let clearButton = $state<HTMLElement | null>(null);

	const query = $derived((webPages.typed[id] ?? '').trim());

	const days = $derived.by(() => {
		const out: { label: string; visits: WebVisit[] }[] = [];
		for (const v of visits ?? []) {
			const label = whenLabel(new Date(v.at).toISOString());
			const last = out.at(-1);
			if (last?.label === label) last.visits.push(v);
			else out.push({ label, visits: [v] });
		}
		return out;
	});

	async function load(q: string) {
		try {
			visits = await listWebHistory(q);
		} catch (e) {
			visits = [];
			said = `Your history did not open. ${e}`;
		}
	}

	// Filter as you type, a beat after the last key.
	$effect(() => {
		const q = query;
		const t = setTimeout(() => void load(q), visits === null ? 0 : 120);
		return () => clearTimeout(t);
	});

	function open(url: string) {
		webPages.go(id, url);
	}

	function startOfToday(): Date {
		const d = new Date();
		d.setHours(0, 0, 0, 0);
		return d;
	}

	async function clear(since: Date | null) {
		said = '';
		try {
			await clearLocalWebHistory(since);
		} catch (e) {
			said = `Your history was not cleared. ${e}`;
			return;
		}
		await load(query);
		try {
			await clearWebHistory(since);
			said = 'Cleared.';
		} catch (e) {
			said =
				e instanceof ApiError && e.status === 404
					? 'Cleared on this Mac. Update your server to clear these pages there too.'
					: 'Cleared on this Mac. Your server did not answer, so it still has these pages. Try again.';
		}
	}

	function showClearMenu() {
		const r = clearButton?.getBoundingClientRect();
		if (!r) return;
		contextMenu.show({ x: r.left, y: r.bottom + 4 }, [
			{ id: 'clear-hour', label: 'The last hour', action: () => void clear(new Date(Date.now() - 3_600_000)) },
			{ id: 'clear-today', label: 'Today', action: () => void clear(startOfToday()) },
			{ id: 'clear-all', label: 'All history', action: () => void clear(null) },
		]);
	}

	const time = (at: number) => new Date(at).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
</script>

<div class="history">
	<div class="head">
		<h2>History</h2>
		<span bind:this={clearButton}>
			<TextAction onclick={showClearMenu}>Clear history</TextAction>
		</span>
	</div>
	{#if said}
		<p class="said" role="status">{said}</p>
	{/if}

	{#if visits && visits.length === 0}
		<p class="empty">{query ? 'No pages match.' : 'Pages you open show here.'}</p>
	{/if}

	{#each days as day (day.label)}
		<section>
			<h3>{day.label}</h3>
			<ul>
				{#each day.visits as v (v.url)}
					<li>
						<button class="row" onclick={() => open(v.url)} title={v.url}>
							<span class="title">{v.title || siteOf(v.url)}</span>
							<span class="site">{siteOf(v.url)}</span>
							<span class="time">{time(v.at)}</span>
						</button>
					</li>
				{/each}
			</ul>
		</section>
	{/each}
</div>

<style>
	.history {
		align-self: stretch;
		width: 100%;
		max-width: 640px;
		margin: 0 auto;
		padding: 24px 16px;
		overflow-y: auto;
	}

	.head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		margin-bottom: 16px;
	}

	h2 {
		font-size: var(--text-title, 20px);
		font-weight: 400;
		margin: 0;
	}

	h3 {
		font-size: 12px;
		font-weight: 400;
		color: var(--color-foreground-muted);
		margin: 16px 0 4px 8px;
	}

	ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}

	.row {
		display: flex;
		align-items: baseline;
		gap: 8px;
		width: 100%;
		height: 32px;
		padding: 0 8px;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		font: inherit;
		font-size: 13px;
		color: var(--color-foreground);
		text-align: left;
	}

	.row:hover {
		background: var(--active-bg);
	}

	.title {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.site {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--color-foreground-muted);
	}

	.time {
		flex: none;
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
	}

	.said,
	.empty {
		font-size: 13px;
		color: var(--color-foreground-muted);
		margin: 0 8px 8px;
	}
</style>
