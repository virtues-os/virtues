<script lang="ts">
	/**
	 * The list of every tab, under the top strip's ⌄ (TabStrip) and on ⇧⌘A:
	 * the doors and pins first, then the tabs, with "Find a tab" filtering
	 * them by title, and Recently closed under them with when each closed.
	 * Picking a row selects the tab or reopens it where it was.
	 */
	import MenuItem from '$lib/components/MenuItem.svelte';
	import { windowShellStore, type ClosedTab } from '$lib/stores/window-shell.svelte';
	import { identityOf } from '$lib/refs/identity.svelte';
	import { tabGlyph } from '$lib/tabs/tabGlyph';
	import { formatTimeAgo } from '$lib/utils/dateUtils';
	import type { Tab } from '$lib/tabs/types';
	import type { RowTab } from './TabRow.svelte';

	let { rows, close }: { rows: RowTab[]; close: () => void } = $props();

	let query = $state('');

	function titleOf(row: RowTab): string {
		return row.title ?? identityOf(row.tab.route, { title: row.tab.label, icon: null, color: null }).title;
	}

	function closedFront(entry: ClosedTab): Tab | undefined {
		return entry.kind === 'main' ? entry.tab.stack[entry.tab.index] : entry.tab;
	}

	function closedTitle(tab: Tab): string {
		return identityOf(tab.route, { title: tab.label, icon: null, color: null }).title;
	}

	const needle = $derived(query.trim().toLowerCase());
	const open = $derived(rows.filter((row) => !needle || titleOf(row).toLowerCase().includes(needle)));
	/** Newest first, each with its place in the store's list. */
	const closed = $derived(
		windowShellStore.closed
			.map((entry, i) => ({ entry, i, front: closedFront(entry) }))
			.filter((c): c is { entry: ClosedTab; i: number; front: Tab } => !!c.front)
			.filter((c) => !needle || closedTitle(c.front).toLowerCase().includes(needle))
			.reverse(),
	);

	function pick(id: string) {
		close();
		windowShellStore.selectTab(id);
	}

	function reopen(i: number) {
		close();
		windowShellStore.reopenClosed(i);
	}

	function onKey(e: KeyboardEvent) {
		if (e.key !== 'Enter') return;
		e.preventDefault();
		if (open[0]) pick(open[0].id);
		else if (closed[0]) reopen(closed[0].i);
	}

	function focusField(node: HTMLInputElement) {
		node.focus();
	}
</script>

<div class="tab-list menu-glass" role="dialog" aria-label="Tabs">
	<input
		class="find"
		type="text"
		placeholder="Find a tab"
		aria-label="Find a tab"
		bind:value={query}
		onkeydown={onKey}
		use:focusField
	/>
	<div class="rows" role="menu">
		{#each open as row (row.id)}
			<MenuItem
				icon={row.glyph ?? tabGlyph(row.tab)}
				label={titleOf(row)}
				checked={row.id === windowShellStore.selectedTabId}
				onclick={() => pick(row.id)}
			/>
		{/each}
		{#if needle && open.length === 0 && closed.length === 0}
			<p class="none">No tab has that in its title.</p>
		{/if}
		{#if closed.length}
			<p class="heading">Recently closed</p>
			{#each closed as c (c.i)}
				<MenuItem icon={tabGlyph(c.front)} label={closedTitle(c.front)} onclick={() => reopen(c.i)}>
					{#snippet trailing()}
						<span class="when">{formatTimeAgo(new Date(c.entry.closedAt).toISOString())}</span>
					{/snippet}
				</MenuItem>
			{/each}
		{/if}
	</div>
</div>

<style>
	.tab-list {
		width: 300px;
		max-height: min(480px, calc(100dvh - 120px));
		display: flex;
		flex-direction: column;
		border-radius: var(--radius-lg);
		padding: 4px;
	}

	.find {
		flex: none;
		height: 32px;
		margin: 0 0 4px;
		padding: 0 12px;
		border: none;
		border-radius: var(--radius-md);
		background: var(--hover-bg);
		color: var(--color-foreground);
		font-size: 13px;
		outline: none;
	}

	.find::placeholder {
		color: var(--color-foreground-muted);
	}

	.rows {
		overflow-y: auto;
		min-height: 0;
	}

	.heading {
		margin: 8px 12px 4px;
		font-size: 12px;
		color: var(--color-foreground-muted);
	}

	.none {
		margin: 8px 12px;
		font-size: 13px;
		color: var(--color-foreground-muted);
	}

	.when {
		font-size: 12px;
		color: var(--color-foreground-muted);
		white-space: nowrap;
	}
</style>
